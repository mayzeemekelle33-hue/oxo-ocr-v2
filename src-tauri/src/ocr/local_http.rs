use crate::capture::encode_png;
use crate::models::{OcrLine, OcrResult};
use base64::Engine as _;
use image::RgbaImage;
use reqwest::Client;
use serde_json::Value;
use std::time::{Duration, Instant};

/// Connects to any local Umi-OCR / RapidOCR / PaddleOCR HTTP server (e.g. PP-OCRv5 GPU/CPU).
/// Supports Umi-OCR `/api/ocr` format (`{ code: 100, data: [{ text, score, box: [[x,y]...] }] }`).
pub async fn recognize_local_http(
    client: &Client,
    img: &RgbaImage,
    endpoint: &str,
) -> Result<OcrResult, String> {
    let url = endpoint.trim();
    if url.is_empty() {
        return Err("本地 OCR 服务地址为空（设置 → 识别引擎）".into());
    }
    let png = encode_png(img)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(png);

    let t0 = Instant::now();
    let payload = serde_json::json!({
        "base64": b64,
        "options": {
            "data.format": "dict"
        }
    });

    let resp = client
        .post(url)
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("连接本地 OCR 服务失败 ({url}): {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("本地 OCR 返回 HTTP {}", resp.status()));
    }
    let body: Value = resp.json().await.map_err(|e| format!("解析本地 OCR 响应失败: {e}"))?;
    let duration_ms = t0.elapsed().as_millis() as u64;

    let mut lines = Vec::new();
    let arr = body
        .get("data")
        .and_then(|d| d.as_array())
        .or_else(|| body.get("results").and_then(|d| d.as_array()));

    if let Some(items) = arr {
        for item in items {
            let text = item
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                continue;
            }
            let conf = item.get("score").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
            let (x, y, w, h) = parse_polygon_bbox(item.get("box"));
            lines.push(OcrLine {
                text,
                x,
                y,
                w,
                h,
                words: Vec::new(),
                confidence: conf,
            });
        }
    } else if let Some(text) = body.get("data").and_then(|d| d.as_str()) {
        if !text.trim().is_empty() {
            lines.push(OcrLine {
                text: text.trim().to_string(),
                x: 0,
                y: 0,
                w: img.width() as i32,
                h: img.height() as i32,
                words: Vec::new(),
                confidence: 1.0,
            });
        }
    }

    let full_text = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    Ok(OcrResult {
        engine: "local_http".to_string(),
        lang: "pp-ocr".to_string(),
        duration_ms,
        text: full_text,
        lines,
        crop_w: img.width(),
        crop_h: img.height(),
    })
}

fn parse_polygon_bbox(v: Option<&Value>) -> (i32, i32, i32, i32) {
    let Some(pts) = v.and_then(|b| b.as_array()) else {
        return (0, 0, 0, 0);
    };
    let mut min_x = f64::MAX;
    let mut min_y = f64::MAX;
    let mut max_x = f64::MIN;
    let mut max_y = f64::MIN;
    let mut valid = false;
    for pt in pts {
        if let Some(pair) = pt.as_array() {
            if pair.len() >= 2 {
                if let (Some(x), Some(y)) = (pair[0].as_f64(), pair[1].as_f64()) {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                    valid = true;
                }
            }
        }
    }
    if !valid {
        return (0, 0, 0, 0);
    }
    (
        min_x.round() as i32,
        min_y.round() as i32,
        (max_x - min_x).round().max(1.0) as i32,
        (max_y - min_y).round().max(1.0) as i32,
    )
}
