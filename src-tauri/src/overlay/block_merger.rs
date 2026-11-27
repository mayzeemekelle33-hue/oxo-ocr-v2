use crate::models::{OcrLine, OverlayBlock};
use crate::ocr::{is_cjk_char, smart_join_words};
use crate::overlay::color_sampler::{rgb_dist, sample_block_style, SampledStyle};
use crate::translate::{detect_lang, should_skip_translation};
use image::RgbaImage;

#[derive(Debug, Clone)]
struct Segment {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    text: String,
    style: SampledStyle,
}

/// Spatial Text-Block / Paragraph Merger for Direct In-Region Translation:
/// 1) Splits wide horizontal gaps inside OCR lines (preserves buttons, menus & table columns)
/// 2) Clusters vertically adjacent prose lines into coherent grammatical paragraphs
/// 3) Samples perimeter BG/FG colors & checks WCAG contrast
pub fn build_overlay_blocks(lines: &[OcrLine], crop_img: &RgbaImage) -> Vec<OverlayBlock> {
    let valid: Vec<&OcrLine> = lines
        .iter()
        .filter(|l| !l.text.trim().is_empty() && l.w > 0 && l.h > 0)
        .collect();
    if valid.is_empty() {
        return Vec::new();
    }

    let mut heights: Vec<i32> = valid.iter().map(|l| l.h).collect();
    heights.sort_unstable();
    let median_h = heights[heights.len() / 2].max(10) as f32;

    // Step 1: Split lines with wide intra-line word gaps (> 2.0 * median_h) so buttons & columns stay separate
    let mut segments: Vec<Segment> = Vec::new();
    for line in valid {
        if line.words.len() >= 2 {
            let mut sorted_words = line.words.clone();
            sorted_words.sort_by_key(|w| w.x);

            let mut groups: Vec<Vec<_>> = Vec::new();
            let mut cur = vec![sorted_words[0].clone()];
            for w in sorted_words.into_iter().skip(1) {
                let prev = cur.last().unwrap();
                let gap = w.x - (prev.x + prev.w);
                if (gap as f32) > median_h * 2.0 {
                    groups.push(cur);
                    cur = vec![w];
                } else {
                    cur.push(w);
                }
            }
            groups.push(cur);

            for g in groups {
                let min_x = g.iter().map(|w| w.x).min().unwrap_or(line.x);
                let min_y = g.iter().map(|w| w.y).min().unwrap_or(line.y);
                let max_x = g.iter().map(|w| w.x + w.w).max().unwrap_or(line.x + line.w);
                let max_y = g.iter().map(|w| w.y + w.h).max().unwrap_or(line.y + line.h);
                let words_text: Vec<String> = g.iter().map(|w| w.text.clone()).collect();
                let text = smart_join_words(&words_text);
                if text.trim().is_empty() {
                    continue;
                }
                let sw = (max_x - min_x).max(1);
                let sh = (max_y - min_y).max(1);
                let style = sample_block_style(crop_img, min_x, min_y, sw, sh);
                segments.push(Segment {
                    x: min_x,
                    y: min_y,
                    w: sw,
                    h: sh,
                    text,
                    style,
                });
            }
        } else {
            let style = sample_block_style(crop_img, line.x, line.y, line.w, line.h);
            segments.push(Segment {
                x: line.x,
                y: line.y,
                w: line.w,
                h: line.h,
                text: line.text.trim().to_string(),
                style,
            });
        }
    }

    // Sort top-to-bottom, left-to-right
    segments.sort_by(|a, b| {
        if (a.y - b.y).abs() <= (median_h * 0.4) as i32 {
            a.x.cmp(&b.x)
        } else {
            a.y.cmp(&b.y)
        }
    });

    // Step 2: Cluster vertically adjacent lines belonging to the same paragraph
    struct Cluster {
        x: i32,
        y: i32,
        x2: i32,
        y2: i32,
        last_y: i32,
        last_h: i32,
        sum_h: f32,
        count: usize,
        lines: Vec<String>,
        style: SampledStyle,
    }

    let mut clusters: Vec<Cluster> = Vec::new();
    for seg in segments {
        let mut merged = false;
        // Prefer matching the most recent vertically above cluster
        for c in clusters.iter_mut().rev() {
            let avg_h = c.sum_h / c.count as f32;
            let v_gap = seg.y - c.y2;
            let same_row = (seg.y - c.last_y).abs() < (avg_h * 0.45) as i32;
            if same_row {
                continue;
            }
            if v_gap < -(avg_h * 0.25) as i32 || (v_gap as f32) > avg_h * 0.78 {
                continue;
            }
            let h_ratio = seg.h as f32 / avg_h.max(1.0);
            if !(0.72..=1.38).contains(&h_ratio) {
                continue;
            }
            if starts_with_list_marker(&seg.text) {
                continue;
            }
            // Horizontal alignment check: left-aligned, center-aligned, or strong horizontal overlap
            let left_aligned = (seg.x - c.x).abs() as f32 <= avg_h * 2.2;
            let c_mid = (c.x + c.x2) as f32 / 2.0;
            let s_mid = (seg.x + seg.x + seg.w) as f32 / 2.0;
            let center_aligned = (c_mid - s_mid).abs() <= avg_h * 1.5;
            let overlap = (c.x2.min(seg.x + seg.w) - c.x.max(seg.x)).max(0) as f32;
            let min_w = (c.x2 - c.x).min(seg.w).max(1) as f32;
            let strong_overlap = overlap / min_w >= 0.40;
            if !(left_aligned && overlap > 0.0) && !center_aligned && !strong_overlap {
                continue;
            }
            // Background color continuity check
            if rgb_dist(c.style.bg_rgb, seg.style.bg_rgb) > 40.0 {
                continue;
            }

            // Merge into cluster!
            c.x = c.x.min(seg.x);
            c.y = c.y.min(seg.y);
            c.x2 = c.x2.max(seg.x + seg.w);
            c.y2 = c.y2.max(seg.y + seg.h);
            c.last_y = seg.y;
            c.last_h = seg.h;
            c.sum_h += seg.h as f32;
            c.count += 1;
            c.lines.push(seg.text.clone());
            merged = true;
            break;
        }

        if !merged {
            clusters.push(Cluster {
                x: seg.x,
                y: seg.y,
                x2: seg.x + seg.w,
                y2: seg.y + seg.h,
                last_y: seg.y,
                last_h: seg.h,
                sum_h: seg.h as f32,
                count: 1,
                lines: vec![seg.text],
                style: seg.style,
            });
        }
    }

    clusters
        .into_iter()
        .enumerate()
        .map(|(id, c)| {
            let merged_text = join_paragraph_lines(&c.lines);
            let skip = should_skip_translation(&merged_text);
            let detected = detect_lang(&merged_text).to_string();
            let bw = (c.x2 - c.x).max(1);
            let bh = (c.y2 - c.y).max(1);
            // Re-sample union bbox style for cleanest seamless fill
            let final_style = sample_block_style(crop_img, c.x, c.y, bw, bh);
            OverlayBlock {
                id,
                x: c.x,
                y: c.y,
                w: bw,
                h: bh,
                orig_line_count: c.count,
                avg_line_height: c.sum_h / c.count as f32,
                source_text: merged_text.clone(),
                translated_text: if skip { merged_text } else { String::new() },
                detected_lang: detected,
                bg_color: final_style.bg_css(),
                fg_color: final_style.fg_css(),
                is_noisy_bg: final_style.is_noisy_bg,
                skip_translate: skip,
                cached: false,
            }
        })
        .collect()
}

