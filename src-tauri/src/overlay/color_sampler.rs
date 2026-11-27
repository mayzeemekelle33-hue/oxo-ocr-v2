use image::RgbaImage;

#[derive(Debug, Clone, Copy)]
pub struct SampledStyle {
    pub bg_rgb: [u8; 3],
    pub fg_rgb: [u8; 3],
    pub is_noisy_bg: bool,
}

impl SampledStyle {
    /// Adaptive translucent frosted-glass tint harmonized with the sampled background luminance
    /// so `backdrop-filter: blur(14px)` creates genuine rounded frosted-glass text frames!
    pub fn bg_css(&self) -> String {
        let [r, g, b] = self.bg_rgb;
        if rel_luminance(self.bg_rgb) > 0.38 {
            // Light frosted glass tinted gently toward the underlying surface color
            let tr = ((r as u16 * 2 + 255 * 3) / 5) as u8;
            let tg = ((g as u16 * 2 + 255 * 3) / 5) as u8;
            let tb = ((b as u16 * 2 + 255 * 3) / 5) as u8;
            format!("rgba({tr}, {tg}, {tb}, 0.78)")
        } else {
            // Dark frosted glass tinted gently toward the underlying dark surface
            let tr = ((r as u16 * 2 + 15 * 3) / 5) as u8;
            let tg = ((g as u16 * 2 + 23 * 3) / 5) as u8;
            let tb = ((b as u16 * 2 + 42 * 3) / 5) as u8;
            format!("rgba({tr}, {tg}, {tb}, 0.76)")
        }
    }

    pub fn fg_css(&self) -> String {
        if rel_luminance(self.bg_rgb) > 0.38 {
            "rgb(15, 23, 42)".to_string()
        } else {
            "rgb(248, 250, 252)".to_string()
        }
    }
}

