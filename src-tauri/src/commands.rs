use crate::capture::{self, region_dhash, CropItem};
use crate::hotkeys::{self, HotkeyConflict};
use crate::models::{
    AppConfig, CaptureSessionMeta, DocBlock, HistoryRecord, IdlePurgeReport,
    LocalModelRuntimeStatus, OcrLangPack, OcrResult, OverlayInitPayload, ProviderHealthInfo, Rect,
    TableModel, TranslateResult,
};
use crate::ocr;
use crate::overlay::{self, block_merger};
use crate::storage::{self, config as cfg_store, secrets};
use crate::memory;
use crate::structure::{layout, table};
use crate::translate::resolve_direction;
use crate::AppState;
use base64::Engine as _;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_clipboard_manager::ClipboardExt as _;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MainOcrPayload {
    pub crop_id: String,
    pub crop_url: String,
    pub thumb_data_url: String,
    pub mode: String, // "text" | "table"
    pub ocr: OcrResult,
    pub table: Option<TableModel>,
    pub looks_like_table: bool,
    pub doc_blocks: Vec<DocBlock>,
    pub history_id: Option<i64>,
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

pub fn hide_main_window_to_tray(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
        let _ = app.emit("app:hidden-to-tray", true);
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if let Some(w) = app_clone.get_webview_window("main") {
                if !w.is_visible().unwrap_or(false) {
                    memory::trim_idle_memory(&app_clone, 1);
                }
            }
        });
    }
}

pub fn toggle_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let is_fg = is_window_foreground_and_restored(&win);
        if is_fg {
            hide_main_window_to_tray(app);
        } else {
            show_main_window(app);
        }
    }
}

#[cfg(windows)]
fn is_window_foreground_and_restored(win: &tauri::WebviewWindow) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic, IsWindowVisible};
    if let Ok(raw) = win.hwnd() {
        let hwnd = HWND(raw.0);
        unsafe {
            return IsWindowVisible(hwnd).as_bool()
                && !IsIconic(hwnd).as_bool()
                && GetForegroundWindow() == hwnd;
        }
    }
    win.is_visible().unwrap_or(false) && win.is_focused().unwrap_or(false)
}

#[cfg(not(windows))]
fn is_window_foreground_and_restored(win: &tauri::WebviewWindow) -> bool {
    win.is_visible().unwrap_or(false) && win.is_focused().unwrap_or(false)
}

/// Invoked when the dynamic global `Escape` shortcut fires while selector or any overlay box is active.
pub fn handle_global_escape(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.selector_active.swap(false, Ordering::SeqCst) {
        state.capture.clear_sessions();
        if let Some(win) = app.get_webview_window("selector") {
            memory::hide_selector_and_release(&win, true);
        }
        hotkeys::sync_escape_shortcut(app);
        return;
    }
    let _ = state.overlays.close_latest(app);
    hotkeys::sync_escape_shortcut(app);
}

pub fn unlock_all_click_through_internal(app: &AppHandle) {
    let state = app.state::<AppState>();
    let count = state.overlays.unlock_all_click_through(app);
    let _ = app.emit("app:toast", format!("已解除 {count} 个窗口的鼠标穿透"));
}

/// Trigger capture session: grabs active monitor under cursor in RAM (~15 ms), warms healthy translator,
/// positions & shows pre-warmed opaque selector window via atomic Win32 SetWindowPos.
pub async fn trigger_capture_internal(app: &AppHandle, raw_mode: &str) -> Result<CaptureSessionMeta, String> {
    trigger_capture_for_monitor(app, raw_mode, None).await
}

struct CaptureFlightGuard<'a>(&'a std::sync::atomic::AtomicBool);

