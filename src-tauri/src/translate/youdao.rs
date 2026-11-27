use futures::stream::{self, StreamExt};
use reqwest::Client;
use std::time::Duration;

/// Fast, high-compatibility domestic China zero-key translator (`https://m.youdao.com/translate`).
/// Always invoked via `direct_client` (`no_proxy`), so it works 100% directly in mainland China
/// (~350–600 ms) without VPN/proxy and never breaks when a system proxy is closed/dangling!
pub async fn translate_batch_youdao(
    direct_client: &Client,
    texts: &[String],
    from: &str,
    to: &str,
) -> Result<Vec<String>, String> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let yd_type = map_youdao_type(from, to);

    // Fast path: pack multiple single-line overlay blocks into ONE single HTTP keep-alive POST!
    let all_single_line = texts.iter().all(|s| !s.contains('\n') && !s.contains('\r'));
    let total_chars: usize = texts.iter().map(|s| s.chars().count() + 1).sum();
    if texts.len() > 1 && texts.len() <= 25 && all_single_line && total_chars <= 900 {
        let joined = texts.join("\n");
        if let Ok(lines) = translate_raw_items(direct_client, &joined, yd_type).await {
            if lines.len() == texts.len() {
                return Ok(lines);
            }
        }
    }

    // Bounded concurrent requests (max 4 in-flight) preserving exact order
    let indexed: Vec<(usize, String)> = texts.iter().cloned().enumerate().collect();
    let results: Vec<Result<(usize, String), String>> = stream::iter(indexed)
        .map(|(idx, text)| async move {
            let translated = translate_one_youdao(direct_client, &text, yd_type).await?;
            Ok((idx, translated))
        })
        .buffer_unordered(4)
        .collect()
        .await;

    let mut out = vec![String::new(); texts.len()];
    for r in results {
        let (idx, t) = r?;
        out[idx] = t;
    }
    Ok(out)
}

async fn translate_one_youdao(
    client: &Client,
    text: &str,
    yd_type: &str,
) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    // Split >900 char paragraphs safely
    let chunks = crate::translate::mymemory::split_chunks(text, 900);
    let mut parts = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let items = translate_raw_items(client, &chunk, yd_type).await?;
        parts.push(items.join("\n"));
    }
    Ok(parts.join("\n"))
}

async fn translate_raw_items(
    client: &Client,
    input: &str,
    yd_type: &str,
) -> Result<Vec<String>, String> {
    let resp = client
        .post("https://m.youdao.com/translate")
        .header(
            "User-Agent",
            "Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36",
        )
        .timeout(Duration::from_secs(6))
        .form(&[("inputtext", input), ("type", yd_type)])
        .send()
        .await
        .map_err(|e| format!("youdao request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("youdao HTTP {}", resp.status()));
    }
    let html = resp
        .text()
        .await
        .map_err(|e| format!("youdao read failed: {e}"))?;

    let items = extract_translate_result_lis(&html);
    if items.is_empty() {
        return Err("youdao empty result".into());
    }
    Ok(items)
}

fn map_youdao_type(from: &str, to: &str) -> &'static str {
    let f_zh = from.starts_with("zh");
    let f_en = from.starts_with("en");
    let t_zh = to.starts_with("zh");
    let t_en = to.starts_with("en");
    if f_en && t_zh {
        "EN2ZH_CN"
    } else if f_zh && t_en {
        "ZH_CN2EN"
    } else {
        "AUTO"
    }
}

/// Zero-regex fast parser extracting `<li>...</li>` items inside `<ul id="translateResult">...</ul>`.
pub fn extract_translate_result_lis(html: &str) -> Vec<String> {
    let Some(ul_pos) = html.find("id=\"translateResult\"") else {
        return Vec::new();
    };
    let after_id = &html[ul_pos..];
    let Some(ul_end) = after_id.find("</ul>") else {
        return Vec::new();
    };
    let section = &after_id[..ul_end];

    let mut out = Vec::new();
    let mut rest = section;
    while let Some(li_start) = rest.find("<li>") {
        let after_li = &rest[li_start + 4..];
        let Some(li_end) = after_li.find("</li>") else {
            break;
        };
        let raw = decode_html_entities(after_li[..li_end].trim());
        // If Youdao preserves `\n` inside a single `<li>`, split lines cleanly too
        for line in raw.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
        rest = &after_li[li_end + 5..];
    }
    out
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&nbsp;", " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_youdao_html_multi_line() {
        let sample = r#"<ul id="translateResult"><li>快速的区域内中英文截图翻译
设置
导出到Excel</li></ul>"#;
        let items = extract_translate_result_lis(sample);
        assert_eq!(items, vec!["快速的区域内中英文截图翻译", "设置", "导出到Excel"]);
    }
}
