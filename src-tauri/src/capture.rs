use crate::models::{CaptureSessionMeta, MonitorInfo, Rect};
use base64::Engine as _;
use image::{imageops::FilterType, ImageBuffer, ImageFormat, Rgba, RgbaImage};
use parking_lot::RwLock;
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;
use std::time::Instant;
use uuid::Uuid;

/// Build the platform-correct custom protocol URL for WebView2 on Windows (`http://capture.localhost/...`)
/// vs macOS/Linux (`capture://localhost/...`).
pub fn capture_url(path: &str) -> String {
    #[cfg(windows)]
    {
        format!("http://capture.localhost{path}")
    }
    #[cfg(not(windows))]
    {
        format!("capture://localhost{path}")
    }
}

pub struct CaptureSession {
    pub id: String,
    pub virtual_bounds: Rect,
    pub capture_bounds: Rect,
    pub active_monitor_index: usize,
    pub monitors: Vec<MonitorInfo>,
    pub cursor_x: i32,
    pub cursor_y: i32,
    pub image: Arc<RgbaImage>,
    pub encoded_jpeg: Arc<Vec<u8>>,
}

pub struct CropItem {
    pub id: String,
    pub image: Arc<RgbaImage>,
    pub encoded_png: Arc<Vec<u8>>,
    pub data_url: String,
    pub thumb_jpeg: Arc<Vec<u8>>,
    pub phys_rect: Rect,
    pub scale_factor: f64,
}

pub struct CaptureStore {
    sessions: RwLock<HashMap<String, Arc<CaptureSession>>>,
    crops: RwLock<HashMap<String, Arc<CropItem>>>,
    session_order: RwLock<Vec<String>>,
    crop_order: RwLock<Vec<String>>,
    latest_meta: RwLock<Option<CaptureSessionMeta>>,
}