impl Drop for CaptureFlightGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub async fn trigger_capture_for_monitor(
    app: &AppHandle,
    raw_mode: &str,
    monitor_index: Option<usize>,
) -> Result<CaptureSessionMeta, String> {
    let state = app.state::<AppState>();
    if state.capture_in_flight.swap(true, Ordering::SeqCst) {
        return Err("截图会话正在初始化，请稍候".into());
    }
    let _flight_guard = CaptureFlightGuard(&state.capture_in_flight);
    // Self-healing: if selector was already visible (e.g. re-pressed hotkey or switching monitor),
    // hide it briefly so we capture the clean desktop underneath instead of deadlocking!
    if let Some(sel_win) = app.get_webview_window("selector") {
        if sel_win.is_visible().unwrap_or(false) {
            let _ = sel_win.hide();
            tokio::time::sleep(Duration::from_millis(35)).await;
        }
    }
    state
        .local_models
        .wake_in_background(app, state.config.read().clone());
    state.selector_active.store(true, Ordering::SeqCst);

    let trigger_mode = if raw_mode == "default" {
        state.config.read().capture.default_mode.clone()
    } else {
        raw_mode.to_string()
    };

    // Pre-warm healthy Edge JWT while user selects region (0 ms user wait!)
    let tr = state.translator.clone();
    tauri::async_runtime::spawn(async move {
        tr.prewarm_on_capture().await;
    });

    // Capture target monitor in RAM on blocking thread
    let capture_store = state.capture.clone();
    let mode_clone = trigger_mode.clone();
    let meta = tokio::task::spawn_blocking(move || {
        capture_store.capture_active_monitor(&mode_clone, monitor_index)
    })
    .await
    .map_err(|e| {
        state.selector_active.store(false, Ordering::SeqCst);
        let msg = format!("capture task error: {e}");
        storage::log_line(&msg);
        msg
    })?
    .map_err(|e| {
        state.selector_active.store(false, Ordering::SeqCst);
        storage::log_line(&format!("capture error: {e}"));
        e
    })?;

    storage::log_line(&format!(
        "capture ok: mode={} mon={} bounds={}x{}@{},{} ms={}",
        meta.trigger_mode,
        meta.active_monitor_index,
        meta.capture_bounds.w,
        meta.capture_bounds.h,
        meta.capture_bounds.x,
        meta.capture_bounds.y,
        meta.capture_ms
    ));

    if let Some(sel_win) = app.get_webview_window("selector") {
        let cb = meta.capture_bounds;
        let _ = sel_win.set_position(PhysicalPosition::new(cb.x, cb.y));
        let _ = sel_win.set_size(PhysicalSize::new(cb.w.max(100) as u32, cb.h.max(100) as u32));
        let _ = sel_win.emit("selector:open", &meta);
        let _ = sel_win.show();
        overlay::position_window_physical_topmost(&sel_win, cb, true);
        let _ = sel_win.set_focus();
        hotkeys::sync_escape_shortcut(app);
    } else {
        state.selector_active.store(false, Ordering::SeqCst);
        hotkeys::sync_escape_shortcut(app);
        return Err("selector window missing".into());
    }

    Ok(meta)
}

pub async fn trigger_clipboard_translate(app: &AppHandle) {
    // First check if clipboard contains an image -> OCR it directly!
    if let Ok(img) = capture::read_clipboard_image() {
        show_main_window(app);
        let _ = process_external_image(app, img, "text").await;
        return;
    }
    // Otherwise read clipboard text
    if let Ok(text) = app.clipboard().read_text() {
        if !text.trim().is_empty() {
            show_main_window(app);
            let _ = app.emit("main:clipboard-translate", text);
            return;
        }
    }
    let _ = app.emit("app:toast", "剪贴板没有可识别的图片或文本");
}

#[tauri::command]
pub async fn start_capture_session(
    app: AppHandle,
    trigger_mode: String,
) -> Result<CaptureSessionMeta, String> {
    trigger_capture_internal(&app, &trigger_mode).await
}

#[tauri::command]
pub async fn switch_capture_monitor(
    app: AppHandle,
    monitor_index: usize,
    trigger_mode: String,
) -> Result<CaptureSessionMeta, String> {
    trigger_capture_for_monitor(&app, &trigger_mode, Some(monitor_index)).await
}

#[tauri::command]
pub fn get_active_capture_session(state: State<'_, AppState>) -> Option<CaptureSessionMeta> {
    state.capture.get_latest_meta()
}

#[tauri::command]
pub fn cancel_selection(app: AppHandle, state: State<'_, AppState>) {
    state.selector_active.store(false, Ordering::SeqCst);
    state.capture.clear_sessions();
    if let Some(win) = app.get_webview_window("selector") {
        memory::hide_selector_and_release(&win, false);
    }
    hotkeys::sync_escape_shortcut(&app);
}

