//! Windows idle RAM, GPU orphan cleanup, and working-set purge utilities.

use crate::models::IdlePurgeReport;
use crate::AppState;
use tauri::{AppHandle, Emitter, Manager, PhysicalSize, WebviewWindow};

#[cfg(windows)]
pub fn trim_process_working_set() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
pub fn trim_process_working_set() {}

#[cfg(windows)]
pub fn host_working_set_mb() -> f64 {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;

    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, cb) };
    if ok.is_ok() {
        (counters.WorkingSetSize as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0
    } else {
        0.0
    }
}

#[cfg(not(windows))]
pub fn host_working_set_mb() -> f64 {
    0.0
}

/// Hide selector and shrink its backing surface to a compact 320x180 size so
/// ultrawide monitor textures are freed without triggering WebView2 1x1 or suspend hazards.
pub fn hide_selector_and_release(win: &WebviewWindow, emit_closed: bool) {
    if emit_closed {
        let _ = win.emit("selector:closed", true);
    }
    let _ = win.hide();
    let _ = win.set_size(PhysicalSize::new(320u32, 180u32));
}

/// Shrink in-memory capture framebuffers, SQLite page cache, L1 LRU, and OS working set.
pub fn trim_idle_memory(app: &AppHandle, keep_latest_crops: usize) -> (usize, usize) {
    let mut cleared_crops = 0usize;
    let mut pruned_temp_files = 0usize;
    if let Some(state) = app.try_state::<AppState>() {
        let pinned = state.overlays.pinned_crop_ids();
        cleared_crops = state.capture.trim_idle_preserving(&pinned, keep_latest_crops);
        state.translator.cache.trim_l1(64);
        pruned_temp_files = state.db.shrink_memory();
    }
    trim_process_working_set();
    (cleared_crops, pruned_temp_files)
}

/// Unified idle background purge orchestrator:
/// 1. Terminates managed local AI Job Objects AND sweeps verified OXO orphan port listeners
/// 2. Optionally closes unpinned / non-watching idle overlay boxes
/// 3. Releases full-screen capture buffers & unreferenced crops, empties L1 LRU cache
/// 4. Truncates SQLite WAL & deletes unreferenced orphan PNGs
/// 5. Emits frontend cache cleanup event & trims OS working set
pub async fn purge_idle_background(
    app: &AppHandle,
    close_unpinned_overlays: bool,
) -> IdlePurgeReport {
    let state = app.state::<AppState>();
    let cfg = state.config.read().clone();

    let killed_pids = state.local_models.sleep_all_and_sweep(&cfg).await;
    let closed_overlays = if close_unpinned_overlays {
        state.overlays.close_idle_unpinned(app)
    } else {
        0
    };

    let pinned_ids = state.overlays.pinned_crop_ids();
    let keep_crops = if close_unpinned_overlays { 0 } else { 1 };
    let cleared_crops = state.capture.trim_idle_preserving(&pinned_ids, keep_crops);
    state.translator.cache.trim_l1(0);
    let pruned_temp_files = state.db.shrink_memory();

    let _ = app.emit("app:idle-purged", true);
    trim_process_working_set();

    let status = state.local_models.probe_status(&cfg).await;
    let _ = app.emit("local-models:status", &status);

    let host_ws = host_working_set_mb();
    crate::storage::log_line(&format!(
        "idle background purge: killed_pids={:?}, closed_overlays={}, cleared_crops={}, pruned_temp_files={}, host_ws_mb={:.1}",
        killed_pids, closed_overlays, cleared_crops, pruned_temp_files, host_ws
    ));

    IdlePurgeReport {
        killed_pids,
        closed_overlays,
        cleared_crops,
        pruned_temp_files,
        host_working_set_mb: host_ws,
        status,
    }
}
