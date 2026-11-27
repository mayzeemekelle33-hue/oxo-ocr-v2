use futures::stream::{self, StreamExt};
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;

/// Tier-0 Offline Local NMT adapter (MTranServer / CTranslate2 / Bergamot HTTP API).
/// Typical latency: 20–60 ms on local CPU/GPU, zero external network dependency!
pub async fn translate_batch_local_nmt(
    client: &Client,
    endpoint: &str,
    texts: &[String],
    from: &str,
    to: &str,
) -> Result<Vec<String>, String> {
    let url = endpoint.trim();
    if url.is_empty() {
        return Err("本地翻译服务地址为空".into());
    }
    let from_code = map_local_lang(from);
    let to_code = map_local_lang(to);

    let indexed: Vec<(usize, String)> = texts.iter().cloned().enumerate().collect();
    let results: Vec<Result<(usize, String), String>> = stream::iter(indexed)
        .map(|(idx, text)| async move {
            let translated = translate_one_local(client, url, &text, from_code, to_code).await?;
            Ok((idx, translated))
        })
        .buffer_unordered(4)
        .collect()
        .await;

    let mut out = vec![String::new(); texts.len()];
    for res in results {
        let (idx, t) = res?;
        out[idx] = t;
    }
    Ok(out)
}

async fn translate_one_local(
    client: &Client,
    url: &str,
    text: &str,
    from: &str,
    to: &str,
) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    // Compatible with MTranServer (`{ from, to, text }`) and LibreTranslate (`{ q, source, target }`)
    let payload = serde_json::json!({
        "from": from,
        "to": to,
        "text": text,
        "q": text,
        "source": from,
        "target": to
    });
    let resp = client
        .post(url)
        .timeout(Duration::from_secs(3))
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("local_nmt connect failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("local_nmt HTTP {}", resp.status()));
    }
    let body: Value = resp.json().await.map_err(|e| format!("local_nmt parse failed: {e}"))?;
    let out = body
        .get("result")
        .or_else(|| body.get("translatedText"))
        .or_else(|| body.get("text"))
        .or_else(|| body.get("translation"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "local_nmt missing result field".to_string())?
        .to_string();
    Ok(out)
}

fn map_local_lang(code: &str) -> &str {
    match code {
        "zh-CN" | "zh-Hans" | "zh" => "zh-Hans",
        "zh-TW" | "zh-Hant" => "zh-Hant",
        "en-US" | "en" => "en",
        "" | "auto" => "auto",
        other => other,
    }
}