#[tauri::command]
pub async fn confirm_selection(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    phys_rect: Rect,
    action: String, // "in_place" | "text" | "table" | "pin" | "copy"
) -> Result<String, String> {
    // Immediately hide selector window for instant visual feedback
    state.selector_active.store(false, Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("selector") {
        memory::hide_selector_and_release(&win, false);
    }

    // Crop directly from RAM (< 5 ms!) then drop full-monitor session buffers immediately
    let crop = state.capture.crop_from_session(&session_id, phys_rect)?;
    state.capture.clear_sessions();
    let crop_id = crop.id.clone();

    // Put the cut screenshot directly onto the Windows clipboard (CF_DIB) so the user can Ctrl+V paste it anywhere!
    let clip_img = crop.image.clone();
    tokio::task::spawn_blocking(move || {
        let _ = capture::write_clipboard_image(&clip_img);
    });

    if action == "copy" {
        hotkeys::sync_escape_shortcut(&app);
        let _ = app.emit("app:toast", "截图已复制到剪贴板，可直接 Ctrl+V 粘贴");
        return Ok(crop_id);
    }

    match action.as_str() {
        "in_place" => {
            state.overlays.close_unpinned(&app);
            let overlay_id = Uuid::new_v4().to_string()[..8].to_string();
            let dir = state.config.read().translate.direction.clone();
            let header_phys_h = overlay::compute_header_phys_h(crop.scale_factor);
            let init_payload = OverlayInitPayload {
                overlay_id: overlay_id.clone(),
                crop_id: crop.id.clone(),
                crop_url: crop.data_url.clone(),
                phys_rect: crop.phys_rect,
                scale_factor: crop.scale_factor,
                header_phys_h,
                mode: "in_place".to_string(),
                direction: dir.clone(),
                ocr: None,
                blocks: Vec::new(),
                provider: String::new(),
                ocr_ms: 0,
                translate_ms: 0,
                status: "loading".to_string(),
                error: None,
            };
            state.overlays.upsert_payload(&overlay_id, init_payload);
            if let Err(err) =
                overlay::spawn_overlay_window(&app, &overlay_id, crop.phys_rect, crop.scale_factor)
            {
                state.overlays.remove(&overlay_id);
                storage::log_line(&format!("spawn_overlay_window failed ({overlay_id}): {err}"));
                let _ = app.emit("app:toast", format!("创建翻译浮窗失败: {err}"));
                return Err(err);
            }

            // Run OCR -> Spatial Block Merge -> Color Sample -> Single-RTT Batch Translation asynchronously
            let app_clone = app.clone();
            let oid = overlay_id.clone();
            let crop_clone = crop.clone();
            tauri::async_runtime::spawn(async move {
                run_overlay_pipeline(&app_clone, &oid, crop_clone, &dir, None).await;
            });
            Ok(overlay_id)
        }
        "pin" => {
            let overlay_id = Uuid::new_v4().to_string()[..8].to_string();
            let dir = state.config.read().translate.direction.clone();
            let header_phys_h = overlay::compute_header_phys_h(crop.scale_factor);
            let init_payload = OverlayInitPayload {
                overlay_id: overlay_id.clone(),
                crop_id: crop.id.clone(),
                crop_url: crop.data_url.clone(),
                phys_rect: crop.phys_rect,
                scale_factor: crop.scale_factor,
                header_phys_h,
                mode: "pin".to_string(),
                direction: dir,
                ocr: None,
                blocks: Vec::new(),
                provider: String::new(),
                ocr_ms: 0,
                translate_ms: 0,
                status: "ready".to_string(),
                error: None,
            };
            state.overlays.upsert_payload(&overlay_id, init_payload);
            state.overlays.set_pinned(&overlay_id, true);
            if let Err(err) =
                overlay::spawn_overlay_window(&app, &overlay_id, crop.phys_rect, crop.scale_factor)
            {
                state.overlays.remove(&overlay_id);
                storage::log_line(&format!("spawn_overlay_window (pin) failed ({overlay_id}): {err}"));
                let _ = app.emit("app:toast", format!("创建贴图浮窗失败: {err}"));
                return Err(err);
            }
            Ok(overlay_id)
        }
        mode => {
            hotkeys::sync_escape_shortcut(&app);
            // "text" or "table" -> show main window & run OCR in background
            show_main_window(&app);
            let thumb_url = format!(
                "data:image/jpeg;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&*crop.thumb_jpeg)
            );
            let _ = app.emit(
                "main:ocr-started",
                serde_json::json!({
                    "cropId": crop.id,
                    "cropUrl": crop.data_url.clone(),
                    "thumbDataUrl": thumb_url,
                    "mode": mode,
                }),
            );
            let app_clone = app.clone();
            let mode_owned = mode.to_string();
            let crop_clone = crop.clone();
            tauri::async_runtime::spawn(async move {
                dispatch_main_ocr(&app_clone, crop_clone, &mode_owned, None, None).await;
            });
            Ok(crop_id)
        }
    }
}

async fn prepare_local_models_for_pipeline(
    app: &AppHandle,
    need_ocr: bool,
    need_translate: bool,
) {
    let state = app.state::<AppState>();
    let cfg = state.config.read().clone();
    state.local_models.touch_activity();
    if need_ocr
        && cfg.ocr.engine == "paddleocr_vl"
        && cfg.ocr.paddle_vl_enabled
        && cfg.ocr.paddle_vl_auto_start
    {
        state
            .local_models
            .ensure_paddle_and_wait(&cfg, Duration::from_millis(4500))
            .await;
        if need_translate && cfg.translate.hy_mt2_enabled && cfg.translate.hy_mt2_auto_start {
            let lm = state.local_models.clone();
            let cfg_clone = cfg.clone();
            tauri::async_runtime::spawn(async move {
                lm.ensure_started(&cfg_clone).await;
            });
        }
    } else if need_translate
        && cfg.translate.hy_mt2_enabled
        && cfg.translate.hy_mt2_auto_start
        && (cfg.translate.provider == "auto" || cfg.translate.provider == "hy_mt2")
    {
        state
            .local_models
            .ensure_hy_mt2_and_wait(&cfg, Duration::from_millis(2500))
            .await;
    }
}

async fn run_overlay_pipeline(
    app: &AppHandle,
    overlay_id: &str,
    crop: Arc<CropItem>,
    direction: &str,
    override_provider: Option<&str>,
) {
    prepare_local_models_for_pipeline(app, true, true).await;
    let state = app.state::<AppState>();
    let cfg = state.config.read().clone();
    let label = format!("overlay-{overlay_id}");
    let header_phys_h = overlay::compute_header_phys_h(crop.scale_factor);

    // 1. OCR in memory (spotting gives exact line bounding boxes)
    let ocr_res = match ocr::recognize_with_task(
        &state.translator.client,
        &crop.image,
        &cfg.ocr,
        "spotting",
        None,
        None,
    )
    .await
    {
        Ok(outcome) => outcome.result,
        Err(e) => {
            let err_payload = OverlayInitPayload {
                overlay_id: overlay_id.to_string(),
                crop_id: crop.id.clone(),
                crop_url: crop.data_url.clone(),
                phys_rect: crop.phys_rect,
                scale_factor: crop.scale_factor,
                header_phys_h,
                mode: "in_place".to_string(),
                direction: direction.to_string(),
                ocr: None,
                blocks: Vec::new(),
                provider: String::new(),
                ocr_ms: 0,
                translate_ms: 0,
                status: "error".to_string(),
                error: Some(e),
            };
            state.overlays.upsert_payload(overlay_id, err_payload.clone());
            if let Some(w) = app.get_webview_window(&label) {
                let _ = w.emit("overlay:updated", &err_payload);
            }
            return;
        }
    };

    let ocr_ms = ocr_res.duration_ms;

    // 2. Spatial Text-Block Merge + Perimeter BG/FG Sampling (~2 ms)
    let mut blocks = block_merger::build_overlay_blocks(&ocr_res.lines, &crop.image);
    if blocks.is_empty() {
        let ready = OverlayInitPayload {
            overlay_id: overlay_id.to_string(),
            crop_id: crop.id.clone(),
            crop_url: crop.data_url.clone(),
            phys_rect: crop.phys_rect,
            scale_factor: crop.scale_factor,
            header_phys_h,
            mode: "in_place".to_string(),
            direction: direction.to_string(),
            ocr: Some(ocr_res),
            blocks: Vec::new(),
            provider: "-".to_string(),
            ocr_ms,
            translate_ms: 0,
            status: "ready".to_string(),
            error: Some("选区内未检测到文字".to_string()),
        };
        state.overlays.upsert_payload(overlay_id, ready.clone());
        if let Some(w) = app.get_webview_window(&label) {
            let _ = w.emit("overlay:updated", &ready);
        }
        return;
    }

    // 3. Group translatable blocks by resolved (from, to) pair -> 1 single batch call per direction!
    let t_tr = Instant::now();
    let mut groups: HashMap<(String, String), Vec<(usize, String)>> = HashMap::new();
    for (idx, b) in blocks.iter().enumerate() {
        if b.skip_translate {
            continue;
        }
        let (from, to) = resolve_direction(&b.source_text, direction);
        if from == to {
            continue;
        }
        groups
            .entry((from, to))
            .or_default()
            .push((idx, b.source_text.clone()));
    }

    let mut used_provider = String::new();
    let mut tr_error: Option<String> = None;

    for ((from, to), group) in groups {
        let texts: Vec<String> = group.iter().map(|(_, s)| s.clone()).collect();
        match state
            .translator
            .translate_batch(&texts, &from, &to, &cfg.translate, override_provider)
            .await
        {
            Ok(batch) => {
                if used_provider.is_empty() {
                    used_provider = batch.provider;
                }
                for ((b_idx, _), item) in group.into_iter().zip(batch.items.into_iter()) {
                    blocks[b_idx].translated_text = item.text;
                    blocks[b_idx].cached = item.cached;
                }
            }
            Err(e) => {
                tr_error = Some(e);
            }
        }
    }

    // Fill untranslated same-lang blocks with original text
    for b in &mut blocks {
        if b.translated_text.is_empty() {
            b.translated_text = b.source_text.clone();
        }
    }

    let translate_ms = t_tr.elapsed().as_millis() as u64;

    // Record history entry in SQLite
    if cfg.history.enabled {
        let combined_src = blocks
            .iter()
            .map(|b| b.source_text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let combined_dst = blocks
            .iter()
            .map(|b| b.translated_text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let ocr_json = serde_json::to_string(&ocr_res).ok();
        let _ = state.db.add_history(
            "in_place",
            &combined_src,
            &combined_dst,
            ocr_json.as_deref(),
            Some(&crop.thumb_jpeg),
            Some(&crop.encoded_png),
            &ocr_res.engine,
            &used_provider,
            ocr_ms + translate_ms,
            cfg.history.max_records,
            cfg.history.retention_days,
        );
        let _ = app.emit("history:changed", true);
    }

    let ready = OverlayInitPayload {
        overlay_id: overlay_id.to_string(),
        crop_id: crop.id.clone(),
        crop_url: crop.data_url.clone(),
        phys_rect: crop.phys_rect,
        scale_factor: crop.scale_factor,
        header_phys_h,
        mode: "in_place".to_string(),
        direction: direction.to_string(),
        ocr: Some(ocr_res),
        blocks,
        provider: if used_provider.is_empty() { "same".into() } else { used_provider },
        ocr_ms,
        translate_ms,
        status: if tr_error.is_some() { "error".into() } else { "ready".into() },
        error: tr_error,
    };

    state.overlays.upsert_payload(overlay_id, ready.clone());
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.emit("overlay:updated", &ready);
    }
}

async fn dispatch_main_ocr(
    app: &AppHandle,
    crop: Arc<CropItem>,
    mode: &str,
    override_engine: Option<&str>,
    override_lang: Option<&str>,
) {
    let state = app.state::<AppState>();
    let cfg = state.config.read().clone();
    let effective_engine = override_engine.unwrap_or(cfg.ocr.engine.as_str());
    prepare_local_models_for_pipeline(
        app,
        effective_engine == "paddleocr_vl",
        cfg.translate.auto_translate,
    )
    .await;

    let task = if mode == "table" { "table" } else { "spotting" };
    match ocr::recognize_with_task(
        &state.translator.client,
        &crop.image,
        &cfg.ocr,
        task,
        override_engine,
        override_lang,
    )
    .await
    {
        Ok(outcome) => {
            let ocr_res = outcome.result;
            let (looks_tbl, tbl) = if let Some(native_tbl) = outcome.table {
                (true, Some(native_tbl))
            } else {
                let looks = table::looks_like_table(&ocr_res.lines, Some(&crop.image));
                let built = if mode == "table" || looks {
                    table::build_table(&ocr_res.lines, Some(&crop.image))
                } else {
                    None
                };
                (looks, built)
            };
            let doc_blocks = layout::build_doc_blocks(&ocr_res.lines, Some(&crop.image));

            let history_id = if cfg.history.enabled {
                let ocr_json = serde_json::to_string(&ocr_res).ok();
                let id = state
                    .db
                    .add_history(
                        mode,
                        &ocr_res.text,
                        "",
                        ocr_json.as_deref(),
                        Some(&crop.thumb_jpeg),
                        Some(&crop.encoded_png),
                        &ocr_res.engine,
                        "",
                        ocr_res.duration_ms,
                        cfg.history.max_records,
                        cfg.history.retention_days,
                    )
                    .ok();
                let _ = app.emit("history:changed", true);
                id
            } else {
                None
            };

            let thumb_url = format!(
                "data:image/jpeg;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&*crop.thumb_jpeg)
            );
            let payload = MainOcrPayload {
                crop_id: crop.id.clone(),
                crop_url: crop.data_url.clone(),
                thumb_data_url: thumb_url,
                mode: mode.to_string(),
                ocr: ocr_res,
                table: tbl,
                looks_like_table: looks_tbl,
                doc_blocks,
                history_id,
            };
            let _ = app.emit("main:ocr-finished", payload);
        }
        Err(e) => {
            let _ = app.emit("main:ocr-error", e);
        }
    }
}

async fn process_external_image(app: &AppHandle, img: image::RgbaImage, mode: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let rect = Rect {
        x: 0,
        y: 0,
        w: img.width() as i32,
        h: img.height() as i32,
    };
    let crop = state.capture.store_crop_image(img, rect, 1.0)?;
    let thumb_url = format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&*crop.thumb_jpeg)
    );
    let _ = app.emit(
        "main:ocr-started",
        serde_json::json!({
            "cropId": crop.id,
            "cropUrl": crop.data_url.clone(),
            "thumbDataUrl": thumb_url,
            "mode": mode,
        }),
    );
    dispatch_main_ocr(app, crop, mode, None, None).await;
    Ok(())
}

