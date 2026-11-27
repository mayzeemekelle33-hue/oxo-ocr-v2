pub mod cloud;
pub mod local_http;
pub mod winrt;

use crate::models::{OcrConfig, OcrLangPack, OcrResult};
use image::RgbaImage;
use reqwest::Client;

pub async fn recognize(
    client: &Client,
    img: &RgbaImage,
    cfg: &OcrConfig,
    override_engine: Option<&str>,
    override_lang: Option<&str>,
) -> Result<OcrResult, String> {
    let engine = override_engine.unwrap_or(cfg.engine.as_str());
    let lang = override_lang.unwrap_or(cfg.local_lang.as_str());

    match engine {
        "local_http" => local_http::recognize_local_http(client, img, &cfg.local_http_url).await,
        "baidu" => cloud::recognize_baidu(client, img).await,
        "vision_llm" => {
            cloud::recognize_vision_llm(client, img, &cfg.vision_base_url, &cfg.vision_model).await
        }
        _ => {
            let img_clone = img.clone();
            let lang_owned = lang.to_string();
            let upscale = cfg.upscale_small;
            tokio::task::spawn_blocking(move || winrt::recognize_winrt(&img_clone, &lang_owned, upscale))
                .await
                .map_err(|e| format!("ocr task join error: {e}"))?
        }
    }
}

pub fn list_local_languages() -> Vec<OcrLangPack> {
    winrt::list_winrt_languages()
}

pub fn is_cjk_char(ch: char) -> bool {
    matches!(ch as u32,
        0x4E00..=0x9FFF |
        0x3400..=0x4DBF |
        0x3000..=0x303F |
        0xFF00..=0xFFEF |
        0x3040..=0x30FF |
        0xAC00..=0xD7AF
    )
}

/// Smart word join: removes Windows.Media.Ocr's artificial spaces between adjacent CJK characters
/// while preserving spaces between Latin/numeric tokens.
pub fn smart_join_words(words: &[String]) -> String {
    let mut out = String::new();
    for w in words {
        let trimmed = w.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let (Some(prev_ch), Some(next_ch)) = (out.chars().last(), trimmed.chars().next()) {
            let cjk_adj = is_cjk_char(prev_ch) && is_cjk_char(next_ch);
            let punct_no_space = matches!(next_ch, ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '，' | '。' | '；' | '：' | '！' | '？' | '）' | '】' | '、')
                || matches!(prev_ch, '(' | '[' | '（' | '【' | '《' | '“');
            if !cjk_adj && !punct_no_space {
                out.push(' ');
            }
        }
        out.push_str(trimmed);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_join_fixes_winrt_cjk_spaces() {
        let words: Vec<String> = vec!["中", "英", "混", "排", "OCR", "Test", "，", "效", "果", "很", "好"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(smart_join_words(&words), "中英混排 OCR Test，效果很好");
    }
}
