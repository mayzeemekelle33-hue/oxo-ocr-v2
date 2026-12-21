pub mod capture;
pub mod commands;
pub mod hotkeys;
pub mod local_models;
pub mod memory;
pub mod models;
pub mod ocr;
pub mod overlay;
pub mod storage;
pub mod structure;
pub mod translate;

use capture::CaptureStore;
use local_models::LocalModelManager;
use models::AppConfig;
use overlay::OverlayManager;
use parking_lot::RwLock;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use storage::db::Database;
use tauri::http::{header::CONTENT_TYPE, Response, StatusCode};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use translate::TranslateRouter;

pub struct AppState {
    pub config: RwLock<AppConfig>,
    pub db: Arc<Database>,
    pub capture: Arc<CaptureStore>,
    pub translator: Arc<TranslateRouter>,
    pub local_models: Arc<LocalModelManager>,
    pub overlays: Arc<OverlayManager>,
    pub capture_in_flight: AtomicBool,
    pub selector_active: AtomicBool,
    pub esc_registered: AtomicBool,
    pub hotkey_conflicts: RwLock<Vec<hotkeys::HotkeyConflict>>,
}

fn is_silent_launch_args(args: &[String]) -> bool {
    args.iter()
        .any(|a| a.eq_ignore_ascii_case("--autostart") || a.eq_ignore_ascii_case("--silent"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db = Arc::new(
        Database::open_default()
            .unwrap_or_else(|_| Database::open_in_memory().expect("in-memory sqlite")),
    );
    let config = storage::config::load_config();
    let capture = Arc::new(CaptureStore::new());
    let translator = Arc::new(TranslateRouter::new(db.clone()));
    let local_models = Arc::new(LocalModelManager::new());
    let overlays = Arc::new(OverlayManager::new());

    let state = AppState {
        config: RwLock::new(config.clone()),
        db,
        capture: capture.clone(),
        translator: translator.clone(),
        local_models: local_models.clone(),
        overlays,
        capture_in_flight: AtomicBool::new(false),
        selector_active: AtomicBool::new(false),
        esc_registered: AtomicBool::new(false),
        hotkey_conflicts: RwLock::new(Vec::new()),
    };

    tauri::Builder::default()
        .manage(state)
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !is_silent_launch_args(&args) {
                commands::show_main_window(app);
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        // Zero-disk in-memory image protocol: capture://localhost/session/{id}/full & /crop/{id}
        .register_uri_scheme_protocol("capture", move |ctx, request| {
            let path = request.uri().path();
            let app_state = ctx.app_handle().state::<AppState>();

            if let Some(rest) = path.strip_prefix("/session/") {
                if let Some(id) = rest.strip_suffix("/full") {
                    if let Some(bytes) = app_state.capture.get_session_jpeg(id) {
                        return Response::builder()
                            .status(StatusCode::OK)
                            .header(CONTENT_TYPE, "image/jpeg")
                            .header("Access-Control-Allow-Origin", "*")
                            .header("Cache-Control", "no-store")
                            .body((*bytes).clone())
                            .unwrap();
                    }
                }
            } else if let Some(id) = path.strip_prefix("/crop/") {
                if let Some(bytes) = app_state.capture.get_crop_png(id) {
                    return Response::builder()
                        .status(StatusCode::OK)
                        .header(CONTENT_TYPE, "image/png")
                        .header("Access-Control-Allow-Origin", "*")
                        .header("Cache-Control", "no-store")
                        .body((*bytes).clone())
                        .unwrap();
                }
            }

            storage::log_line(&format!("capture protocol 404: {}", request.uri()));
            Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header(CONTENT_TYPE, "text/plain")
                .header("Access-Control-Allow-Origin", "*")
                .body(b"not found".to_vec())
                .unwrap()
        })
        .setup(move |app| {
            storage::log_line("app setup: begin");
            // Setup System Tray
            setup_tray(app)?;

            // Register global hotkeys
            let cfg_snap = app.state::<AppState>().config.read().clone();
            let conflicts = hotkeys::apply_hotkeys(app.handle(), &cfg_snap.hotkeys);
            storage::log_line(&format!("hotkeys registered, conflicts={}", conflicts.len()));

            // Ensure existing autostart registry entry carries `--autostart`, and only show main window if NOT booted via autostart
            if cfg_snap.autostart {
                let _ = app.autolaunch().enable();
            }
            let args: Vec<String> = std::env::args().collect();
            if is_silent_launch_args(&args) {
                storage::log_line("app setup: silent autostart (minimized to tray)");
            } else {
                commands::show_main_window(app.handle());
            }

            // Background startup warm-up of reachable providers & local GPU models (non-blocking)
            let tr = app.state::<AppState>().translator.clone();
            tauri::async_runtime::spawn(async move {
                tr.prewarm().await;
                storage::log_line("translate prewarm complete");
            });

            let lm = app.state::<AppState>().local_models.clone();
            let app_handle_lm = app.handle().clone();
            let cfg_for_lm = cfg_snap.clone();
            tauri::async_runtime::spawn(async move {
                if cfg_for_lm.local_ai_lazy_start {
                    let swept = lm.sleep_all_and_sweep(&cfg_for_lm).await;
                    if !swept.is_empty() {
                        storage::log_line(&format!("startup orphan sweep cleaned pids={swept:?}"));
                    }
                    let status = lm.probe_status(&cfg_for_lm).await;
                    let _ = app_handle_lm.emit("local-models:status", &status);
                } else {
                    lm.ensure_started(&cfg_for_lm).await;
                    for _ in 0..90 {
                        let latest_cfg = app_handle_lm.state::<AppState>().config.read().clone();
                        let status = lm.probe_status(&latest_cfg).await;
                        let _ = app_handle_lm.emit("local-models:status", &status);
                        let ocr_pending = status.ocr.enabled && status.ocr.state == "starting";
                        let tr_pending =
                            status.translate.enabled && status.translate.state == "starting";
                        if !ocr_pending && !tr_pending {
                            break;
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    }
                }
            });

            // Trim initial host working set once windows settle
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                memory::trim_process_working_set();
            });

            // Periodic idle watchdog: unloads GPU models (including orphan listeners) & trims buffers after configured idle minutes
            let lm_watch = app.state::<AppState>().local_models.clone();
            let app_watch = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut interval = tokio::time::interval(std::time::Duration::from_secs(15));
                interval.tick().await;
                loop {
                    interval.tick().await;
                    let Some(st) = app_watch.try_state::<AppState>() else {
                        break;
                    };
                    if st.selector_active.load(std::sync::atomic::Ordering::Relaxed)
                        || st.overlays.has_watching()
                    {
                        continue;
                    }
                    let cfg_now = st.config.read().clone();
                    if lm_watch.sleep_if_idle(&cfg_now).await.is_some() {
                        let status = lm_watch.probe_status(&cfg_now).await;
                        let _ = app_watch.emit("local-models:status", &status);
                        memory::trim_idle_memory(&app_watch, 0);
                    }
                }
            });

            // Hide main window to tray & trim memory instead of quitting on close
            if let Some(main_win) = app.get_webview_window("main") {
                let app_close = app.handle().clone();
                main_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        commands::hide_main_window_to_tray(&app_close);
                    }
                });
            }

            storage::log_line("app setup: ok");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::start_capture_session,
            commands::switch_capture_monitor,
            commands::get_active_capture_session,
            commands::confirm_selection,
            commands::cancel_selection,
            commands::get_overlay_payload,
            commands::overlay_retranslate,
            commands::overlay_set_click_through,
            commands::overlay_set_pinned,
            commands::overlay_toggle_watch,
            commands::overlay_send_to_main,
            commands::overlay_close,
            commands::unlock_all_click_through,
            commands::re_ocr_crop,
            commands::ocr_clipboard_image,
            commands::ocr_pasted_image_bytes,
            commands::ocr_image_file,
            commands::copy_crop_to_clipboard,
            commands::translate_text,
            commands::build_table_from_ocr,
            commands::build_doc_from_ocr,
            commands::write_html_clipboard,
            commands::save_binary_file,
            commands::get_config,
            commands::save_config,
            commands::get_hotkey_conflicts,
            commands::pause_hotkeys,
            commands::list_ocr_languages,
            commands::get_provider_health,
            commands::get_local_models_status,
            commands::restart_local_models,
            commands::sleep_local_models,
            commands::purge_idle_background,
            commands::wake_local_models,
            commands::hide_main_window,
            commands::history_query,
            commands::history_toggle_favorite,
            commands::history_get_original_image,
            commands::copy_history_image_to_clipboard,
            commands::history_delete,
            commands::history_clear,
            commands::secrets_set,
            commands::secrets_list,
            commands::clear_translate_cache,
            commands::get_cache_stats,
            commands::frontend_ready,
            commands::exit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building OXO OCR v2")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let st = app_handle.state::<AppState>();
                let cfg = st.config.read().clone();
                st.local_models.stop_all_with_sweep(&cfg);
            }
        });
}