#[tauri::command]
pub fn get_overlay_payload(state: State<'_, AppState>, overlay_id: String) -> Option<OverlayInitPayload> {
    state.overlays.get_payload(&overlay_id)
}

#[tauri::command]
pub async fn overlay_retranslate(
    app: AppHandle,
    state: State<'_, AppState>,
    overlay_id: String,
    direction: String,
    provider: Option<String>,
) -> Result<(), String> {
    let existing = state
        .overlays
        .get_payload(&overlay_id)
        .ok_or_else(|| "overlay not found".to_string())?;
    let crop = state
        .capture
        .get_crop(&existing.crop_id)
        .ok_or_else(|| "crop expired".to_string())?;
    run_overlay_pipeline(&app, &overlay_id, crop, &direction, provider.as_deref()).await;
    Ok(())
}

#[tauri::command]
pub fn overlay_set_click_through(
    app: AppHandle,
    state: State<'_, AppState>,
    overlay_id: String,
    enabled: bool,
) -> Result<(), String> {
    state.overlays.set_click_through(&overlay_id, enabled);
    let label = format!("overlay-{overlay_id}");
    if let Some(win) = app.get_webview_window(&label) {
        win.set_ignore_cursor_events(enabled)
            .map_err(|e| format!("set_ignore_cursor_events failed: {e}"))?;
        let _ = win.emit("overlay:click-through-changed", enabled);
    }
    Ok(())
}