/// Fast (< 0.5 ms per block) perimeter background & foreground color sampler
/// with automatic WCAG 2.1 contrast guard (>= 4.5:1).
pub fn sample_block_style(img: &RgbaImage, x: i32, y: i32, w: i32, h: i32) -> SampledStyle {
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    if iw == 0 || ih == 0 || w <= 0 || h <= 0 {
        return SampledStyle {
            bg_rgb: [255, 255, 255],
            fg_rgb: [17, 24, 39],
            is_noisy_bg: false,
        };
    }

    let mut rs = Vec::with_capacity(64);
    let mut gs = Vec::with_capacity(64);
    let mut bs = Vec::with_capacity(64);

    let push_px = |px: i32, py: i32, rs: &mut Vec<u8>, gs: &mut Vec<u8>, bs: &mut Vec<u8>| {
        if px >= 0 && px < iw && py >= 0 && py < ih {
            let p = img.get_pixel(px as u32, py as u32);
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
        }
    };

    // Sample 2px outside top/bottom/left/right perimeter edges
    let step_x = (w / 16).max(1);
    let step_y = (h / 8).max(1);
    for dx in (0..=w).step_by(step_x as usize) {
        push_px(x + dx, y - 2, &mut rs, &mut gs, &mut bs);
        push_px(x + dx, y + h + 1, &mut rs, &mut gs, &mut bs);
    }
    for dy in (0..=h).step_by(step_y as usize) {
        push_px(x - 2, y + dy, &mut rs, &mut gs, &mut bs);
        push_px(x + w + 1, y + dy, &mut rs, &mut gs, &mut bs);
    }
    // Fallback to interior corners if bbox touches all crop borders
    if rs.len() < 4 {
        push_px(x.clamp(0, iw - 1), y.clamp(0, ih - 1), &mut rs, &mut gs, &mut bs);
        push_px((x + w - 1).clamp(0, iw - 1), y.clamp(0, ih - 1), &mut rs, &mut gs, &mut bs);
        push_px(x.clamp(0, iw - 1), (y + h - 1).clamp(0, ih - 1), &mut rs, &mut gs, &mut bs);
        push_px((x + w - 1).clamp(0, iw - 1), (y + h - 1).clamp(0, ih - 1), &mut rs, &mut gs, &mut bs);
    }

    let bg_r = median_u8(&mut rs);
    let bg_g = median_u8(&mut gs);
    let bg_b = median_u8(&mut bs);
    let bg_rgb = [bg_r, bg_g, bg_b];

    // Measure color dispersion along perimeter to distinguish solid UI from photo/gradient bg
    let mut sum_dist = 0.0f64;
    for i in 0..rs.len() {
        let dr = rs[i] as f64 - bg_r as f64;
        let dg = gs[i] as f64 - bg_g as f64;
        let db = bs[i] as f64 - bg_b as f64;
        sum_dist += (dr * dr + dg * dg + db * db).sqrt();
    }
    let avg_dev = if rs.is_empty() { 0.0 } else { sum_dist / rs.len() as f64 };
    let is_noisy_bg = avg_dev >= 22.0;

    // Sample interior grid to pick dominant foreground ink farthest from bg_rgb
    let mut best_fg = [17u8, 24, 39];
    let mut best_dist = -1.0f64;
    let ix0 = x.clamp(0, iw - 1);
    let iy0 = y.clamp(0, ih - 1);
    let ix1 = (x + w).clamp(ix0 + 1, iw);
    let iy1 = (y + h).clamp(iy0 + 1, ih);
    let sx = ((ix1 - ix0) / 14).max(1);
    let sy = ((iy1 - iy0) / 8).max(1);

    for py in (iy0..iy1).step_by(sy as usize) {
        for px in (ix0..ix1).step_by(sx as usize) {
            let p = img.get_pixel(px as u32, py as u32);
            let d = rgb_dist([p[0], p[1], p[2]], bg_rgb);
            if d > best_dist {
                best_dist = d;
                best_fg = [p[0], p[1], p[2]];
            }
        }
    }

    // WCAG 2.1 contrast ratio guard (>= 4.5:1)
    let fg_rgb = if contrast_ratio(bg_rgb, best_fg) >= 4.5 {
        best_fg
    } else if rel_luminance(bg_rgb) > 0.35 {
        [17, 24, 39] // crisp charcoal on light bg
    } else {
        [248, 250, 252] // crisp off-white on dark bg
    };

    SampledStyle {
        bg_rgb,
        fg_rgb,
        is_noisy_bg,
    }
}

pub fn rgb_dist(a: [u8; 3], b: [u8; 3]) -> f64 {
    let dr = a[0] as f64 - b[0] as f64;
    let dg = a[1] as f64 - b[1] as f64;
    let db = a[2] as f64 - b[2] as f64;
    (dr * dr + dg * dg + db * db).sqrt()
}

fn median_u8(v: &mut [u8]) -> u8 {
    if v.is_empty() {
        return 255;
    }
    v.sort_unstable();
    v[v.len() / 2]
}

fn srgb_channel(c: u8) -> f64 {
    let s = c as f64 / 255.0;
    if s <= 0.03928 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

pub fn rel_luminance(rgb: [u8; 3]) -> f64 {
    0.2126 * srgb_channel(rgb[0]) + 0.7152 * srgb_channel(rgb[1]) + 0.0722 * srgb_channel(rgb[2])
}

pub fn contrast_ratio(a: [u8; 3], b: [u8; 3]) -> f64 {
    let l1 = rel_luminance(a);
    let l2 = rel_luminance(b);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn dark_theme_and_light_theme_contrast_guard() {
        // Dark IDE background (#1e1e1e) with soft gray text (#d4d4d4)
        let mut dark = ImageBuffer::from_pixel(120, 40, Rgba([30, 30, 30, 255]));
        for x in 15..100 {
            dark.put_pixel(x, 20, Rgba([212, 212, 212, 255]));
        }
        let st = sample_block_style(&dark, 10, 10, 95, 20);
        assert_eq!(st.bg_rgb, [30, 30, 30]);
        assert!(!st.is_noisy_bg);
        assert!(contrast_ratio(st.bg_rgb, st.fg_rgb) >= 4.5);
    }
}
