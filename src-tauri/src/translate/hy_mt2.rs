//! Client for local Tencent Hy-MT2-1.8B-GGUF served via llama.cpp (`llama-server`).
//!
//! Follows the official Hy-MT2 prompt & decoding guidelines:
//! - No default system prompt
//! - Single user prompt instructing direct translation without explanations
//! - temperature=0.3, top_p=0.6, top_k=20, repeat_penalty=1.05

use futures::stream::{self, StreamExt};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: String,
}

#[derive(Serialize)]
struct HyMt2Request<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    temperature: f32,
    top_p: f32,
    top_k: i32,
    repeat_penalty: f32,
    max_tokens: u32,
    stream: bool,
}

#[derive(Deserialize)]
struct HyMt2ChoiceMessage {
    content: Option<String>,
}

#[derive(Deserialize)]
struct HyMt2Choice {
    message: Option<HyMt2ChoiceMessage>,
}

#[derive(Deserialize)]
struct HyMt2Response {
    choices: Option<Vec<HyMt2Choice>>,
}

pub fn hy_mt2_target_label(to: &str) -> &str {
    match to.trim().to_ascii_lowercase().as_str() {
        "zh" | "zh-cn" | "zh-hans" => "中文",
        "zh-tw" | "zh-hant" => "繁体中文",
        "en" | "en-us" | "en-gb" => "英文",
        "ja" | "jp" => "日文",
        "ko" | "kr" => "韩文",
        "fr" => "法文",
        "de" => "德文",
        "es" => "西班牙文",
        "ru" => "俄文",
        _ => to,
    }
}

pub fn build_hy_mt2_prompt(source_text: &str, to: &str) -> String {
    let target_label = hy_mt2_target_label(to);
    format!(
        "将以下文本翻译为{target_label}，注意只需要输出翻译后的结果，不要额外解释：\n\n{source_text}"
    )
}

async fn translate_single_hy_mt2(
    client: &Client,
    endpoint: &str,
    text: &str,
    to: &str,
) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }

    let max_tokens = (trimmed.chars().count() as u32)
        .saturating_mul(3)
        .clamp(256, 2048);

    let payload = HyMt2Request {
        model: "hy-mt2-1.8b",
        messages: vec![ChatMessage {
            role: "user",
            content: build_hy_mt2_prompt(trimmed, to),
        }],
        temperature: 0.3,
        top_p: 0.6,
        top_k: 20,
        repeat_penalty: 1.05,
        max_tokens,
        stream: false,
    };

    let resp = client
        .post(endpoint)
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Hy-MT2 请求失败: {e}"))?;

    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Hy-MT2 HTTP {code}: {body}"));
    }

    let parsed: HyMt2Response = resp
        .json()
        .await
        .map_err(|e| format!("解析 Hy-MT2 响应失败: {e}"))?;

    let content = parsed
        .choices
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.message)
        .and_then(|m| m.content)
        .ok_or_else(|| "Hy-MT2 返回内容为空".to_string())?;

    Ok(content.trim().to_string())
}

pub async fn translate_batch_hy_mt2(
    client: &Client,
    base_url: &str,
    texts: &[String],
    to: &str,
) -> Result<Vec<String>, String> {
    let trimmed_url = base_url.trim().trim_end_matches('/');
    if trimmed_url.is_empty() {
        return Err("Hy-MT2 服务地址为空".into());
    }
    let endpoint = format!("{trimmed_url}/v1/chat/completions");

    let futures: Vec<_> = texts
        .iter()
        .map(|t| {
            let client = client.clone();
            let endpoint = endpoint.clone();
            let text = t.clone();
            let to = to.to_string();
            async move { translate_single_hy_mt2(&client, &endpoint, &text, &to).await }
        })
        .collect();

    let results: Vec<Result<String, String>> = stream::iter(futures).buffered(4).collect().await;
    results.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_official_prompt_without_extra_chatter() {
        assert_eq!(hy_mt2_target_label("zh-CN"), "中文");
        assert_eq!(hy_mt2_target_label("en"), "英文");
        assert_eq!(hy_mt2_target_label("ja"), "日文");
        let p = build_hy_mt2_prompt("Fast screenshot OCR", "zh-CN");
        assert!(p.starts_with("将以下文本翻译为中文"));
        assert!(p.ends_with("Fast screenshot OCR"));
    }
}