#[tauri::command]
pub fn overlay_set_pinned(state: State<'_, AppState>, overlay_id: String, pinned: bool) {
    state.overlays.set_pinned(&overlay_id, pinned);
}

#[tauri::command]
pub fn overlay_toggle_watch(
    app: AppHandle,
    state: State<'_, AppState>,
    overlay_id: String,
    enabled: bool,
) -> Result<(), String> {
    let Some(flag) = state.overlays.set_watch(&overlay_id, enabled) else {
        return Err("overlay not found".into());
    };
    if !enabled {
        return Ok(());
    }
    let payload = state
        .overlays
        .get_payload(&overlay_id)
        .ok_or_else(|| "overlay not found".to_string())?;
    let interval_ms = state.config.read().overlay.watch_interval_ms.clamp(250, 3000);
    let app_clone = app.clone();
    let oid = overlay_id.clone();

    tauri::async_runtime::spawn(async move {
        let mut last_hash: Option<u64> = None;
        while flag.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(interval_ms)).await;
            if !flag.load(Ordering::SeqCst) {
                break;
            }
            let st = app_clone.state::<AppState>();
            let Some(cur) = st.overlays.get_payload(&oid) else {
                break;
            };
            let rect = cur.phys_rect;
            let captured = tokio::task::spawn_blocking(move || capture::capture_rect_rgba(rect))
                .await
                .ok()
                .and_then(|r| r.ok());
            let Some(img) = captured else { continue };
            let hash = region_dhash(&img);
            let changed = last_hash.map(|prev| (prev ^ hash).count_ones() >= 4).unwrap_or(true);
            if changed {
                last_hash = Some(hash);
                if let Ok(new_crop) = st.capture.store_crop_image(img, cur.phys_rect, cur.scale_factor) {
                    run_overlay_pipeline(&app_clone, &oid, new_crop, &cur.direction, None).await;
                }
            }
        }
    });
    let _ = payload;
    Ok(())
}

