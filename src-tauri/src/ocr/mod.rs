pub mod cloud;
pub mod local_http;
pub mod paddleocr_vl;
pub mod winrt;

use crate::models::{OcrConfig, OcrLangPack, OcrResult, TableModel};
use image::RgbaImage;
use reqwest::Client;

pub struct OcrOutcome {
    pub result: OcrResult,
    pub table: Option<TableModel>,
}

pub async fn recognize(
    client: &Client,
    img: &RgbaImage,
    cfg: &OcrConfig,
    override_engine: Option<&str>,
    override_lang: Option<&str>,
) -> Result<OcrResult, String> {
    let outcome = recognize_with_task(
        client,
        img,
        cfg,
        "spotting",
        override_engine,
        override_lang,
    )
    .await?;
    Ok(outcome.result)
}

pub async fn recognize_with_task(
    client: &Client,
    img: &RgbaImage,
    cfg: &OcrConfig,
    task: &str,
    override_engine: Option<&str>,
    override_lang: Option<&str>,
) -> Result<OcrOutcome, String> {
    let engine = override_engine.unwrap_or(cfg.engine.as_str()).to_string();
    let lang = override_lang.unwrap_or(cfg.local_lang.as_str()).to_string();
    let task_owned = task.to_string();

    match engine.as_str() {
        "paddleocr_vl" => {
            if cfg.paddle_vl_enabled {
                match paddleocr_vl::recognize_paddle_vl(
                    client,
                    img,
                    &cfg.paddle_vl_url,
                    &task_owned,
                )
                .await
                {
                    Ok(outcome) => {
                        return Ok(OcrOutcome {
                            result: outcome.result,
                            table: outcome.table,
                        });
                    }
                    Err(err) => {
                        crate::storage::log_line(&format!(
                            "PaddleOCR-VL ({task_owned}) error, fallback_to_winrt={}: {err}",
                            cfg.fallback_to_winrt
                        ));
                        if !cfg.fallback_to_winrt {
                            return Err(err);
                        }
                    }
                }
            } else if !cfg.fallback_to_winrt {
                return Err("PaddleOCR-VL 本地模型未启用".into());
            }

            let mut res = run_winrt_ocr(img, &lang, cfg.upscale_small).await?;
            res.engine = "winrt (fallback)".to_string();
            Ok(OcrOutcome {
                result: res,
                table: None,
            })
        }
        "local_http" => {
            let res = local_http::recognize_local_http(client, img, &cfg.local_http_url).await?;
            Ok(OcrOutcome {
                result: res,
                table: None,
            })
        }
        "baidu" => {
            let res = cloud::recognize_baidu(client, img).await?;
            Ok(OcrOutcome {
                result: res,
                table: None,
            })
        }
        "vision_llm" => {
            let res =
                cloud::recognize_vision_llm(client, img, &cfg.vision_base_url, &cfg.vision_model)
                    .await?;
            Ok(OcrOutcome {
                result: res,
                table: None,
            })
        }
        _ => {
            let res = run_winrt_ocr(img, &lang, cfg.upscale_small).await?;
            Ok(OcrOutcome {
                result: res,
                table: None,
            })
        }
    }
}

async fn run_winrt_ocr(img: &RgbaImage, lang: &str, upscale: bool) -> Result<OcrResult, String> {
    let img_clone = img.clone();
    let lang_owned = lang.to_string();
    tokio::task::spawn_blocking(move || winrt::recognize_winrt(&img_clone, &lang_owned, upscale))
        .await
        .map_err(|e| format!("ocr task join error: {e}"))?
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
