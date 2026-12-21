pub mod block_merger;
pub mod color_sampler;

use crate::hotkeys;
use crate::models::{OverlayInitPayload, Rect};
use crate::AppState;
use parking_lot::RwLock;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

pub const WEBVIEW_BROWSER_ARGS: &str = "--no-proxy-server";

pub struct OverlayEntry {
    pub payload: OverlayInitPayload,
    pub watch_active: Arc<AtomicBool>,
    pub click_through: bool,
    pub pinned: bool,
}

pub struct OverlayManager {
    entries: RwLock<HashMap<String, OverlayEntry>>,
    order: RwLock<Vec<String>>,
}

impl OverlayManager {
    pub fn new() -> Self {
        Self {
            entries: RwLock::new(HashMap::new()),
            order: RwLock::new(Vec::new()),
        }
    }

    pub fn has_any(&self) -> bool {
        !self.entries.read().is_empty()
    }

    pub fn has_watching(&self) -> bool {
        self.entries
            .read()
            .values()
            .any(|e| e.watch_active.load(Ordering::Relaxed))
    }

    pub fn pinned_crop_ids(&self) -> HashSet<String> {
        self.entries
            .read()
            .values()
            .filter(|e| e.pinned || e.watch_active.load(Ordering::Relaxed))
            .map(|e| e.payload.crop_id.clone())
            .collect()
    }

    /// Close all non-pinned, non-watching idle overlay boxes and sync Escape hotkey state.
    pub fn close_idle_unpinned(&self, app: &AppHandle) -> usize {
        let to_close: Vec<String> = self
            .entries
            .read()
            .iter()
            .filter(|(_, e)| !e.pinned && !e.watch_active.load(Ordering::Relaxed))
            .map(|(k, _)| k.clone())
            .collect();
        let count = to_close.len();
        for id in to_close {
            self.remove(&id);
            let label = format!("overlay-{id}");
            if let Some(win) = app.get_webview_window(&label) {
                let _ = win.close();
            }
        }
        if count > 0 {
            hotkeys::sync_escape_shortcut(app);
        }
        count
    }

    pub fn upsert_payload(&self, id: &str, payload: OverlayInitPayload) {
        let mut map = self.entries.write();
        if let Some(existing) = map.get_mut(id) {
            existing.payload = payload;
        } else {
            map.insert(
                id.to_string(),
                OverlayEntry {
                    payload,
                    watch_active: Arc::new(AtomicBool::new(false)),
                    click_through: false,
                    pinned: false,
                },
            );
            let mut ord = self.order.write();
            ord.retain(|x| x != id);
            ord.push(id.to_string());
        }
    }

    pub fn get_payload(&self, id: &str) -> Option<OverlayInitPayload> {
        self.entries.read().get(id).map(|e| e.payload.clone())
    }

    pub fn set_click_through(&self, id: &str, enabled: bool) {
        if let Some(e) = self.entries.write().get_mut(id) {
            e.click_through = enabled;
        }
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) {
        if let Some(e) = self.entries.write().get_mut(id) {
            e.pinned = pinned;
        }
    }

    pub fn set_watch(&self, id: &str, active: bool) -> Option<Arc<AtomicBool>> {
        let map = self.entries.read();
        let entry = map.get(id)?;
        entry.watch_active.store(active, Ordering::SeqCst);
        Some(entry.watch_active.clone())
    }

    pub fn remove(&self, id: &str) {
        if let Some(entry) = self.entries.write().remove(id) {
            entry.watch_active.store(false, Ordering::SeqCst);
        }
        self.order.write().retain(|x| x != id);
    }

    /// Close the most recently spawned overlay box (invoked when user presses global `Esc`).
    pub fn close_latest(&self, app: &AppHandle) -> bool {
        let latest = self.order.read().last().cloned();
        if let Some(id) = latest {
            self.remove(&id);
            let label = format!("overlay-{id}");
            if let Some(win) = app.get_webview_window(&label) {
                let _ = win.close();
            }
            return true;
        }
        false
    }

    /// Close all non-pinned overlays when user starts a fresh unpinned capture.
    pub fn close_unpinned(&self, app: &AppHandle) {
        let to_close: Vec<String> = self
            .entries
            .read()
            .iter()
            .filter(|(_, e)| !e.pinned)
            .map(|(k, _)| k.clone())
            .collect();
        for id in to_close {
            self.remove(&id);
            let label = format!("overlay-{id}");
            if let Some(win) = app.get_webview_window(&label) {
                let _ = win.close();
            }
        }
    }

    pub fn unlock_all_click_through(&self, app: &AppHandle) -> usize {
        let mut count = 0;
        let mut map = self.entries.write();
        for (id, entry) in map.iter_mut() {
            if entry.click_through {
                entry.click_through = false;
                let label = format!("overlay-{id}");
                if let Some(win) = app.get_webview_window(&label) {
                    let _ = win.set_ignore_cursor_events(false);
                    let _ = win.emit("overlay:click-through-changed", false);
                    count += 1;
                }
            }
        }
        count
    }