#[tauri::command]
pub async fn overlay_send_to_main(
    app: AppHandle,
    state: State<'_, AppState>,
    overlay_id: String,
    target_mode: Option<String>,
) -> Result<(), String> {
    let payload = state
        .overlays
        .get_payload(&overlay_id)
        .ok_or_else(|| "overlay not found".to_string())?;
    let crop = state
        .capture
        .get_crop(&payload.crop_id)
        .ok_or_else(|| "crop expired".to_string())?;
    show_main_window(&app);
    let mode = target_mode.unwrap_or_else(|| "text".to_string());
    dispatch_main_ocr(&app, crop, &mode, None, None).await;
    Ok(())
}

#[tauri::command]
pub fn overlay_close(app: AppHandle, state: State<'_, AppState>, overlay_id: String) {
    state.overlays.remove(&overlay_id);
    let label = format!("overlay-{overlay_id}");
    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.close();
    }
    hotkeys::sync_escape_shortcut(&app);
}

#[tauri::command]
pub fn unlock_all_click_through(app: AppHandle) {
    unlock_all_click_through_internal(&app);
}

#[tauri::command]
pub async fn re_ocr_crop(
    app: AppHandle,
    state: State<'_, AppState>,
    crop_id: String,
    engine: Option<String>,
    lang: Option<String>,
    mode: Option<String>,
) -> Result<(), String> {
    let crop = state
        .capture
        .get_crop(&crop_id)
        .ok_or_else(|| "当前截图已过期，请重新截图".to_string())?;
    dispatch_main_ocr(
        &app,
        crop,
        mode.as_deref().unwrap_or("text"),
        engine.as_deref(),
        lang.as_deref(),
    )
    .await;
    Ok(())
}

