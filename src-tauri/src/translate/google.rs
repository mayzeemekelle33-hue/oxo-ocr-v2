use futures::stream::{self, StreamExt};
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;

/// Direct HTTP/2 Google `gtx` translator with bounded concurrent batching.
pub async fn translate_batch_google(
    client: &Client,
    texts: &[String],
    from: &str,
    to: &str,
) -> Result<Vec<String>, String> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let sl = if from.is_empty() { "auto" } else { from };
    let tl = match to {
        "zh-Hans" | "zh" => "zh-CN",
        "zh-Hant" => "zh-TW",
        other => other,
    };

    // Fast path: pack short blocks into 1 HTTP/2 call using rare sentinel delimiter when <= 2800 chars
    let total_chars: usize = texts.iter().map(|s| s.chars().count()).sum();
    if texts.len() > 1 && texts.len() <= 20 && total_chars <= 2600 {
        let sentinel = "\n⟦OXOSEP⟧\n";
        let joined = texts.join(sentinel);
        if let Ok(resp) = translate_one_google(client, &joined, sl, tl).await {
            let parts: Vec<String> = resp
                .split("⟦OXOSEP⟧")
                .map(|s| s.trim().to_string())
                .collect();
            if parts.len() == texts.len() {
                return Ok(parts);
            }
        }
    }

    // Bounded concurrent requests (max 4 in-flight) preserving exact order
    let indexed: Vec<(usize, String)> = texts.iter().cloned().enumerate().collect();
    let results: Vec<Result<(usize, String), String>> = stream::iter(indexed)
        .map(|(idx, text)| async move {
            let translated = translate_one_google(client, &text, sl, tl).await?;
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

async fn translate_one_google(
    client: &Client,
    text: &str,
    sl: &str,
    tl: &str,
) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    let resp = client
        .post("https://translate.googleapis.com/translate_a/single")
        .timeout(Duration::from_secs(4))
        .form(&[
            ("client", "gtx"),
            ("sl", sl),
            ("tl", tl),
            ("dt", "t"),
            ("q", text),
        ])
        .send()
        .await
        .map_err(|e| format!("google request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("google HTTP {}", resp.status()));
    }
    let body: Value = resp.json().await.map_err(|e| format!("google parse failed: {e}"))?;
    let segs = body
        .get(0)
        .and_then(|v| v.as_array())
        .ok_or_else(|| "google empty result".to_string())?;
    let mut out = String::new();
    for seg in segs {
        if let Some(s) = seg.get(0).and_then(|v| v.as_str()) {
            out.push_str(s);
        }
    }
    if out.is_empty() {
        return Err("google empty output".into());
    }
    Ok(out)
}
