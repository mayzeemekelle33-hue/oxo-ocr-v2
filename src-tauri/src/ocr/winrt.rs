use crate::models::{OcrLangPack, OcrLine, OcrResult, OcrWord};
use crate::ocr::smart_join_words;
use image::{imageops::FilterType, RgbaImage};
use std::time::Instant;

#[cfg(windows)]
pub fn list_winrt_languages() -> Vec<OcrLangPack> {
    use windows::Media::Ocr::OcrEngine;

    let mut out = Vec::new();
    if let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() {
        let n = langs.Size().unwrap_or(0);
        for i in 0..n {
            if let Ok(lang) = langs.GetAt(i) {
                let tag = lang.LanguageTag().map(|s| s.to_string()).unwrap_or_default();
                let display_name = lang.DisplayName().map(|s| s.to_string()).unwrap_or_else(|_| tag.clone());
                if !tag.is_empty() {
                    out.push(OcrLangPack { tag, display_name });
                }
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn list_winrt_languages() -> Vec<OcrLangPack> {
    Vec::new()
}

/// Native in-memory Windows.Media.Ocr via windows-rs.
/// Zero PowerShell startup, zero PNG encode/decode, zero temp files!
#[cfg(windows)]
pub fn recognize_winrt(img: &RgbaImage, lang_pref: &str, upscale_small: bool) -> Result<OcrResult, String> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Security::Cryptography::CryptographicBuffer;

    let orig_w = img.width();
    let orig_h = img.height();
    if orig_w == 0 || orig_h == 0 {
        return Err("empty image".into());
    }

    // Small crop 2x Lanczos3 upscaling improves small-font accuracy significantly
    let scale = if upscale_small && (orig_w < 340 || orig_h < 120) && orig_w * 2 <= 4096 && orig_h * 2 <= 4096 {
        2u32
    } else {
        1u32
    };

    let work_img = if scale > 1 {
        image::imageops::resize(img, orig_w * scale, orig_h * scale, FilterType::Lanczos3)
    } else {
        img.clone()
    };

    let w = work_img.width();
    let h = work_img.height();

    // Build BGRA8 buffer directly in memory + compute mean luminance for dark-theme fallback
    let raw = work_img.as_raw();
    let mut bgra = Vec::with_capacity(raw.len());
    let mut luma_sum: u64 = 0;
    let px_count = (w as u64 * h as u64).max(1);
    for px in raw.chunks_exact(4) {
        bgra.push(px[2]);
        bgra.push(px[1]);
        bgra.push(px[0]);
        bgra.push(255);
        luma_sum += (px[0] as u64 * 299 + px[1] as u64 * 587 + px[2] as u64 * 114) / 1000;
    }
    let avg_luma = luma_sum / px_count;

    let engine = create_winrt_engine(lang_pref)?;
    let lang_tag = engine
        .RecognizerLanguage()
        .and_then(|l| l.LanguageTag())
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "unknown".to_string());

    let t0 = Instant::now();
    let run_pass = |buf: &[u8]| -> Result<windows::Media::Ocr::OcrResult, String> {
        let ibuf = CryptographicBuffer::CreateFromByteArray(buf)
            .map_err(|e| format!("CryptographicBuffer failed: {e}"))?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &ibuf,
            BitmapPixelFormat::Bgra8,
            w as i32,
            h as i32,
        )
        .map_err(|e| format!("SoftwareBitmap failed: {e}"))?;
        engine
            .RecognizeAsync(&bitmap)
            .map_err(|e| format!("RecognizeAsync start failed: {e}"))?
            .get()
            .map_err(|e| format!("RecognizeAsync await failed: {e}"))
    };

    let mut result = run_pass(&bgra)?;
    // High-compatibility dark-mode fallback: if a dark UI/IDE crop yields 0 lines,
    // invert luminance in RAM (`255 - channel`) and re-run WinRT (~30 ms)!
    let line_count = result.Lines().and_then(|l| l.Size()).unwrap_or(0);
    if line_count == 0 && avg_luma < 90 {
        for chunk in bgra.chunks_exact_mut(4) {
            chunk[0] = 255 - chunk[0];
            chunk[1] = 255 - chunk[1];
            chunk[2] = 255 - chunk[2];
        }
        if let Ok(retry_res) = run_pass(&bgra) {
            if retry_res.Lines().and_then(|l| l.Size()).unwrap_or(0) > 0 {
                result = retry_res;
            }
        }
    }
    let duration_ms = t0.elapsed().as_millis() as u64;

    let mut lines_out = Vec::new();
    let mut full_lines_text = Vec::new();
    let inv = 1.0 / (scale as f64);

    if let Ok(ocr_lines) = result.Lines() {
        let count = ocr_lines.Size().unwrap_or(0);
        for i in 0..count {
            let Ok(line) = ocr_lines.GetAt(i) else { continue };
            let Ok(ocr_words) = line.Words() else { continue };
            let wcount = ocr_words.Size().unwrap_or(0);
            let mut words = Vec::with_capacity(wcount as usize);
            let mut word_texts = Vec::with_capacity(wcount as usize);
            let mut min_x = f64::MAX;
            let mut min_y = f64::MAX;
            let mut max_x = 0.0f64;
            let mut max_y = 0.0f64;

            for j in 0..wcount {
                let Ok(word) = ocr_words.GetAt(j) else { continue };
                let text = word.Text().map(|s| s.to_string()).unwrap_or_default();
                let Ok(r) = word.BoundingRect() else { continue };
                let rx = (r.X as f64) * inv;
                let ry = (r.Y as f64) * inv;
                let rw = (r.Width as f64) * inv;
                let rh = (r.Height as f64) * inv;
                min_x = min_x.min(rx);
                min_y = min_y.min(ry);
                max_x = max_x.max(rx + rw);
                max_y = max_y.max(ry + rh);
                word_texts.push(text.clone());
                words.push(OcrWord {
                    text,
                    x: rx.round() as i32,
                    y: ry.round() as i32,
                    w: rw.round().max(1.0) as i32,
                    h: rh.round().max(1.0) as i32,
                });
            }

            if !words.is_empty() {
                let joined = smart_join_words(&word_texts);
                full_lines_text.push(joined.clone());
                lines_out.push(OcrLine {
                    text: joined,
                    x: min_x.round() as i32,
                    y: min_y.round() as i32,
                    w: (max_x - min_x).round().max(1.0) as i32,
                    h: (max_y - min_y).round().max(1.0) as i32,
                    words,
                    confidence: 1.0,
                });
            }
        }
    }

    Ok(OcrResult {
        engine: "winrt".to_string(),
        lang: lang_tag,
        duration_ms,
        text: full_lines_text.join("\n"),
        lines: lines_out,
        crop_w: orig_w,
        crop_h: orig_h,
    })
}

#[cfg(windows)]
fn create_winrt_engine(lang_pref: &str) -> Result<windows::Media::Ocr::OcrEngine, String> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Media::Ocr::OcrEngine;

    if !lang_pref.is_empty() && lang_pref != "auto" {
        if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(lang_pref)) {
            if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&lang) {
                return Ok(eng);
            }
        }
    }
    // Prefer zh-Hans-CN if installed (handles both Chinese and English cleanly!)
    if let Ok(zh) = Language::CreateLanguage(&HSTRING::from("zh-Hans-CN")) {
        if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&zh) {
            return Ok(eng);
        }
    }
    if let Ok(eng) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(eng);
    }
    if let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() {
        for i in 0..langs.Size().unwrap_or(0) {
            if let Ok(lang) = langs.GetAt(i) {
                if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&lang) {
                    return Ok(eng);
                }
            }
        }
    }
    Err("系统未安装 Windows OCR 语言包（请在 Windows 设置 → 时间和语言 → 语言 中安装中文/英文语言包，或切换其他识别引擎）".into())
}

#[cfg(not(windows))]
pub fn recognize_winrt(_img: &RgbaImage, _lang_pref: &str, _upscale_small: bool) -> Result<OcrResult, String> {
    Err("Windows.Media.Ocr is only available on Windows".into())
}
