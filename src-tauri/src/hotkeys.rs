use crate::commands;
use crate::models::HotkeyConfig;
use crate::AppState;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::OnceLock;
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyConflict {
    pub id: String,
    pub key: String,
    pub error: String,
}

static LAST_FIRED: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

fn is_debounced(action: &str, min_gap_ms: u128) -> bool {
    let map = LAST_FIRED.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock();
    let now = Instant::now();
    if let Some(prev) = guard.get(action) {
        if now.duration_since(*prev).as_millis() < min_gap_ms {
            return true;
        }
    }
    guard.insert(action.to_string(), now);
    false
}

/// Normalizes user-friendly Windows hotkey notation (`Win+...`, `Ctrl+...`, `PrintScreen`)
/// into Tauri's canonical `Shortcut` parser format.
pub fn normalize_shortcut(raw: &str) -> String {
    raw.split('+')
        .map(|part| match part.trim().to_uppercase().as_str() {
            "WIN" | "META" | "CMD" => "Super".to_string(),
            "CTRL" => "Control".to_string(),
            "PRTSC" | "PRTSCN" => "PrintScreen".to_string(),
            "SPACEBAR" => "Space".to_string(),
            "~" | "`" => "Backquote".to_string(),
            _ => part.trim().to_string(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

pub fn apply_hotkeys(app: &AppHandle, cfg: &HotkeyConfig) -> Vec<HotkeyConflict> {
    let state = app.state::<AppState>();
    let _ = app.global_shortcut().unregister_all();
    state.esc_registered.store(false, Ordering::SeqCst);

    let mut conflicts = Vec::new();
    let mut seen_keys = HashSet::new();

    let bindings: Vec<(&str, &str)> = vec![
        ("inPlaceTranslate", cfg.in_place_translate.as_str()),
        ("capture", cfg.capture.as_str()),
        ("captureTable", cfg.capture_table.as_str()),
        ("translateClipboard", cfg.translate_clipboard.as_str()),
        ("showMain", cfg.show_main.as_str()),
        ("unlockClickThrough", cfg.unlock_click_through.as_str()),
    ];

    for (id, key_str) in bindings {
        let trimmed = key_str.trim();
        if trimmed.is_empty() {
            continue;
        }
        let canonical = normalize_shortcut(trimmed);
        let dedup_key = canonical.to_uppercase();
        if !seen_keys.insert(dedup_key) {
            conflicts.push(HotkeyConflict {
                id: id.to_string(),
                key: trimmed.to_string(),
                error: "与其他功能热键重复".to_string(),
            });
            continue;
        }

        let parsed: Result<Shortcut, _> = canonical.parse();
        let Ok(shortcut) = parsed else {
            conflicts.push(HotkeyConflict {
                id: id.to_string(),
                key: trimmed.to_string(),
                error: "不支持的热键格式".to_string(),
            });
            continue;
        };

        let action_id = id.to_string();
        let res = app.global_shortcut().on_shortcut(shortcut, move |handle, _sc, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            if is_debounced(&action_id, 260) {
                return;
            }
            let h = handle.clone();
            let act = action_id.clone();
            tauri::async_runtime::spawn(async move {
                dispatch_hotkey_action(&h, &act).await;
            });
        });

        if let Err(e) = res {
            conflicts.push(HotkeyConflict {
                id: id.to_string(),
                key: trimmed.to_string(),
                error: format!("已被其他程序占用 ({e})"),
            });
        }
    }

    *state.hotkey_conflicts.write() = conflicts.clone();
    let _ = app.emit("hotkey:conflicts", &conflicts);

    // Re-sync temporary Escape hook if selector or any overlay is currently open
    sync_escape_shortcut(app);
    conflicts
}

/// Temporarily pause all global shortcuts while the user is recording a new key in Settings
/// so pressing an existing shortcut doesn't trigger a screenshot mid-recording!
pub fn set_hotkeys_paused(app: &AppHandle, paused: bool) {
    let state = app.state::<AppState>();
    if paused {
        let _ = app.global_shortcut().unregister_all();
        state.esc_registered.store(false, Ordering::SeqCst);
    } else {
        let cfg = state.config.read().hotkeys.clone();
        let _ = apply_hotkeys(app, &cfg);
    }
}

/// Dynamically registers `Escape` ONLY while the capture selector OR at least one real-time
/// translation / pinned image box is open on screen — and IMMEDIATELY unregisters `Escape`
/// the instant all overlays close so normal `Esc` in every other app is 100% unaffected!
pub fn sync_escape_shortcut(app: &AppHandle) {
    let state = app.state::<AppState>();
    let need_esc = state.selector_active.load(Ordering::SeqCst) || state.overlays.has_any();
    let Ok(esc_sc) = "Escape".parse::<Shortcut>() else { return };

    if need_esc && !state.esc_registered.swap(true, Ordering::SeqCst) {
        let res = app.global_shortcut().on_shortcut(esc_sc, move |handle, _sc, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            if is_debounced("__esc__", 140) {
                return;
            }
            commands::handle_global_escape(handle);
        });
        if res.is_err() {
            state.esc_registered.store(false, Ordering::SeqCst);
        }
    } else if !need_esc && state.esc_registered.swap(false, Ordering::SeqCst) {
        let _ = app.global_shortcut().unregister(esc_sc);
    }
}

pub async fn dispatch_hotkey_action(app: &AppHandle, action: &str) {
    match action {
        "inPlaceTranslate" => {
            let _ = commands::trigger_capture_internal(app, "in_place").await;
        }
        "capture" => {
            let _ = commands::trigger_capture_internal(app, "default").await;
        }
        "captureTable" => {
            let _ = commands::trigger_capture_internal(app, "table").await;
        }
        "translateClipboard" => {
            commands::trigger_clipboard_translate(app).await;
        }
        "showMain" => {
            commands::toggle_main_window(app);
        }
        "unlockClickThrough" => {
            commands::unlock_all_click_through_internal(app);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_windows_hotkey_strings() {
        assert_eq!(normalize_shortcut("Ctrl+Shift+Q"), "Control+Shift+Q");
        assert_eq!(normalize_shortcut("Win+Alt+O"), "Super+Alt+O");
        assert_eq!(normalize_shortcut("Alt+PrtSc"), "Alt+PrintScreen");
        assert!(normalize_shortcut("Control+Shift+Q").parse::<Shortcut>().is_ok());
        assert!("Escape".parse::<Shortcut>().is_ok());
    }
}