fn setup_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let i_inplace = MenuItem::with_id(app, "tray_inplace", "选区原地翻译 (Alt+Q)", true, None::<&str>)?;
    let i_capture = MenuItem::with_id(app, "tray_capture", "截图识译 (Alt+O)", true, None::<&str>)?;
    let i_table = MenuItem::with_id(app, "tray_table", "截图表格 (Alt+B)", true, None::<&str>)?;
    let i_clip = MenuItem::with_id(app, "tray_clip", "翻译剪贴板 (Alt+T)", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let i_unlock = MenuItem::with_id(app, "tray_unlock", "解除所有鼠标穿透 (Alt+Shift+P)", true, None::<&str>)?;
    let i_purge = MenuItem::with_id(app, "tray_purge", "出清闲置后台 (释放内存/显存)", true, None::<&str>)?;
    let i_show = MenuItem::with_id(app, "tray_show", "打开主窗口 (Alt+X)", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let i_quit = MenuItem::with_id(app, "tray_quit", "退出 OXO OCR", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &i_inplace, &i_capture, &i_table, &i_clip, &sep1, &i_unlock, &i_purge, &i_show,
            &sep2, &i_quit,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("OXO OCR v2 · Alt+Q 选区原地翻译 · Alt+O 截图识译")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let h = app.clone();
            match event.id.as_ref() {
                "tray_inplace" => {
                    tauri::async_runtime::spawn(async move {
                        let _ = commands::trigger_capture_internal(&h, "in_place").await;
                    });
                }
                "tray_capture" => {
                    tauri::async_runtime::spawn(async move {
                        let _ = commands::trigger_capture_internal(&h, "default").await;
                    });
                }
                "tray_table" => {
                    tauri::async_runtime::spawn(async move {
                        let _ = commands::trigger_capture_internal(&h, "table").await;
                    });
                }
                "tray_clip" => {
                    tauri::async_runtime::spawn(async move {
                        commands::trigger_clipboard_translate(&h).await;
                    });
                }
                "tray_unlock" => commands::unlock_all_click_through_internal(&h),
                "tray_purge" => {
                    tauri::async_runtime::spawn(async move {
                        let report = memory::purge_idle_background(&h, true).await;
                        let _ = h.emit(
                            "app:toast",
                            format!(
                                "已出清 {} 个后台进程、{} 个闲置浮窗（宿主内存 {} MB）",
                                report.killed_pids.len(),
                                report.closed_overlays,
                                report.host_working_set_mb
                            ),
                        );
                    });
                }
                "tray_show" => commands::show_main_window(&h),
                "tray_quit" => {
                    let st = h.state::<AppState>();
                    let cfg = st.config.read().clone();
                    st.local_models.stop_all_with_sweep(&cfg);
                    h.exit(0);
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let h = tray.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = commands::trigger_capture_internal(&h, "in_place").await;
                });
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;

    // Notify main window tray is ready
    let _ = app.emit("app:tray-ready", true);
    Ok(())
}
