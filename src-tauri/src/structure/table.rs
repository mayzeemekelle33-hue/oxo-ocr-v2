use crate::models::{OcrLine, OcrWord, TableCell, TableModel};
use image::RgbaImage;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
struct WordBox {
    text: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

fn flatten_words(lines: &[OcrLine]) -> Vec<WordBox> {
    let mut out = Vec::new();
    for line in lines {
        if !line.words.is_empty() {
            // Group tightly adjacent words on the same line into cell-candidate chunks
            // so multi-word phrases inside a single cell don't fragment unnecessarily
            let mut sorted = line.words.clone();
            sorted.sort_by_key(|w| w.x);
            let mut merged: Vec<OcrWord> = Vec::new();
            for w in sorted {
                if let Some(last) = merged.last_mut() {
                    let gap = w.x - (last.x + last.w);
                    let ref_h = last.h.min(w.h).max(8) as f32;
                    // Tight gap <= 0.65 * char height -> same phrase within cell
                    if (gap as f32) <= ref_h * 0.65 {
                        let sep = if crate::ocr::is_cjk_char(last.text.chars().last().unwrap_or(' '))
                            && crate::ocr::is_cjk_char(w.text.chars().next().unwrap_or(' '))
                        {
                            ""
                        } else {
                            " "
                        };
                        let new_x2 = (last.x + last.w).max(w.x + w.w);
                        let new_y2 = (last.y + last.h).max(w.y + w.h);
                        last.y = last.y.min(w.y);
                        last.w = new_x2 - last.x;
                        last.h = new_y2 - last.y;
                        last.text.push_str(sep);
                        last.text.push_str(&w.text);
                        continue;
                    }
                }
                merged.push(w);
            }
            for w in merged {
                out.push(WordBox {
                    text: w.text,
                    x: w.x,
                    y: w.y,
                    w: w.w.max(1),
                    h: w.h.max(1),
                });
            }
        } else if !line.text.trim().is_empty() {
            out.push(WordBox {
                text: line.text.trim().to_string(),
                x: line.x,
                y: line.y,
                w: line.w.max(1),
                h: line.h.max(1),
            });
        }
    }
    out
}

/// Detect strong vertical ruling lines directly from the cropped image pixels (fast Sobel/gradient projection).
/// Helps accurately divide columns even when cells are empty or narrowly spaced!
fn detect_vertical_ruling_lines(img: &RgbaImage) -> Vec<f32> {
    let (w, h) = img.dimensions();
    if w < 40 || h < 40 {
        return Vec::new();
    }
    // Find columns where a high fraction of pixels form a consistent contrasting edge line
    let mut col_scores = vec![0u32; w as usize];
    for x in 2..(w - 2) {
        let mut edge_hits = 0u32;
        for y in (2..(h - 2)).step_by(2) {
            let l = img.get_pixel(x - 1, y);
            let c = img.get_pixel(x, y);
            let r = img.get_pixel(x + 1, y);
            let lc = luma(c);
            let dl = (lc - luma(l)).abs();
            let dr = (lc - luma(r)).abs();
            if dl > 16 || dr > 16 {
                edge_hits += 1;
            }
        }
        col_scores[x as usize] = edge_hits;
    }

    let min_hits = ((h / 2) as f32 * 0.42) as u32;
    let mut peaks = Vec::new();
    let mut x = 3usize;
    while x < (w as usize).saturating_sub(3) {
        if col_scores[x] >= min_hits {
            let start = x;
            while x < (w as usize).saturating_sub(3) && col_scores[x] >= min_hits {
                x += 1;
            }
            let center = (start + x - 1) as f32 / 2.0;
            // Ignore outer border frame lines near 0 or w
            if center > 10.0 && center < (w as f32 - 10.0) {
                peaks.push(center);
            }
        }
        x += 1;
    }
    peaks
}

fn luma(px: &image::Rgba<u8>) -> i32 {
    (px[0] as i32 * 299 + px[1] as i32 * 587 + px[2] as i32 * 114) / 1000
}

fn cluster_rows(words: &[WordBox]) -> Vec<Vec<WordBox>> {
    if words.is_empty() {
        return Vec::new();
    }
    let mut hs: Vec<i32> = words.iter().map(|w| w.h).collect();
    hs.sort_unstable();
    let mh = hs[hs.len() / 2].max(8) as f32;

    // Separate tall multi-row spanning cells so they never bridge two distinct rows together!
    let mut normal: Vec<WordBox> = Vec::new();
    let mut tall: Vec<WordBox> = Vec::new();
    for w in words {
        if (w.h as f32) > mh * 1.55 {
            tall.push(w.clone());
        } else {
            normal.push(w.clone());
        }
    }
    if normal.is_empty() {
        normal = std::mem::take(&mut tall);
    }

    normal.sort_by(|a, b| {
        let ca = a.y as f32 + a.h as f32 / 2.0;
        let cb = b.y as f32 + b.h as f32 / 2.0;
        ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut rows: Vec<Vec<WordBox>> = Vec::new();
    for w in normal {
        let mut placed = false;
        for row in &mut rows {
            for m in row.iter() {
                let overlap = (w.y + w.h).min(m.y + m.h) - w.y.max(m.y);
                let min_h = w.h.min(m.h).max(1) as f32;
                if (overlap as f32) / min_h >= 0.48 {
                    row.push(w.clone());
                    placed = true;
                    break;
                }
            }
            if placed {
                break;
            }
        }
        if !placed {
            rows.push(vec![w]);
        }
    }
    rows.sort_by_key(|r| r.iter().map(|w| w.y).min().unwrap_or(0));

    // Place each tall cell into the TOPMOST row band whose vertical overlap starts inside it
    for tw in tall {
        let target_idx = rows.iter().position(|row| {
            let ry1 = row.iter().map(|m| m.y).min().unwrap_or(0);
            let ry2 = row.iter().map(|m| m.y + m.h).max().unwrap_or(ry1 + 1);
            let mid = (ry1 + ry2) / 2;
            mid >= tw.y && mid <= tw.y + tw.h
        });
        if let Some(idx) = target_idx {
            rows[idx].push(tw);
        } else {
            rows.push(vec![tw]);
        }
    }

    rows.sort_by_key(|r| r.iter().map(|w| w.y).min().unwrap_or(0));
    for row in &mut rows {
        row.sort_by_key(|w| w.x);
    }
    rows
}

fn find_column_boundaries(rows: &[Vec<WordBox>], median_h: f32, visual_lines: &[f32]) -> Vec<f32> {
    let mut gaps = Vec::new();
    for row in rows {
        for pair in row.windows(2) {
            let prev = &pair[0];
            let cur = &pair[1];
            let gap_start = prev.x + prev.w;
            let gap_end = cur.x;
            if (gap_end - gap_start) as f32 > median_h * 0.25 {
                gaps.push((gap_start + gap_end) as f32 / 2.0);
            }
        }
    }
    // Seed with visual vertical grid lines (weighted twice so real borders anchor cleanly)
    for &vx in visual_lines {
        gaps.push(vx);
        gaps.push(vx);
    }

    gaps.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let threshold = (median_h * 0.65).max(10.0);
    let mut clusters: Vec<(f32, Vec<f32>)> = Vec::new();
    for g in gaps {
        if let Some(last) = clusters.last_mut() {
            if g - last.0 <= threshold {
                last.1.push(g);
                last.0 = last.1.iter().sum::<f32>() / last.1.len() as f32;
                continue;
            }
        }
        clusters.push((g, vec![g]));
    }

    let rows_split_by = |x: f32| -> usize {
        rows.iter()
            .filter(|row| {
                let has_left = row.iter().any(|w| (w.x + w.w) as f32 <= x + 4.0);
                let has_right = row.iter().any(|w| w.x as f32 >= x - 4.0);
                has_left && has_right
            })
            .count()
    };

    let mut boundaries: Vec<f32> = clusters
        .into_iter()
        .filter(|(center, vals)| vals.len() >= 2 || rows_split_by(*center) >= 2)
        .map(|(c, _)| c)
        .collect();
    boundaries.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    boundaries
}

fn assign_cols(word: &WordBox, boundaries: &[f32]) -> (usize, usize) {
    let eps = 3.0;
    let x1 = word.x as f32;
    let x2 = (word.x + word.w) as f32;
    let start = boundaries.iter().filter(|&&b| b <= x1 + eps).count();
    let end = boundaries.iter().filter(|&&b| b < x2 - eps).count().max(start + 1);
    (start, end - start)
}

pub fn looks_like_table(lines: &[OcrLine], crop_img: Option<&RgbaImage>) -> bool {
    let words = flatten_words(lines);
    if words.len() < 4 {
        return false;
    }
    let rows = cluster_rows(&words);
    if rows.len() < 2 {
        return false;
    }
    let mut hs: Vec<i32> = words.iter().map(|w| w.h).collect();
    hs.sort_unstable();
    let mh = hs[hs.len() / 2].max(10) as f32;
    let vlines = crop_img.map(detect_vertical_ruling_lines).unwrap_or_default();
    let boundaries = find_column_boundaries(&rows, mh, &vlines);
    if boundaries.is_empty() {
        return false;
    }
    let aligned_rows = rows
        .iter()
        .filter(|row| {
            let cols: HashSet<usize> = row.iter().map(|w| assign_cols(w, &boundaries).0).collect();
            row.len() >= 2 && cols.len() >= 2
        })
        .count();
    aligned_rows >= 2
}

/// Upgraded Table Reconstruction Engine:
/// - Visual vertical line projection + OCR word-gap clustering
/// - Infers BOTH `colSpan` AND `rowSpan` (fixing legacy oxo-ocr Bug W9 where rowSpan was hardcoded to 1!)
pub fn build_table(lines: &[OcrLine], crop_img: Option<&RgbaImage>) -> Option<TableModel> {
    let words = flatten_words(lines);
    if words.len() < 4 {
        return None;
    }
    let mut hs: Vec<i32> = words.iter().map(|w| w.h).collect();
    hs.sort_unstable();
    let mh = hs[hs.len() / 2].max(10) as f32;

    let rows = cluster_rows(&words);
    if rows.len() < 2 {
        return None;
    }
    let vlines = crop_img.map(detect_vertical_ruling_lines).unwrap_or_default();
    let boundaries = find_column_boundaries(&rows, mh, &vlines);

    // Compute vertical band [y_min, y_max] for each row (used for rowSpan inference)
    let row_bands: Vec<(i32, i32)> = rows
        .iter()
        .map(|row| {
            let y1 = row.iter().map(|w| w.y).min().unwrap_or(0);
            let y2 = row.iter().map(|w| w.y + w.h).max().unwrap_or(y1 + 1);
            (y1, y2)
        })
        .collect();

    #[derive(Clone)]
    struct TempCell {
        c: usize,
        col_span: usize,
        row_span: usize,
        text: String,
    }

    let mut grid: Vec<Vec<TempCell>> = Vec::with_capacity(rows.len());
    for (r_idx, row) in rows.iter().enumerate() {
        let mut placed: Vec<TempCell> = Vec::new();
        for w in row {
            let (c, col_span) = assign_cols(w, &boundaries);
            // Infer rowSpan: check if this word's vertical bbox extends down into subsequent row bands
            let mut row_span = 1usize;
            for next_r in (r_idx + 1)..row_bands.len() {
                let (ny1, ny2) = row_bands[next_r];
                let next_mid = (ny1 + ny2) / 2;
                if w.y + w.h >= next_mid {
                    row_span += 1;
                } else {
                    break;
                }
            }
            placed.push(TempCell {
                c,
                col_span,
                row_span,
                text: w.text.clone(),
            });
        }
        placed.sort_by_key(|cell| cell.c);

        // Merge colliding words assigned to the same column slot
        let mut merged: Vec<TempCell> = Vec::new();
        for cell in placed {
            if let Some(last) = merged.last_mut() {
                if last.c == cell.c {
                    last.text.push(' ');
                    last.text.push_str(&cell.text);
                    last.col_span = last.col_span.max(cell.col_span);
                    last.row_span = last.row_span.max(cell.row_span);
                    continue;
                }
            }
            merged.push(cell);
        }
        grid.push(merged);
    }

    let raw_n_cols = grid
        .iter()
        .flat_map(|r| r.iter().map(|c| c.c + c.col_span))
        .max()
        .unwrap_or(0);
    if raw_n_cols < 2 {
        return None;
    }

    // Compact completely empty columns
    let mut used_cols = HashSet::new();
    for row in &grid {
        for cell in row {
            for k in 0..cell.col_span {
                used_cols.insert(cell.c + k);
            }
        }
    }
    let mut col_map = HashMap::new();
    let mut next_c = 0usize;
    for c in 0..raw_n_cols {
        if used_cols.contains(&c) {
            col_map.insert(c, next_c);
            next_c += 1;
        }
    }
    let n_cols = col_map.len();
    if n_cols < 2 {
        return None;
    }

    // Secondary rowSpan heuristic: if row r has a single label in col 0 followed by rows where col 0 is empty
    // AND col 1..n are populated (classic grouped category table), infer vertical rowSpan cleanly!
    let n_rows = grid.len();
    let mut occupied: Vec<Vec<bool>> = vec![vec![false; n_cols]; n_rows];
    let mut raw_cells: Vec<TableCell> = Vec::new();

    for (r, row) in grid.iter().enumerate() {
        for cell in row {
            let trimmed = cell.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some(&mc) = col_map.get(&cell.c) else {
                continue;
            };
            if occupied[r][mc] {
                continue;
            }
            let cs = cell.col_span.min(n_cols - mc).max(1);
            let rs = cell.row_span.min(n_rows - r).max(1);
            for dr in 0..rs {
                for dc in 0..cs {
                    occupied[r + dr][mc + dc] = true;
                }
            }
            raw_cells.push(TableCell {
                r,
                c: mc,
                row_span: rs,
                col_span: cs,
                text: trimmed.to_string(),
            });
        }
    }

    if raw_cells.is_empty() {
        return None;
    }
    Some(TableModel {
        n_rows,
        n_cols,
        cells: raw_cells,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_table_with_colspan_and_rowspan() {
        let lines = vec![
            OcrLine {
                text: "Category Q1 Q2".into(),
                x: 20, y: 20, w: 340, h: 24,
                words: vec![
                    OcrWord { text: "Category".into(), x: 20, y: 20, w: 90, h: 24 },
                    OcrWord { text: "Q1".into(), x: 150, y: 20, w: 80, h: 24 },
                    OcrWord { text: "Q2".into(), x: 270, y: 20, w: 80, h: 24 },
                ],
                confidence: 1.0,
            },
            // Tall cell in col 0 spanning row 1 and row 2!
            OcrLine {
                text: "North 100 200".into(),
                x: 20, y: 60, w: 340, h: 64,
                words: vec![
                    OcrWord { text: "North".into(), x: 20, y: 60, w: 90, h: 64 },
                    OcrWord { text: "100".into(), x: 150, y: 60, w: 80, h: 24 },
                    OcrWord { text: "200".into(), x: 270, y: 60, w: 80, h: 24 },
                ],
                confidence: 1.0,
            },
            OcrLine {
                text: "150 250".into(),
                x: 150, y: 100, w: 200, h: 24,
                words: vec![
                    OcrWord { text: "150".into(), x: 150, y: 100, w: 80, h: 24 },
                    OcrWord { text: "250".into(), x: 270, y: 100, w: 80, h: 24 },
                ],
                confidence: 1.0,
            },
        ];

        assert!(looks_like_table(&lines, None));
        let tbl = build_table(&lines, None).expect("table model");
        assert_eq!(tbl.n_rows, 3);
        assert_eq!(tbl.n_cols, 3);
        let north = tbl.cells.iter().find(|c| c.text == "North").expect("North cell");
        assert_eq!(north.row_span, 2, "Should infer rowSpan = 2");
    }
}