    pub fn list_ids(&self) -> Vec<String> {
        self.entries.read().keys().cloned().collect()
    }
}

pub fn compute_header_phys_h(scale_factor: f64) -> i32 {
    (40.0 * scale_factor.max(1.0)).round() as i32
}

#[cfg(windows)]
fn monitor_work_bounds(x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let r = mi.rcWork;
            return Some((r.left, r.top, r.right, r.bottom));
        }
    }
    None
}

/// Spawn a native frameless, transparent, always-on-top floating window where the function bar
/// sits in a dedicated band strictly ABOVE `phys_rect` so controls never overlap translated text.
pub fn spawn_overlay_window(
    app: &AppHandle,
    overlay_id: &str,
    phys_rect: Rect,
    scale_factor: f64,
) -> Result<WebviewWindow, String> {
    let label = format!("overlay-{overlay_id}");
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.close();
    }

    let scale = scale_factor.max(1.0);
    let header_phys_h = compute_header_phys_h(scale);
    let min_bar_phys_w = (540.0 * scale).round() as i32;
    let min_stage_phys_h = (56.0 * scale).round() as i32;

    let win_w = phys_rect.w.max(min_bar_phys_w);
    let win_h = header_phys_h + phys_rect.h.max(min_stage_phys_h);
    let mut win_x = phys_rect.x;
    let mut win_y = phys_rect.y - header_phys_h;

    #[cfg(windows)]
    if let Some((ml, mt, mr, mb)) = monitor_work_bounds(phys_rect.x, phys_rect.y) {
        win_y = win_y.max(mt).min((mb - win_h).max(mt));
        win_x = win_x.min((mr - win_w).max(ml)).max(ml);
    }

    let url = format!("index.html#overlay?id={overlay_id}");
    let win = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
        .title("OXO Translation Overlay")
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(true)
        .visible(false)
        .additional_browser_args(WEBVIEW_BROWSER_ARGS)
        .build()
        .map_err(|e| format!("spawn overlay window failed: {e}"))?;

    let _ = win.set_position(PhysicalPosition::new(win_x, win_y));
    let _ = win.set_size(PhysicalSize::new(win_w as u32, win_h as u32));

    set_window_exclude_from_capture(&win, true);

    // Ensure OS-level close (e.g. Alt+F4) cleans up entry & unregisters temporary Esc hook!
    let app_handle = app.clone();
    let oid = overlay_id.to_string();
    win.on_window_event(move |ev| {
        if matches!(ev, WindowEvent::Destroyed) {
            let st = app_handle.state::<AppState>();
            st.overlays.remove(&oid);
            hotkeys::sync_escape_shortcut(&app_handle);
        }
    });

    let _ = win.show();
    position_window_physical_topmost(
        &win,
        Rect {
            x: win_x,
            y: win_y,
            w: win_w,
            h: win_h,
        },
        false,
    );

    // Activate temporary global `Esc` shortcut while overlay is visible!
    hotkeys::sync_escape_shortcut(app);
    Ok(win)
}

#[cfg(windows)]
pub fn position_window_physical_topmost(win: &WebviewWindow, rect: Rect, activate: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetForegroundWindow, SetWindowPos, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_SHOWWINDOW,
    };

    if let Ok(raw_hwnd) = win.hwnd() {
        let hwnd = HWND(raw_hwnd.0);
        let flags = if activate {
            SWP_SHOWWINDOW | SWP_FRAMECHANGED
        } else {
            SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_FRAMECHANGED
        };
        unsafe {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, rect.x, rect.y, rect.w, rect.h, flags);
            if activate {
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn position_window_physical_topmost(_win: &WebviewWindow, _rect: Rect, _activate: bool) {}

#[cfg(windows)]
pub fn set_window_exclude_from_capture(win: &WebviewWindow, exclude: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };

    if let Ok(raw_hwnd) = win.hwnd() {
        let hwnd = HWND(raw_hwnd.0);
        let affinity = if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd, affinity);
        }
    }
}

#[cfg(not(windows))]
pub fn set_window_exclude_from_capture(_win: &WebviewWindow, _exclude: bool) {}

#[cfg(test)]
mod tests {
    use super::WEBVIEW_BROWSER_ARGS;

    #[test]
    fn webview_browser_args_match_tauri_conf() {
        let raw = include_str!("../../tauri.conf.json");
        let parsed: serde_json::Value = serde_json::from_str(raw).expect("valid tauri.conf.json");
        let windows = parsed["app"]["windows"].as_array().expect("windows array");
        assert!(!windows.is_empty());
        for win in windows {
            let label = win["label"].as_str().unwrap_or("unknown");
            let args = win["additionalBrowserArgs"].as_str().unwrap_or("");
            assert_eq!(
                args, WEBVIEW_BROWSER_ARGS,
                "window '{label}' additionalBrowserArgs must match overlay WEBVIEW_BROWSER_ARGS"
            );
        }
    }
}
