use crate::models::{DocBlock, OcrLine};
use crate::overlay::block_merger::join_paragraph_lines;
use crate::structure::table::{build_table, looks_like_table};
use image::RgbaImage;

/// Upgraded Hybrid Document Layout Analyzer (fixes legacy oxo-ocr Bug W9):
/// Segments contiguous embedded table bands inline alongside headings (h1-h3), paragraphs, and lists!
pub fn build_doc_blocks(lines: &[OcrLine], crop_img: Option<&RgbaImage>) -> Vec<DocBlock> {
    let mut sorted: Vec<OcrLine> = lines
        .iter()
        .filter(|l| !l.text.trim().is_empty())
        .cloned()
        .collect();
    if sorted.is_empty() {
        return Vec::new();
    }
    sorted.sort_by_key(|l| (l.y, l.x));

    let mut hs: Vec<i32> = sorted.iter().map(|l| l.h.max(8)).collect();
    hs.sort_unstable();
    let mh = hs[hs.len() / 2].max(12) as f32;

    // Identify contiguous line bands that exhibit multi-column tabular structure
    let is_tabular_line: Vec<bool> = sorted
        .iter()
        .map(|line| {
            if line.words.len() < 2 {
                return false;
            }
            let mut ws = line.words.clone();
            ws.sort_by_key(|w| w.x);
            ws.windows(2)
                .any(|p| (p[1].x - (p[0].x + p[0].w)) as f32 > mh * 1.1)
        })
        .collect();

    // Group lines into runs: either contiguous tabular runs (>= 2 rows) or prose lines
    let mut blocks: Vec<DocBlock> = Vec::new();
    let mut i = 0usize;
    let mut prose_buf: Vec<OcrLine> = Vec::new();

    while i < sorted.len() {
        if is_tabular_line[i] {
            let start = i;
            while i < sorted.len() && is_tabular_line[i] {
                i += 1;
            }
            let slice = &sorted[start..i];
            if slice.len() >= 2 && looks_like_table(slice, crop_img) {
                if let Some(tbl) = build_table(slice, crop_img) {
                    flush_prose(&mut prose_buf, mh, &mut blocks);
                    blocks.push(DocBlock {
                        kind: "table".to_string(),
                        text: String::new(),
                        items: Vec::new(),
                        table: Some(tbl),
                    });
                    continue;
                }
            }
            prose_buf.extend_from_slice(slice);
        } else {
            prose_buf.push(sorted[i].clone());
            i += 1;
        }
    }
    flush_prose(&mut prose_buf, mh, &mut blocks);

    blocks
}

fn flush_prose(prose: &mut Vec<OcrLine>, mh: f32, out: &mut Vec<DocBlock>) {
    if prose.is_empty() {
        return;
    }

    let mut cur_para: Vec<String> = Vec::new();
    let mut last_y2: i32 = 0;
    let mut cur_list_kind: Option<&'static str> = None;
    let mut cur_list_items: Vec<String> = Vec::new();

    let emit_para = |buf: &mut Vec<String>, out: &mut Vec<DocBlock>| {
        if !buf.is_empty() {
            out.push(DocBlock {
                kind: "p".into(),
                text: join_paragraph_lines(buf),
                items: Vec::new(),
                table: None,
            });
            buf.clear();
        }
    };
    let emit_list = |kind: &mut Option<&'static str>, items: &mut Vec<String>, out: &mut Vec<DocBlock>| {
        if let Some(k) = kind.take() {
            if !items.is_empty() {
                out.push(DocBlock {
                    kind: k.into(),
                    text: String::new(),
                    items: std::mem::take(items),
                    table: None,
                });
            }
        }
    };

    for line in prose.drain(..) {
        let text = line.text.trim();
        let ratio = line.h as f32 / mh;

        if let Some((kind, content)) = parse_list_item(text) {
            emit_para(&mut cur_para, out);
            if cur_list_kind != Some(kind) {
                emit_list(&mut cur_list_kind, &mut cur_list_items, out);
                cur_list_kind = Some(kind);
            }
            cur_list_items.push(content);
            last_y2 = line.y + line.h;
            continue;
        }
        emit_list(&mut cur_list_kind, &mut cur_list_items, out);

        // Heading detection
        if ratio > 1.35 && text.chars().count() <= 60 {
            emit_para(&mut cur_para, out);
            let kind = if ratio > 2.2 {
                "h1"
            } else if ratio > 1.7 {
                "h2"
            } else {
                "h3"
            };
            out.push(DocBlock {
                kind: kind.into(),
                text: text.to_string(),
                items: Vec::new(),
                table: None,
            });
            last_y2 = line.y + line.h;
            continue;
        }

        // Paragraph continuation vs. paragraph split
        if !cur_para.is_empty() {
            let gap = (line.y - last_y2) as f32;
            if gap > mh * 0.80 {
                emit_para(&mut cur_para, out);
            }
        }
        cur_para.push(text.to_string());
        last_y2 = line.y + line.h;
    }

    emit_para(&mut cur_para, out);
    emit_list(&mut cur_list_kind, &mut cur_list_items, out);
}

fn parse_list_item(text: &str) -> Option<(&'static str, String)> {
    let t = text.trim();
    let mut chars = t.chars();
    let first = chars.next()?;
    if matches!(first, '•' | '·' | '▪' | '‣' | '●' | '○' | '-' | '–' | '—' | '*') {
        let rest = chars.as_str().trim();
        if !rest.is_empty() {
            return Some(("li-ul", rest.to_string()));
        }
    }
    // Ordered list: 1. / 1) / 1、
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() && digits.len() <= 2 {
        let after = &t[digits.len()..];
        if let Some(sep) = after.chars().next() {
            if matches!(sep, '.' | ')' | '）' | '、') {
                let rest = after[sep.len_utf8()..].trim();
                if !rest.is_empty() {
                    return Some(("li-ol", rest.to_string()));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::OcrWord;

    #[test]
    fn hybrid_doc_mixes_heading_prose_and_embedded_table() {
        let lines = vec![
            OcrLine { text: "季度汇报".into(), x: 20, y: 10, w: 180, h: 42, words: vec![], confidence: 1.0 },
            OcrLine { text: "以下为本季度各地区营收数据：".into(), x: 20, y: 70, w: 300, h: 20, words: vec![], confidence: 1.0 },
            OcrLine {
                text: "地区 营收".into(), x: 20, y: 110, w: 260, h: 20,
                words: vec![
                    OcrWord { text: "地区".into(), x: 20, y: 110, w: 60, h: 20 },
                    OcrWord { text: "营收".into(), x: 180, y: 110, w: 60, h: 20 },
                ],
                confidence: 1.0,
            },
            OcrLine {
                text: "北京 500万".into(), x: 20, y: 140, w: 260, h: 20,
                words: vec![
                    OcrWord { text: "北京".into(), x: 20, y: 140, w: 60, h: 20 },
                    OcrWord { text: "500万".into(), x: 180, y: 140, w: 70, h: 20 },
                ],
                confidence: 1.0,
            },
            OcrLine { text: "• 下季度继续扩大投放".into(), x: 20, y: 200, w: 260, h: 20, words: vec![], confidence: 1.0 },
        ];

        let blocks = build_doc_blocks(&lines, None);
        assert!(blocks.iter().any(|b| b.kind == "h1" || b.kind == "h2"));
        assert!(blocks.iter().any(|b| b.kind == "p"));
        assert!(blocks.iter().any(|b| b.kind == "table" && b.table.is_some()));
        assert!(blocks.iter().any(|b| b.kind == "li-ul"));
    }
}