impl CaptureStore {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
            crops: RwLock::new(HashMap::new()),
            session_order: RwLock::new(Vec::new()),
            crop_order: RwLock::new(Vec::new()),
            latest_meta: RwLock::new(None),
        }
    }

    pub fn get_latest_meta(&self) -> Option<CaptureSessionMeta> {
        self.latest_meta.read().clone()
    }

    pub fn clear_latest_meta(&self) {
        *self.latest_meta.write() = None;
    }

    /// Capture the single monitor containing the cursor (or explicit `monitor_index` when cycling via Tab).
    /// Capturing 1 monitor guarantees uniform DPI, <=4096px WebView2 surfaces, and 2× faster capture/JPEG!
    pub fn capture_active_monitor(
        &self,
        trigger_mode: &str,
        monitor_index: Option<usize>,
    ) -> Result<CaptureSessionMeta, String> {
        let t0 = Instant::now();
        let (virtual_bounds, monitors, cursor_rel_x, cursor_rel_y) = query_display_topology()?;
        let cursor_abs_x = virtual_bounds.x + cursor_rel_x;
        let cursor_abs_y = virtual_bounds.y + cursor_rel_y;

        let active_idx = if let Some(idx) = monitor_index {
            if idx < monitors.len() { idx } else { 0 }
        } else {
            monitors
                .iter()
                .position(|m| {
                    cursor_abs_x >= m.x
                        && cursor_abs_x < m.x + m.w
                        && cursor_abs_y >= m.y
                        && cursor_abs_y < m.y + m.h
                })
                .or_else(|| monitors.iter().position(|m| m.primary))
                .unwrap_or(0)
        };

        let capture_bounds = monitors
            .get(active_idx)
            .map(|m| Rect { x: m.x, y: m.y, w: m.w, h: m.h })
            .unwrap_or(virtual_bounds);

        let img = capture_rect_rgba(capture_bounds)?;
        let encoded_jpeg = encode_jpeg(&img, 88)?;
        let id = Uuid::new_v4().to_string();
        // Pure in-memory DataURL: 100% immune to WebView2 custom-protocol quirks, proxies, and CORS!
        let image_url = format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&encoded_jpeg)
        );

        let session = Arc::new(CaptureSession {
            id: id.clone(),
            virtual_bounds,
            capture_bounds,
            active_monitor_index: active_idx,
            monitors: monitors.clone(),
            cursor_x: (cursor_abs_x - capture_bounds.x).clamp(0, capture_bounds.w.max(1) - 1),
            cursor_y: (cursor_abs_y - capture_bounds.y).clamp(0, capture_bounds.h.max(1) - 1),
            image: Arc::new(img),
            encoded_jpeg: Arc::new(encoded_jpeg),
        });

        let meta = CaptureSessionMeta {
            session_id: id.clone(),
            trigger_mode: trigger_mode.to_string(),
            virtual_bounds,
            active_monitor_index: active_idx,
            capture_bounds,
            cursor_x: session.cursor_x,
            cursor_y: session.cursor_y,
            monitors,
            capture_ms: t0.elapsed().as_millis() as u64,
            image_url,
        };

        {
            let mut map = self.sessions.write();
            let mut order = self.session_order.write();
            map.insert(id.clone(), session);
            order.push(id);
            while order.len() > 1 {
                let old = order.remove(0);
                map.remove(&old);
            }
        }
        *self.latest_meta.write() = Some(meta.clone());

        Ok(meta)
    }

    /// Release full-monitor capture framebuffers immediately once selection ends.
    pub fn clear_sessions(&self) {
        self.sessions.write().clear();
        self.session_order.write().clear();
        *self.latest_meta.write() = None;
    }

    /// Trim capture memory during idle periods while preserving any referenced crop IDs.
    pub fn trim_idle(&self, keep_latest_crops: usize) -> usize {
        self.trim_idle_preserving(&HashSet::new(), keep_latest_crops)
    }

    pub fn trim_idle_preserving(
        &self,
        keep_ids: &HashSet<String>,
        keep_latest_crops: usize,
    ) -> usize {
        self.clear_sessions();
        let mut map = self.crops.write();
        let mut order = self.crop_order.write();
        let before = map.len();
        let mut kept_non_pinned = 0usize;
        let mut new_order = Vec::with_capacity(order.len());
        for id in order.iter().rev() {
            if keep_ids.contains(id) {
                new_order.push(id.clone());
            } else if kept_non_pinned < keep_latest_crops {
                kept_non_pinned += 1;
                new_order.push(id.clone());
            }
        }
        new_order.reverse();
        let keep_set: HashSet<String> = new_order.iter().cloned().collect();
        map.retain(|k, _| keep_set.contains(k));
        *order = new_order;
        before.saturating_sub(map.len())
    }

    pub fn capture_virtual_screen(&self, trigger_mode: &str) -> Result<CaptureSessionMeta, String> {
        self.capture_active_monitor(trigger_mode, None)
    }

    pub fn get_session_jpeg(&self, id: &str) -> Option<Arc<Vec<u8>>> {
        self.sessions.read().get(id).map(|s| s.encoded_jpeg.clone())
    }

    pub fn get_crop_png(&self, id: &str) -> Option<Arc<Vec<u8>>> {
        self.crops.read().get(id).map(|c| c.encoded_png.clone())
    }

    pub fn get_crop(&self, id: &str) -> Option<Arc<CropItem>> {
        self.crops.read().get(id).cloned()
    }

    /// Crop directly from the in-memory monitor snapshot (< 5 ms, zero disk I/O).
    pub fn crop_from_session(
        &self,
        session_id: &str,
        phys_rect: Rect,
    ) -> Result<Arc<CropItem>, String> {
        let session = self
            .sessions
            .read()
            .get(session_id)
            .cloned()
            .ok_or_else(|| "capture session expired".to_string())?;

        let rel_x = (phys_rect.x - session.capture_bounds.x).max(0) as u32;
        let rel_y = (phys_rect.y - session.capture_bounds.y).max(0) as u32;
        let max_w = session.image.width().saturating_sub(rel_x);
        let max_h = session.image.height().saturating_sub(rel_y);
        let w = (phys_rect.w.max(1) as u32).min(max_w).max(1);
        let h = (phys_rect.h.max(1) as u32).min(max_h).max(1);

        let cropped = image::imageops::crop_imm(&*session.image, rel_x, rel_y, w, h).to_image();

        let scale_factor = session
            .monitors
            .get(session.active_monitor_index)
            .map(|m| m.scale_factor)
            .unwrap_or(1.0);

        self.store_crop_image(
            cropped,
            Rect {
                x: session.capture_bounds.x + rel_x as i32,
                y: session.capture_bounds.y + rel_y as i32,
                w: w as i32,
                h: h as i32,
            },
            scale_factor,
        )
    }

    pub fn store_crop_image(
        &self,
        img: RgbaImage,
        phys_rect: Rect,
        scale_factor: f64,
    ) -> Result<Arc<CropItem>, String> {
        let encoded_png = encode_png(&img)?;
        let data_url = if encoded_png.len() > 220_000 {
            if let Ok(jpg) = encode_jpeg(&img, 92) {
                format!(
                    "data:image/jpeg;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&jpg)
                )
            } else {
                format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&encoded_png)
                )
            }
        } else {
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&encoded_png)
            )
        };
        let thumb_jpeg = make_thumbnail_jpeg(&img, 280)?;
        let id = Uuid::new_v4().to_string();
        let item = Arc::new(CropItem {
            id: id.clone(),
            image: Arc::new(img),
            encoded_png: Arc::new(encoded_png),
            data_url,
            thumb_jpeg: Arc::new(thumb_jpeg),
            phys_rect,
            scale_factor,
        });

        let mut map = self.crops.write();
        let mut order = self.crop_order.write();
        map.insert(id.clone(), item.clone());
        order.push(id);
        while order.len() > 4 {
            let old = order.remove(0);
            map.remove(&old);
        }
        Ok(item)
    }
}

pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut cursor = Cursor::new(&mut buf);
    img.write_to(&mut cursor, ImageFormat::Png)
        .map_err(|e| format!("png encode failed: {e}"))?;
    Ok(buf)
}

pub fn encode_jpeg(img: &RgbaImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    enc.encode_image(&rgb)
        .map_err(|e| format!("jpeg encode failed: {e}"))?;
    Ok(buf)
}

pub fn make_thumbnail_jpeg(img: &RgbaImage, max_w: u32) -> Result<Vec<u8>, String> {
    let (w, h) = img.dimensions();
    if w <= max_w {
        return encode_jpeg(img, 82);
    }
    let scale = max_w as f32 / w.max(1) as f32;
    let nh = ((h as f32) * scale).round().max(1.0) as u32;
    let resized = image::imageops::resize(img, max_w, nh, FilterType::Triangle);
    encode_jpeg(&resized, 82)
}

/// Fast 64-bit perceptual difference hash for Live Region Watch Mode (< 0.5 ms).
pub fn region_dhash(img: &RgbaImage) -> u64 {
    let small = image::imageops::resize(img, 9, 8, FilterType::Nearest);
    let mut hash: u64 = 0;
    let mut bit = 0;
    for y in 0..8 {
        for x in 0..8 {
            let p1 = small.get_pixel(x, y);
            let p2 = small.get_pixel(x + 1, y);
            let l1 = (p1[0] as u32 * 299 + p1[1] as u32 * 587 + p1[2] as u32 * 114) / 1000;
            let l2 = (p2[0] as u32 * 299 + p2[1] as u32 * 587 + p2[2] as u32 * 114) / 1000;
            if l1 > l2 {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    hash
}

#[cfg(windows)]
pub fn query_display_topology() -> Result<(Rect, Vec<MonitorInfo>, i32, i32), String> {
    use windows::Win32::Foundation::{BOOL, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows::Win32::UI::HiDpi::{
        GetDpiForMonitor, SetProcessDpiAwarenessContext,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if vw <= 0 || vh <= 0 {
            return Err("virtual screen dimensions unavailable".into());
        }
        let virtual_bounds = Rect {
            x: vx,
            y: vy,
            w: vw,
            h: vh,
        };

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);

        struct Collector {
            vx: i32,
            vy: i32,
            list: Vec<MonitorInfo>,
        }

        unsafe extern "system" fn enum_cb(
            hmon: HMONITOR,
            _hdc: HDC,
            _rect: *mut RECT,
            lparam: LPARAM,
        ) -> BOOL {
            let col = &mut *(lparam.0 as *mut Collector);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _ as *mut _).as_bool() {
                let r = info.monitorInfo.rcMonitor;
                let mut dpi_x: u32 = 96;
                let mut dpi_y: u32 = 96;
                let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
                let name_end = info
                    .szDevice
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szDevice.len());
                let name = String::from_utf16_lossy(&info.szDevice[..name_end]);
                let idx = col.list.len();
                col.list.push(MonitorInfo {
                    index: idx,
                    name,
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                    rel_x: r.left - col.vx,
                    rel_y: r.top - col.vy,
                    scale_factor: (dpi_x as f64 / 96.0).max(0.5),
                    primary: (info.monitorInfo.dwFlags & 1) != 0,
                });
            }
            BOOL(1)
        }

        let mut collector = Collector {
            vx,
            vy,
            list: Vec::new(),
        };
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_cb),
            LPARAM(&mut collector as *mut Collector as isize),
        );

        Ok((virtual_bounds, collector.list, pt.x - vx, pt.y - vy))
    }
}