#[tauri::command]
pub async fn ocr_clipboard_image(app: AppHandle) -> Result<(), String> {
    let img = tokio::task::spawn_blocking(capture::read_clipboard_image)
        .await
        .map_err(|e| e.to_string())??;
    process_external_image(&app, img, "text").await
}

#[tauri::command]
pub async fn ocr_image_file(app: AppHandle, path: String) -> Result<(), String> {
    let img = tokio::task::spawn_blocking(move || {
        image::open(&path)
            .map(|d| d.to_rgba8())
            .map_err(|e| format!("打开图片失败: {e}"))
    })
    .await
    .map_err(|e| e.to_string())??;
    process_external_image(&app, img, "text").await
}

#[tauri::command]
pub async fn translate_text(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    direction: String,
    provider: Option<String>,
    history_id: Option<i64>,
) -> Result<TranslateResult, String> {
    prepare_local_models_for_pipeline(&app, false, true).await;
    let cfg = state.config.read().translate.clone();
    let res = state
        .translator
        .translate_text(&text, &direction, &cfg, provider.as_deref())
        .await?;
    if let Some(hid) = history_id {
        let _ = state.db.update_history_translation(hid, &res.text, &res.provider);
    }
    Ok(res)
}

#[tauri::command]
pub fn build_table_from_ocr(
    state: State<'_, AppState>,
    ocr_result: OcrResult,
    crop_id: Option<String>,
) -> Option<TableModel> {
    let img = crop_id.and_then(|id| state.capture.get_crop(&id));
    table::build_table(&ocr_result.lines, img.as_ref().map(|c| &*c.image))
}

#[tauri::command]
pub fn build_doc_from_ocr(
    state: State<'_, AppState>,
    ocr_result: OcrResult,
    crop_id: Option<String>,
) -> Vec<DocBlock> {
    let img = crop_id.and_then(|id| state.capture.get_crop(&id));
    layout::build_doc_blocks(&ocr_result.lines, img.as_ref().map(|c| &*c.image))
}

#[tauri::command]
pub fn write_html_clipboard(html: String) -> Result<(), String> {
    capture::write_html_clipboard(&html)
}

#[tauri::command]
pub fn save_binary_file(path: String, bytes: Vec<u8>) -> Result<(), String> {
    std::fs::write(&path, bytes).map_err(|e| format!("保存文件失败: {e}"))
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> AppConfig {
    state.config.read().clone()
}

#[tauri::command]
pub fn save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    new_config: AppConfig,
) -> Result<Vec<HotkeyConflict>, String> {
    cfg_store::save_config(&new_config)?;
    // Apply autostart preference
    if new_config.autostart {
        let _ = app.autolaunch().enable();
    } else {
        let _ = app.autolaunch().disable();
    }
    let conflicts = hotkeys::apply_hotkeys(&app, &new_config.hotkeys);
    let needs_model_restart = {
        let prev = state.config.read();
        prev.ocr.paddle_vl_enabled != new_config.ocr.paddle_vl_enabled
            || prev.ocr.paddle_vl_auto_start != new_config.ocr.paddle_vl_auto_start
            || prev.ocr.paddle_vl_url != new_config.ocr.paddle_vl_url
            || prev.ocr.paddle_vl_model_dir != new_config.ocr.paddle_vl_model_dir
            || prev.ocr.paddle_vl_python_path != new_config.ocr.paddle_vl_python_path
            || prev.translate.hy_mt2_enabled != new_config.translate.hy_mt2_enabled
            || prev.translate.hy_mt2_auto_start != new_config.translate.hy_mt2_auto_start
            || prev.translate.hy_mt2_url != new_config.translate.hy_mt2_url
            || prev.translate.hy_mt2_model_dir != new_config.translate.hy_mt2_model_dir
    };
    *state.config.write() = new_config.clone();

    if needs_model_restart {
        let mgr = state.local_models.clone();
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            let status = mgr.restart_all(&new_config).await;
            let _ = app_clone.emit("local-models:status", &status);
        });
    }
    Ok(conflicts)
}

#[tauri::command]
pub async fn get_local_models_status(
    state: State<'_, AppState>,
) -> Result<LocalModelRuntimeStatus, String> {
    let cfg = state.config.read().clone();
    Ok(state.local_models.probe_status(&cfg).await)
}