fn starts_with_list_marker(s: &str) -> bool {
    let t = s.trim_start();
    let Some(first) = t.chars().next() else {
        return false;
    };
    if matches!(first, '•' | '·' | '▪' | '‣' | '●' | '○' | '-' | '–' | '—' | '*') {
        return true;
    }
    // Numbered list: "1." / "1、" / "(1)"
    let bytes = t.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_digit() && matches!(bytes[1], b'.' | b')') {
        return true;
    }
    false
}

/// Joins wrapped prose lines into natural sentences (handles English hyphenation & CJK adjacency).
pub fn join_paragraph_lines(lines: &[String]) -> String {
    let mut acc = String::new();
    for line in lines {
        let next = line.trim();
        if next.is_empty() {
            continue;
        }
        if acc.is_empty() {
            acc.push_str(next);
            continue;
        }
        // Strip English soft-hyphen line break ("imple-\nmentation" -> "implementation")
        if acc.ends_with('-')
            && acc.len() >= 2
            && acc.chars().rev().nth(1).map(|c| c.is_ascii_alphabetic()).unwrap_or(false)
            && next.chars().next().map(|c| c.is_ascii_lowercase()).unwrap_or(false)
        {
            acc.pop();
            acc.push_str(next);
            continue;
        }
        let last_ch = acc.chars().last().unwrap();
        let first_ch = next.chars().next().unwrap();
        if is_cjk_char(last_ch) && is_cjk_char(first_ch) {
            acc.push_str(next);
        } else {
            acc.push(' ');
            acc.push_str(next);
        }
    }
    acc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::OcrWord;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn merges_wrapped_paragraph_but_keeps_buttons_separate() {
        let img = ImageBuffer::from_pixel(500, 200, Rgba([255, 255, 255, 255]));
        let lines = vec![
            OcrLine {
                text: "This is a wrapped English sen-".into(),
                x: 20, y: 20, w: 300, h: 20, words: vec![], confidence: 1.0,
            },
            OcrLine {
                text: "tence across two lines.".into(),
                x: 20, y: 46, w: 220, h: 20, words: vec![], confidence: 1.0,
            },
            // Two side-by-side buttons far apart horizontally
            OcrLine {
                text: "Cancel Confirm".into(),
                x: 20, y: 120, w: 360, h: 22,
                words: vec![
                    OcrWord { text: "Cancel".into(), x: 20, y: 120, w: 60, h: 22 },
                    OcrWord { text: "Confirm".into(), x: 310, y: 120, w: 70, h: 22 },
                ],
                confidence: 1.0,
            },
        ];

        let blocks = build_overlay_blocks(&lines, &img);
        assert_eq!(blocks.len(), 3, "Expected 1 merged paragraph + 2 isolated buttons");
        assert_eq!(blocks[0].source_text, "This is a wrapped English sentence across two lines.");
        assert_eq!(blocks[0].orig_line_count, 2);
        assert_eq!(blocks[1].source_text, "Cancel");
        assert_eq!(blocks[2].source_text, "Confirm");
    }
}