/// Fast native Win32 GDI BitBlt capture of any virtual-screen physical rectangle.
/// Captures a full dual-monitor desktop in ~15–35 ms and a small watch region in < 3 ms.
#[cfg(windows)]
pub fn capture_rect_rgba(rect: Rect) -> Result<RgbaImage, String> {
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS, SRCCOPY,
    };

    if rect.w <= 0 || rect.h <= 0 {
        return Err("invalid capture rect".into());
    }
    let w = rect.w;
    let h = rect.h;

    unsafe {
        let hdc_screen = GetDC(None);
        if hdc_screen.is_invalid() {
            return Err("GetDC(screen) failed".into());
        }
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbm = CreateCompatibleBitmap(hdc_screen, w, h);
        if hbm.is_invalid() {
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(None, hdc_screen);
            return Err("CreateCompatibleBitmap failed".into());
        }
        let old = SelectObject(hdc_mem, hbm);

        // Note: On Windows 10/11 DWM, SRCCOPY captures composed windows directly and avoids
        // CAPTUREBLT's 0x80070005 (E_ACCESSDENIED) failure on elevated/protected surfaces!
        let blit_res = BitBlt(
            hdc_mem,
            0,
            0,
            w,
            h,
            hdc_screen,
            rect.x,
            rect.y,
            SRCCOPY,
        );

        // CRITICAL Win32 rule: hbm MUST be unselected from hdc_mem BEFORE calling GetDIBits!
        SelectObject(hdc_mem, old);

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB: row 0 is top
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        let lines = if blit_res.is_ok() {
            GetDIBits(
                hdc_mem,
                hbm,
                0,
                h as u32,
                Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        let _ = DeleteObject(hbm);
        let _ = DeleteDC(hdc_mem);
        let _ = ReleaseDC(None, hdc_screen);

        if let Err(e) = blit_res {
            return Err(format!("BitBlt failed ({w}x{h} at {},{}): {e}", rect.x, rect.y));
        }
        if lines == 0 {
            return Err(format!("GetDIBits returned 0 lines ({w}x{h})"));
        }

        // Convert BGRA -> RGBA in place
        for px in buf.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }

        ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(w as u32, h as u32, buf)
            .ok_or_else(|| "image buffer size mismatch".into())
    }
}

/// Write an HTML fragment (e.g. a reconstructed table) to the Windows clipboard using CF_HTML,
/// allowing direct rich-table paste into Excel & Word!
#[cfg(windows)]
pub fn write_html_clipboard(html_fragment: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    let prefix = "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n";
    let html_head = "<html><body><!--StartFragment-->";
    let html_tail = "<!--EndFragment--></body></html>";

    let start_html = prefix.len();
    let start_frag = start_html + html_head.len();
    let end_frag = start_frag + html_fragment.len();
    let end_html = end_frag + html_tail.len();

    let payload = format!(
        "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_frag:010}\r\nEndFragment:{end_frag:010}\r\n{html_head}{html_fragment}{html_tail}\0"
    );

    unsafe {
        let fmt_name: Vec<u16> = "HTML Format\0".encode_utf16().collect();
        let cf_html = RegisterClipboardFormatW(PCWSTR(fmt_name.as_ptr()));
        if cf_html == 0 {
            return Err("RegisterClipboardFormatW(HTML Format) failed".into());
        }

        OpenClipboard(None).map_err(|e| format!("OpenClipboard failed: {e}"))?;
        let _ = EmptyClipboard();

        let bytes = payload.as_bytes();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len())
            .map_err(|e| {
                let _ = CloseClipboard();
                format!("GlobalAlloc failed: {e}")
            })?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return Err("GlobalLock failed".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(hmem);

        let res = SetClipboardData(cf_html, HANDLE(hmem.0));
        let _ = CloseClipboard();
        res.map_err(|e| format!("SetClipboardData failed: {e}"))?;
        Ok(())
    }
}