#[tauri::command]
pub async fn restart_local_models(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LocalModelRuntimeStatus, String> {
    let cfg = state.config.read().clone();
    let status = state.local_models.restart_all(&cfg).await;
    let _ = app.emit("local-models:status", &status);
    Ok(status)
}

#[tauri::command]
pub async fn sleep_local_models(app: AppHandle) -> Result<LocalModelRuntimeStatus, String> {
    let report = memory::purge_idle_background(&app, false).await;
    Ok(report.status)
}

#[tauri::command]
pub async fn purge_idle_background(app: AppHandle) -> Result<IdlePurgeReport, String> {
    Ok(memory::purge_idle_background(&app, true).await)
}

#[tauri::command]
pub async fn wake_local_models(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LocalModelRuntimeStatus, String> {
    let cfg = state.config.read().clone();
    state.local_models.wake_in_background(&app, cfg.clone());
    let status = state.local_models.probe_status(&cfg).await;
    let _ = app.emit("local-models:status", &status);
    Ok(status)
}

#[tauri::command]
pub fn hide_main_window(app: AppHandle) {
    hide_main_window_to_tray(&app);
}

#[tauri::command]
pub fn list_ocr_languages() -> Vec<OcrLangPack> {
    ocr::list_local_languages()
}

#[tauri::command]
pub fn get_provider_health(state: State<'_, AppState>) -> Vec<ProviderHealthInfo> {
    state.translator.health_snapshot()
}

#[tauri::command]
pub fn history_query(
    state: State<'_, AppState>,
    kind: Option<String>,
    search: Option<String>,
    only_favorites: Option<bool>,
    limit: Option<usize>,
) -> Result<Vec<HistoryRecord>, String> {
    state.db.query_history(
        kind.as_deref(),
        search.as_deref(),
        only_favorites.unwrap_or(false),
        limit.unwrap_or(150),
    )
}

#[tauri::command]
pub fn history_toggle_favorite(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> Result<bool, String> {
    let fav = state.db.toggle_favorite(id)?;
    let _ = app.emit("history:changed", true);
    Ok(fav)
}

#[tauri::command]
pub fn history_delete(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.db.delete_history(id)?;
    let _ = app.emit("history:changed", true);
    Ok(())
}

#[tauri::command]
pub fn history_clear(
    app: AppHandle,
    state: State<'_, AppState>,
    keep_favorites: Option<bool>,
) -> Result<(), String> {
    state.db.clear_history(keep_favorites.unwrap_or(true))?;
    let _ = app.emit("history:changed", true);
    Ok(())
}

#[tauri::command]
pub fn secrets_set(key: String, value: String) -> Result<(), String> {
    secrets::set_secret(&key, &value)
}

#[tauri::command]
pub fn secrets_list() -> Vec<String> {
    secrets::list_secret_keys()
}

#[tauri::command]
pub fn clear_translate_cache(state: State<'_, AppState>) -> Result<(), String> {
    state.translator.cache.clear()
}

#[tauri::command]
pub fn get_cache_stats(state: State<'_, AppState>) -> usize {
    state.db.cache_stats()
}

#[tauri::command]
pub async fn ocr_pasted_image_bytes(app: AppHandle, bytes: Vec<u8>) -> Result<(), String> {
    let img = tokio::task::spawn_blocking(move || {
        image::load_from_memory(&bytes)
            .map(|d| d.to_rgba8())
            .map_err(|e| format!("解析粘贴图片失败: {e}"))
    })
    .await
    .map_err(|e| e.to_string())??;
    process_external_image(&app, img, "text").await
}

#[tauri::command]
pub async fn copy_crop_to_clipboard(state: State<'_, AppState>, crop_id: String) -> Result<(), String> {
    let crop = state
        .capture
        .get_crop(&crop_id)
        .ok_or_else(|| "当前图片已不在内存缓冲中".to_string())?;
    let img = crop.image.clone();
    tokio::task::spawn_blocking(move || capture::write_clipboard_image(&img))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_hotkey_conflicts(state: State<'_, AppState>) -> Vec<HotkeyConflict> {
    state.hotkey_conflicts.read().clone()
}

#[tauri::command]
pub fn pause_hotkeys(app: AppHandle, paused: bool) {
    hotkeys::set_hotkeys_paused(&app, paused);
}

#[tauri::command]
pub fn history_get_original_image(state: State<'_, AppState>, id: i64) -> Result<String, String> {
    let png = state.db.get_original_image_bytes(id)?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    ))
}

#[tauri::command]
pub async fn copy_history_image_to_clipboard(
    state: State<'_, AppState>,
    id: i64,
) -> Result<(), String> {
    let png = state.db.get_original_image_bytes(id)?;
    tokio::task::spawn_blocking(move || {
        let img = image::load_from_memory(&png)
            .map_err(|e| format!("读取原图失败: {e}"))?
            .to_rgba8();
        capture::write_clipboard_image(&img)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn frontend_ready(window_name: String) {
    storage::log_line(&format!("frontend_ready: window={window_name}"));
}

#[tauri::command]
pub fn exit_app(app: AppHandle, state: State<'_, AppState>) {
    let cfg = state.config.read().clone();
    state.local_models.stop_all_with_sweep(&cfg);
    app.exit(0);
}
