use crate::capture::encode_png;
use crate::models::{OcrLine, OcrResult};
use crate::storage::secrets;
use base64::Engine as _;
use image::RgbaImage;
use parking_lot::Mutex;
use reqwest::Client;
use serde_json::Value;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

struct BaiduTokenCache {
    api_key_hash: [u8; 32],
    token: String,
    expire_unix: i64,
}

static BAIDU_TOKEN: OnceLock<Mutex<Option<BaiduTokenCache>>> = OnceLock::new();

/// Baidu Cloud High-Precision OCR WITH location bounding boxes (`/rest/2.0/ocr/v1/accurate`).
/// Fixes legacy oxo-ocr Bug W1 where `accurate_basic` returned zeroed bounding boxes!
pub async fn recognize_baidu(client: &Client, img: &RgbaImage) -> Result<OcrResult, String> {
    let api_key = secrets::get_secret("baidu_api_key")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "未配置百度云 API Key（设置 → 云端/LLM 密钥）".to_string())?;
    let secret_key = secrets::get_secret("baidu_secret_key")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "未配置百度云 Secret Key（设置 → 云端/LLM 密钥）".to_string())?;

    let token = get_baidu_token(client, &api_key, &secret_key).await?;
    let png = encode_png(img)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(png);

    let t0 = Instant::now();
    let url = format!("https://aip.baidubce.com/rest/2.0/ocr/v1/accurate?access_token={token}");
    let resp = client
        .post(&url)
        .timeout(Duration::from_secs(20))
        .form(&[("image", b64.as_str()), ("vertexes_location", "false")])
        .send()
        .await
        .map_err(|e| format!("百度 OCR 请求失败: {e}"))?;

    let body: Value = resp.json().await.map_err(|e| format!("百度 OCR 响应解析失败: {e}"))?;
    let duration_ms = t0.elapsed().as_millis() as u64;

    if let Some(code) = body.get("error_code").and_then(|v| v.as_i64()) {
        if code == 110 || code == 111 {
            if let Some(lock) = BAIDU_TOKEN.get() {
                *lock.lock() = None;
            }
        }
        let msg = body.get("error_msg").and_then(|v| v.as_str()).unwrap_or("unknown");
        return Err(format!("百度 OCR {code}: {msg}"));
    }

    let mut lines = Vec::new();
    if let Some(arr) = body.get("words_result").and_then(|v| v.as_array()) {
        for item in arr {
            let text = item.get("words").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let loc = item.get("location");
            let x = loc.and_then(|l| l.get("left")).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let y = loc.and_then(|l| l.get("top")).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let w = loc.and_then(|l| l.get("width")).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let h = loc.and_then(|l| l.get("height")).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            lines.push(OcrLine {
                text,
                x,
                y,
                w,
                h,
                words: Vec::new(),
                confidence: 1.0,
            });
        }
    }

    let full_text = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    Ok(OcrResult {
        engine: "baidu".to_string(),
        lang: "accurate".to_string(),
        duration_ms,
        text: full_text,
        lines,
        crop_w: img.width(),
        crop_h: img.height(),
    })
}

async fn get_baidu_token(client: &Client, api_key: &str, secret_key: &str) -> Result<String, String> {
    let fp = *blake3::hash(api_key.as_bytes()).as_bytes();
    let now = chrono::Utc::now().timestamp();
    let cache = BAIDU_TOKEN.get_or_init(|| Mutex::new(None));
    if let Some(c) = cache.lock().as_ref() {
        if c.api_key_hash == fp && c.expire_unix > now + 60 {
            return Ok(c.token.clone());
        }
    }

    let resp = client
        .post("https://aip.baidubce.com/oauth/2.0/token")
        .timeout(Duration::from_secs(12))
        .form(&[
            ("grant_type", "client_credentials"),
            ("client_id", api_key),
            ("client_secret", secret_key),
        ])
        .send()
        .await
        .map_err(|e| format!("百度 token 请求失败: {e}"))?;
    let body: Value = resp.json().await.map_err(|e| format!("百度 token 解析失败: {e}"))?;
    let token = body
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            let err = body.get("error_description").and_then(|v| v.as_str()).unwrap_or("获取失败");
            format!("百度 token 错误: {err}")
        })?
        .to_string();
    let expires_in = body.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(2_592_000);
    *cache.lock() = Some(BaiduTokenCache {
        api_key_hash: fp,
        token: token.clone(),
        expire_unix: now + expires_in,
    });
    Ok(token)
}

/// OpenAI-compatible Vision LLM OCR (supports GPT-4o-mini, Qwen-VL, local Ollama VLM).
pub async fn recognize_vision_llm(
    client: &Client,
    img: &RgbaImage,
    base_url: &str,
    model: &str,
) -> Result<OcrResult, String> {
    let api_key = secrets::get_secret("vision_api_key").unwrap_or_default();
    let png = encode_png(img)?;
    let data_url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    );
    let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let t0 = Instant::now();

    let payload = serde_json::json!({
        "model": model,
        "temperature": 0.0,
        "messages": [
            {
                "role": "user",
                "content": [
                    { "type": "text", "text": "Transcribe all visible text in this image accurately line by line. Output ONLY the transcribed text, no explanation or markdown fences." },
                    { "type": "image_url", "image_url": { "url": data_url } }
                ]
            }
        ]
    });

    let mut req = client.post(&url).timeout(Duration::from_secs(30)).json(&payload);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }
    let resp = req.send().await.map_err(|e| format!("Vision OCR 请求失败: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Vision OCR HTTP {status}: {}", &text[..text.len().min(180)]));
    }
    let body: Value = resp.json().await.map_err(|e| format!("Vision OCR 解析失败: {e}"))?;
    let duration_ms = t0.elapsed().as_millis() as u64;

    let raw = body
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    let text_lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
    let n = text_lines.len().max(1);
    let step_h = (img.height() as i32 / n as i32).max(16);
    let lines = text_lines
        .iter()
        .enumerate()
        .map(|(i, s)| OcrLine {
            text: s.trim().to_string(),
            x: 4,
            y: (i as i32) * step_h,
            w: (img.width() as i32 - 8).max(1),
            h: step_h.min(36),
            words: Vec::new(),
            confidence: 1.0,
        })
        .collect();

    Ok(OcrResult {
        engine: "vision_llm".to_string(),
        lang: model.to_string(),
        duration_ms,
        text: raw,
        lines,
        crop_w: img.width(),
        crop_h: img.height(),
    })
}