/// Read an image directly from Windows clipboard (CF_DIB) for Ctrl+V OCR.
#[cfg(windows)]
pub fn read_clipboard_image() -> Result<RgbaImage, String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

    const CF_DIB: u32 = 8;

    unsafe {
        if IsClipboardFormatAvailable(CF_DIB).is_err() {
            return Err("剪贴板中没有图片".into());
        }
        OpenClipboard(None).map_err(|e| format!("OpenClipboard failed: {e}"))?;
        let handle = match GetClipboardData(CF_DIB) {
            Ok(h) => h,
            Err(e) => {
                let _ = CloseClipboard();
                return Err(format!("GetClipboardData failed: {e}"));
            }
        };
        let hglobal = HGLOBAL(handle.0);
        let ptr = GlobalLock(hglobal) as *const u8;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return Err("GlobalLock(CF_DIB) failed".into());
        }

        let header = std::ptr::read_unaligned(ptr as *const BITMAPINFOHEADER);
        let width = header.biWidth.unsigned_abs();
        let height = header.biHeight.unsigned_abs();
        let top_down = header.biHeight < 0;
        let bpp = header.biBitCount;

        if width == 0 || height == 0 || (bpp != 24 && bpp != 32) {
            let _ = GlobalUnlock(hglobal);
            let _ = CloseClipboard();
            return Err(format!("不支持的剪贴板位图格式 ({width}x{height}, {bpp}bpp)"));
        }

        // Handle BI_BITFIELDS (compression == 3) extra 12 bytes for masks when header is BITMAPINFOHEADER (40B)
        let extra = if header.biCompression == 3 && header.biSize == 40 {
            12usize
        } else {
            0usize
        };
        let data_ptr = ptr.add(header.biSize as usize + extra);
        let stride = (((width * bpp as u32) + 31) / 32 * 4) as usize;

        let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
        for y in 0..height as usize {
            let src_y = if top_down { y } else { height as usize - 1 - y };
            let row = std::slice::from_raw_parts(data_ptr.add(src_y * stride), stride);
            for x in 0..width as usize {
                let dst = (y * width as usize + x) * 4;
                if bpp == 32 {
                    let s = x * 4;
                    out[dst] = row[s + 2];
                    out[dst + 1] = row[s + 1];
                    out[dst + 2] = row[s];
                    out[dst + 3] = 255;
                } else {
                    let s = x * 3;
                    out[dst] = row[s + 2];
                    out[dst + 1] = row[s + 1];
                    out[dst + 2] = row[s];
                    out[dst + 3] = 255;
                }
            }
        }

        let _ = GlobalUnlock(hglobal);
        let _ = CloseClipboard();

        ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, out)
            .ok_or_else(|| "clipboard image conversion failed".into())
    }
}

/// Write an RGBA image to Windows clipboard as standard bottom-up 32-bit CF_DIB
/// so screenshots can be directly Ctrl+V pasted into any app or back into OXO OCR!
#[cfg(windows)]
pub fn write_clipboard_image(img: &RgbaImage) -> Result<(), String> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    const CF_DIB: u32 = 8;
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return Err("empty image".into());
    }

    let header_size = std::mem::size_of::<BITMAPINFOHEADER>();
    let pixel_bytes = (w as usize) * (h as usize) * 4;
    let total_size = header_size + pixel_bytes;

    let header = BITMAPINFOHEADER {
        biSize: header_size as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: pixel_bytes as u32,
        ..Default::default()
    };

    unsafe {
        OpenClipboard(None).map_err(|e| format!("OpenClipboard failed: {e}"))?;
        let _ = EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, total_size).map_err(|e| {
            let _ = CloseClipboard();
            format!("GlobalAlloc failed: {e}")
        })?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return Err("GlobalLock failed".into());
        }

        std::ptr::write_unaligned(ptr as *mut BITMAPINFOHEADER, header);
        let dst_pixels = std::slice::from_raw_parts_mut(ptr.add(header_size), pixel_bytes);
        let raw = img.as_raw();
        let row_len = (w as usize) * 4;
        for y in 0..(h as usize) {
            let src_row = &raw[(h as usize - 1 - y) * row_len..(h as usize - y) * row_len];
            let dst_row = &mut dst_pixels[y * row_len..(y + 1) * row_len];
            for x in 0..(w as usize) {
                let i = x * 4;
                dst_row[i] = src_row[i + 2];
                dst_row[i + 1] = src_row[i + 1];
                dst_row[i + 2] = src_row[i];
                dst_row[i + 3] = 255;
            }
        }

        let _ = GlobalUnlock(hmem);
        let res = SetClipboardData(CF_DIB, HANDLE(hmem.0));
        let _ = CloseClipboard();
        res.map_err(|e| format!("SetClipboardData(CF_DIB) failed: {e}"))?;
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn query_display_topology() -> Result<(Rect, Vec<MonitorInfo>, i32, i32), String> {
    Err("Windows only".into())
}
#[cfg(not(windows))]
pub fn capture_rect_rgba(_rect: Rect) -> Result<RgbaImage, String> {
    Err("Windows only".into())
}
#[cfg(not(windows))]
pub fn write_html_clipboard(_html_fragment: &str) -> Result<(), String> {
    Err("Windows only".into())
}
#[cfg(not(windows))]
pub fn read_clipboard_image() -> Result<RgbaImage, String> {
    Err("Windows only".into())
}
#[cfg(not(windows))]
pub fn write_clipboard_image(_img: &RgbaImage) -> Result<(), String> {
    Err("Windows only".into())
}
