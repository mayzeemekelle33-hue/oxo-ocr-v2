use crate::storage::secrets;
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;

/// High-quality OpenAI-compatible LLM translator (DeepSeek / Qwen / OpenAI / Local Ollama).
/// Translates multiple overlay blocks in a single structured JSON-array call!
pub async fn translate_batch_llm(
    client: &Client,
    base_url: &str,
    model: &str,
    texts: &[String],
    to: &str,
) -> Result<Vec<String>, String> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let api_key = secrets::get_secret("llm_api_key").unwrap_or_default();
    let target_name = if to.starts_with("zh") {
        "Simplified Chinese"
    } else if to.starts_with("en") {
        "natural English"
    } else {
        to
    };

    let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));

    let (sys_prompt, user_content) = if texts.len() == 1 {
        (
            format!("You are a concise, accurate translator. Translate the user's text into {target_name}. Preserve line breaks and technical terms. Output ONLY the translation without commentary."),
            texts[0].clone(),
        )
    } else {
        (
            format!("You are a concise UI/document translator. Translate each string in the provided JSON array into {target_name}. Return ONLY a valid JSON array of strings of the EXACT same length, with no markdown fences or commentary."),
            serde_json::to_string(texts).unwrap_or_default(),
        )
    };

    let payload = serde_json::json!({
        "model": model,
        "temperature": 0.1,
        "messages": [
            { "role": "system", "content": sys_prompt },
            { "role": "user", "content": user_content }
        ]
    });

    let mut req = client.post(&url).timeout(Duration::from_secs(20)).json(&payload);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }
    let resp = req.send().await.map_err(|e| format!("LLM 翻译请求失败: {e}"))?;
    if !resp.status().is_success() {
        let st = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("LLM HTTP {st}: {}", &body[..body.len().min(160)]));
    }
    let body: Value = resp.json().await.map_err(|e| format!("LLM 响应解析失败: {e}"))?;
    let content = body
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "LLM 返回为空".to_string())?
        .trim();

    if texts.len() == 1 {
        return Ok(vec![content.to_string()]);
    }

    let cleaned = content
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    if let Ok(arr) = serde_json::from_str::<Vec<String>>(cleaned) {
        if arr.len() == texts.len() {
            return Ok(arr);
        }
    }
    Err("LLM 批量返回格式不匹配".into())
}
