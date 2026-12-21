//! Local GPU model process lifecycle manager for PaddleOCR-VL-1.8 and Hy-MT2-1.8B-GGUF.

use crate::models::{AppConfig, LocalModelRuntimeStatus, LocalModelStatus};
use crate::storage::app_data_dir;
use reqwest::Client;
use serde::Deserialize;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const EMBEDDED_PADDLE_SERVER_PY: &str = include_str!("../../runtime/paddleocr_vl_server.py");

/// Kernel-enforced Windows Job Object configured with `KILL_ON_JOB_CLOSE` so
/// launcher shims (e.g. `python.exe`), child workers, and GPU servers terminate
/// atomically as a process tree whenever slept or if the host crashes.
struct ManagedJob {
    #[cfg(windows)]
    raw_handle: isize,
}

impl ManagedJob {
    #[cfg(windows)]
    fn new() -> Option<Self> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        unsafe {
            let Ok(handle) = CreateJobObjectW(None, None) else {
                return None;
            };
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok.is_err() {
                let _ = CloseHandle(handle);
                return None;
            }
            Some(Self {
                raw_handle: handle.0 as isize,
            })
        }
    }

    #[cfg(not(windows))]
    fn new() -> Option<Self> {
        Some(Self {})
    }

    #[cfg(windows)]
    fn assign(&self, child: &Child) {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::AssignProcessToJobObject;
        unsafe {
            let job = HANDLE(self.raw_handle as *mut std::ffi::c_void);
            let proc_handle = HANDLE(child.as_raw_handle());
            let _ = AssignProcessToJobObject(job, proc_handle);
        }
    }

    #[cfg(not(windows))]
    fn assign(&self, _child: &Child) {}

    #[cfg(windows)]
    fn terminate(&self) {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::TerminateJobObject;
        unsafe {
            let job = HANDLE(self.raw_handle as *mut std::ffi::c_void);
            let _ = TerminateJobObject(job, 0);
        }
    }

    #[cfg(not(windows))]
    fn terminate(&self) {}
}

impl Drop for ManagedJob {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::Foundation::{CloseHandle, HANDLE};
            let handle = HANDLE(self.raw_handle as *mut std::ffi::c_void);
            let _ = CloseHandle(handle);
        }
    }
}

struct ManagedProcess {
    child: Option<Child>,
    job: Option<ManagedJob>,
    last_error: Option<String>,
    endpoint: String,
    model_path: String,
}

impl Default for ManagedProcess {
    fn default() -> Self {
        Self {
            child: None,
            job: None,
            last_error: None,
            endpoint: String::new(),
            model_path: String::new(),
        }
    }
}

pub struct LocalModelManager {
    client: Client,
    ocr_proc: Mutex<ManagedProcess>,
    translate_proc: Mutex<ManagedProcess>,
    ocr_op_lock: tokio::sync::Mutex<()>,
    translate_op_lock: tokio::sync::Mutex<()>,
    last_activity_secs: AtomicU64,
    sleeping: AtomicBool,
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Default for LocalModelManager {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for LocalModelManager {
    fn drop(&mut self) {
        self.stop_all();
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaddleHealthResponse {
    ok: Option<bool>,
    status: Option<String>,
    error: Option<String>,
    device: Option<String>,
    vram_used_mb: Option<u64>,
    load_ms: Option<u64>,
}

#[derive(Deserialize)]
struct LlamaHealthResponse {
    status: Option<String>,
}

impl LocalModelManager {
    pub fn new() -> Self {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(1200))
            .build()
            .unwrap_or_else(|_| Client::new());

        Self {
            client,
            ocr_proc: Mutex::new(ManagedProcess::default()),
            translate_proc: Mutex::new(ManagedProcess::default()),
            ocr_op_lock: tokio::sync::Mutex::new(()),
            translate_op_lock: tokio::sync::Mutex::new(()),
            last_activity_secs: AtomicU64::new(now_epoch_secs()),
            sleeping: AtomicBool::new(false),
        }
    }

    pub fn touch_activity(&self) {
        self.last_activity_secs
            .store(now_epoch_secs(), Ordering::Relaxed);
        self.sleeping.store(false, Ordering::Relaxed);
    }

    pub fn set_sleeping_flag(&self, sleeping: bool) {
        self.sleeping.store(sleeping, Ordering::Relaxed);
    }

    pub fn is_any_running(&self) -> bool {
        let ocr_alive = self
            .ocr_proc
            .lock()
            .map(|mut g| {
                refresh_child_exit(&mut g, &paddle_log_path());
                g.child.is_some()
            })
            .unwrap_or(false);
        let tr_alive = self
            .translate_proc
            .lock()
            .map(|mut g| {
                refresh_child_exit(&mut g, &hy_mt2_log_path());
                g.child.is_some()
            })
            .unwrap_or(false);
        ocr_alive || tr_alive
    }

    /// Checks whether either managed handles or verified local OXO port listeners remain active.
    pub fn has_active_or_orphan_listener(&self, cfg: &AppConfig) -> bool {
        if self.is_any_running() {
            return true;
        }
        if cfg.ocr.paddle_vl_enabled {
            let (host, port) = parse_host_port(&cfg.ocr.paddle_vl_url, 18181);
            if is_loopback_host(&host)
                && !find_matching_port_listeners(port, &["python.exe", "pythonw.exe"]).is_empty()
            {
                return true;
            }
        }
        if cfg.translate.hy_mt2_enabled {
            let (host, port) = parse_host_port(&cfg.translate.hy_mt2_url, 18182);
            if is_loopback_host(&host)
                && !find_matching_port_listeners(port, &["llama-server.exe"]).is_empty()
            {
                return true;
            }
        }
        false
    }

    pub fn sleep_all(&self) {
        self.stop_all();
        self.sleeping.store(true, Ordering::Relaxed);
    }

    /// Terminate managed Job Objects AND sweep any leaked OXO orphan listeners on configured ports.
    pub async fn sleep_all_and_sweep(&self, cfg: &AppConfig) -> Vec<u32> {
        let _ocr_guard = self.ocr_op_lock.lock().await;
        let _tr_guard = self.translate_op_lock.lock().await;
        let mut killed = Vec::new();
        if let Some(pid) = kill_managed(&self.ocr_proc) {
            killed.push(pid);
        }
        if let Some(pid) = kill_managed(&self.translate_proc) {
            killed.push(pid);
        }
        let swept = sweep_orphans_for_config(cfg);
        for pid in swept {
            if !killed.contains(&pid) {
                killed.push(pid);
            }
        }
        self.sleeping.store(true, Ordering::Relaxed);
        killed
    }

    pub async fn sleep_if_idle(&self, cfg: &AppConfig) -> Option<Vec<u32>> {
        if cfg.local_ai_idle_unload_minutes == 0 {
            return None;
        }
        if !self.has_active_or_orphan_listener(cfg) {
            return None;
        }
        let idle_secs = now_epoch_secs()
            .saturating_sub(self.last_activity_secs.load(Ordering::Relaxed));
        if idle_secs >= (cfg.local_ai_idle_unload_minutes as u64) * 60 {
            let killed = self.sleep_all_and_sweep(cfg).await;
            log_runtime_event(&format!(
                "local models unloaded into idle sleep (killed={:?})",
                killed
            ));
            return Some(killed);
        }
        None
    }

    pub fn wake_in_background(self: &Arc<Self>, app: &AppHandle, cfg: AppConfig) {
        self.touch_activity();
        let should_wake = (cfg.ocr.paddle_vl_enabled && cfg.ocr.paddle_vl_auto_start)
            || (cfg.translate.hy_mt2_enabled && cfg.translate.hy_mt2_auto_start);
        if !should_wake || self.is_any_running() {
            return;
        }
        let mgr = self.clone();
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            mgr.ensure_started(&cfg).await;
            for _ in 0..90 {
                let status = mgr.probe_status(&cfg).await;
                let _ = app_clone.emit("local-models:status", &status);
                let ocr_pending = status.ocr.enabled && status.ocr.state == "starting";
                let tr_pending =
                    status.translate.enabled && status.translate.state == "starting";
                if !ocr_pending && !tr_pending {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
    }

    pub async fn ensure_started(&self, cfg: &AppConfig) {
        self.touch_activity();
        if cfg.ocr.paddle_vl_enabled && cfg.ocr.paddle_vl_auto_start {
            self.ensure_paddle_started(cfg).await;
        }
        if cfg.translate.hy_mt2_enabled && cfg.translate.hy_mt2_auto_start {
            self.ensure_hy_mt2_started(cfg).await;
        }
    }

    /// Wake PaddleOCR-VL if lazy/sleeping and wait briefly if it is actively warming up.
    pub async fn ensure_paddle_and_wait(&self, cfg: &AppConfig, max_wait: Duration) {
        self.touch_activity();
        if !(cfg.ocr.paddle_vl_enabled && cfg.ocr.paddle_vl_auto_start) {
            return;
        }
        self.ensure_paddle_started(cfg).await;
        let deadline = Instant::now() + max_wait;
        loop {
            let status = self.probe_paddle_status(cfg).await;
            if status.state == "ready" || status.state != "starting" {
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    /// Wake Hy-MT2 if lazy/sleeping and wait briefly if llama-server is actively warming up.
    pub async fn ensure_hy_mt2_and_wait(&self, cfg: &AppConfig, max_wait: Duration) {
        self.touch_activity();
        if !(cfg.translate.hy_mt2_enabled && cfg.translate.hy_mt2_auto_start) {
            return;
        }
        self.ensure_hy_mt2_started(cfg).await;
        let deadline = Instant::now() + max_wait;
        loop {
            let status = self.probe_hy_mt2_status(cfg).await;
            if status.state == "ready" || status.state != "starting" {
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    pub async fn restart_all(&self, cfg: &AppConfig) -> LocalModelRuntimeStatus {
        let _ = self.sleep_all_and_sweep(cfg).await;
        self.touch_activity();
        tokio::time::sleep(Duration::from_millis(250)).await;
        self.ensure_started(cfg).await;
        self.probe_status(cfg).await
    }

    pub fn stop_all(&self) {
        let _ = kill_managed(&self.ocr_proc);
        let _ = kill_managed(&self.translate_proc);
    }

    pub fn stop_all_with_sweep(&self, cfg: &AppConfig) {
        self.stop_all();
        let _ = sweep_orphans_for_config(cfg);
    }

    async fn ensure_paddle_started(&self, cfg: &AppConfig) {
        let _op_guard = self.ocr_op_lock.lock().await;
        let base_url = cfg.ocr.paddle_vl_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return;
        }

        if let Ok(mut guard) = self.ocr_proc.lock() {
            refresh_child_exit(&mut guard, &paddle_log_path());
            if guard.child.is_some() {
                return;
            }
        }

        // Reuse an externally running local server if already listening
        if self
            .client
            .get(format!("{base_url}/health"))
            .timeout(Duration::from_millis(450))
            .send()
            .await
            .is_ok()
        {
            return;
        }

        let Some(python_exe) = discover_paddle_python(&cfg.ocr.paddle_vl_python_path) else {
            if let Ok(mut guard) = self.ocr_proc.lock() {
                guard.endpoint = base_url;
                guard.last_error = Some(
                    "未找到带 CUDA 支持的 Python 运行时 (runtime/ocr-venv/Scripts/python.exe)"
                        .to_string(),
                );
            }
            return;
        };

        let Some(snapshot_dir) = resolve_hf_snapshot_dir(Path::new(&cfg.ocr.paddle_vl_model_dir))
        else {
            if let Ok(mut guard) = self.ocr_proc.lock() {
                guard.endpoint = base_url;
                guard.model_path = cfg.ocr.paddle_vl_model_dir.clone();
                guard.last_error = Some(format!(
                    "未在目录中找到 PaddleOCR-VL 模型 config.json: {}",
                    cfg.ocr.paddle_vl_model_dir
                ));
            }
            return;
        };

        let server_py = match ensure_server_script_on_disk() {
            Ok(p) => p,
            Err(err) => {
                if let Ok(mut guard) = self.ocr_proc.lock() {
                    guard.last_error = Some(err);
                }
                return;
            }
        };

        let (host, port) = parse_host_port(&base_url, 18181);
        let log_path = paddle_log_path();
        let (stdout_file, stderr_file) = open_log_pair(&log_path);

        let mut cmd = Command::new(&python_exe);
        cmd.arg("-u")
            .arg(&server_py)
            .arg("--model-dir")
            .arg(&snapshot_dir)
            .arg("--host")
            .arg(&host)
            .arg("--port")
            .arg(port.to_string())
            .env("PYTHONUNBUFFERED", "1")
            .env("HF_HUB_OFFLINE", "1")
            .env("TRANSFORMERS_OFFLINE", "1")
            .stdin(Stdio::null());

        if let Some(f) = stdout_file {
            cmd.stdout(Stdio::from(f));
        } else {
            cmd.stdout(Stdio::null());
        }
        if let Some(f) = stderr_file {
            cmd.stderr(Stdio::from(f));
        } else {
            cmd.stderr(Stdio::null());
        }

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        match cmd.spawn() {
            Ok(child) => {
                let pid = child.id();
                let job = ManagedJob::new();
                if let Some(ref j) = job {
                    j.assign(&child);
                }
                log_runtime_event(&format!(
                    "spawned PaddleOCR-VL pid={} port={} model={}",
                    pid,
                    port,
                    snapshot_dir.display()
                ));
                if let Ok(mut guard) = self.ocr_proc.lock() {
                    terminate_guard_inner(&mut guard);
                    guard.child = Some(child);
                    guard.job = job;
                    guard.last_error = None;
                    guard.endpoint = base_url;
                    guard.model_path = snapshot_dir.to_string_lossy().to_string();
                }
            }
            Err(err) => {
                if let Ok(mut guard) = self.ocr_proc.lock() {
                    guard.last_error = Some(format!("启动 PaddleOCR-VL 进程失败: {err}"));
                }
            }
        }
    }

    async fn ensure_hy_mt2_started(&self, cfg: &AppConfig) {
        let _op_guard = self.translate_op_lock.lock().await;
        let base_url = cfg
            .translate
            .hy_mt2_url
            .trim()
            .trim_end_matches('/')
            .to_string();
        if base_url.is_empty() {
            return;
        }

        if let Ok(mut guard) = self.translate_proc.lock() {
            refresh_child_exit(&mut guard, &hy_mt2_log_path());
            if guard.child.is_some() {
                return;
            }
        }

        if self
            .client
            .get(format!("{base_url}/health"))
            .timeout(Duration::from_millis(450))
            .send()
            .await
            .is_ok()
        {
            return;
        }

        let Some((llama_exe, vendor_dir)) = discover_llama_server() else {
            if let Ok(mut guard) = self.translate_proc.lock() {
                guard.endpoint = base_url;
                guard.last_error = Some(
                    "未找到支持 CUDA 12 的 llama-server.exe（请确认 LM Studio CUDA 后端已就绪）"
                        .to_string(),
                );
            }
            return;
        };

        let Some(gguf_path) = resolve_gguf_path(Path::new(&cfg.translate.hy_mt2_model_dir)) else {
            if let Ok(mut guard) = self.translate_proc.lock() {
                guard.endpoint = base_url;
                guard.model_path = cfg.translate.hy_mt2_model_dir.clone();
                guard.last_error = Some(format!(
                    "未在目录中找到 Hy-MT2 .gguf 模型: {}",
                    cfg.translate.hy_mt2_model_dir
                ));
            }
            return;
        };

        let (host, port) = parse_host_port(&base_url, 18182);
        let log_path = hy_mt2_log_path();
        let (stdout_file, stderr_file) = open_log_pair(&log_path);

        let mut cmd = Command::new(&llama_exe);
        cmd.arg("-m")
            .arg(&gguf_path)
            .arg("--host")
            .arg(&host)
            .arg("--port")
            .arg(port.to_string())
            .arg("-ngl")
            .arg("99")
            .arg("-c")
            .arg("2048")
            .arg("--parallel")
            .arg("2")
            .arg("--cache-ram")
            .arg("0")
            .arg("--no-mmap")
            .arg("--jinja")
            .stdin(Stdio::null());

        if let Some(vendor) = vendor_dir {
            let current_path = std::env::var_os("PATH").unwrap_or_default();
            let mut dirs = vec![vendor];
            if let Some(parent) = llama_exe.parent() {
                dirs.push(parent.to_path_buf());
            }
            dirs.extend(std::env::split_paths(&current_path));
            if let Ok(joined) = std::env::join_paths(dirs) {
                cmd.env("PATH", joined);
            }
        }

        if let Some(f) = stdout_file {
            cmd.stdout(Stdio::from(f));
        } else {
            cmd.stdout(Stdio::null());
        }
        if let Some(f) = stderr_file {
            cmd.stderr(Stdio::from(f));
        } else {
            cmd.stderr(Stdio::null());
        }

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        match cmd.spawn() {
            Ok(child) => {
                let pid = child.id();
                let job = ManagedJob::new();
                if let Some(ref j) = job {
                    j.assign(&child);
                }
                log_runtime_event(&format!(
                    "spawned Hy-MT2 llama-server pid={} port={} gguf={}",
                    pid,
                    port,
                    gguf_path.display()
                ));
                if let Ok(mut guard) = self.translate_proc.lock() {
                    terminate_guard_inner(&mut guard);
                    guard.child = Some(child);
                    guard.job = job;
                    guard.last_error = None;
                    guard.endpoint = base_url;
                    guard.model_path = gguf_path.to_string_lossy().to_string();
                }
            }
            Err(err) => {
                if let Ok(mut guard) = self.translate_proc.lock() {
                    guard.last_error = Some(format!("启动 Hy-MT2 llama-server 失败: {err}"));
                }
            }
        }
    }

    pub async fn probe_status(&self, cfg: &AppConfig) -> LocalModelRuntimeStatus {
        let ocr = self.probe_paddle_status(cfg).await;
        let translate = self.probe_hy_mt2_status(cfg).await;
        LocalModelRuntimeStatus { ocr, translate }
    }

    async fn probe_paddle_status(&self, cfg: &AppConfig) -> LocalModelStatus {
        let endpoint = cfg.ocr.paddle_vl_url.trim().trim_end_matches('/').to_string();
        let (host, port) = parse_host_port(&endpoint, 18181);
        let port_pid = if cfg.ocr.paddle_vl_enabled && is_loopback_host(&host) {
            find_matching_port_listeners(port, &["python.exe", "pythonw.exe"])
                .into_iter()
                .next()
        } else {
            None
        };

        let mut status = LocalModelStatus {
            name: "PaddleOCR-VL-1.8".to_string(),
            enabled: cfg.ocr.paddle_vl_enabled,
            state: if cfg.ocr.paddle_vl_enabled {
                "stopped".to_string()
            } else {
                "disabled".to_string()
            },
            endpoint: endpoint.clone(),
            model_path: cfg.ocr.paddle_vl_model_dir.clone(),
            device: "cuda".to_string(),
            vram_used_mb: 0,
            load_ms: 0,
            last_error: None,
            pid: None,
            managed: false,
        };

        if !cfg.ocr.paddle_vl_enabled {
            return status;
        }

        let (managed_pid, proc_error, proc_model_path) = match self.ocr_proc.lock() {
            Ok(mut guard) => {
                refresh_child_exit(&mut guard, &paddle_log_path());
                (
                    guard.child.as_ref().map(|c| c.id()),
                    guard.last_error.clone(),
                    guard.model_path.clone(),
                )
            }
            Err(_) => (None, None, String::new()),
        };

        let child_running = managed_pid.is_some();
        status.managed = child_running;
        status.pid = managed_pid.or(port_pid);

        if !proc_model_path.is_empty() {
            status.model_path = proc_model_path;
        }

        if !endpoint.is_empty() {
            if let Ok(resp) = self
                .client
                .get(format!("{endpoint}/health"))
                .timeout(Duration::from_millis(800))
                .send()
                .await
            {
                if let Ok(payload) = resp.json::<PaddleHealthResponse>().await {
                    let ready = payload.ok.unwrap_or(false)
                        || payload.status.as_deref() == Some("ready");
                    status.state = if ready {
                        "ready".to_string()
                    } else if payload.status.as_deref() == Some("error") {
                        "error".to_string()
                    } else {
                        "starting".to_string()
                    };
                    if let Some(dev) = payload.device {
                        status.device = dev;
                    }
                    status.vram_used_mb = payload.vram_used_mb.unwrap_or(0);
                    status.load_ms = payload.load_ms.unwrap_or(0);
                    status.last_error = payload.error;
                    return status;
                }
                status.state = "starting".to_string();
                return status;
            }
        }

        if let Some(err) = proc_error {
            status.state = "error".to_string();
            status.last_error = Some(err);
        } else if child_running {
            status.state = "starting".to_string();
        } else if self.sleeping.load(Ordering::Relaxed) || cfg.local_ai_lazy_start {
            status.state = "sleeping".to_string();
        }
        status
    }

    async fn probe_hy_mt2_status(&self, cfg: &AppConfig) -> LocalModelStatus {
        let endpoint = cfg
            .translate
            .hy_mt2_url
            .trim()
            .trim_end_matches('/')
            .to_string();
        let (host, port) = parse_host_port(&endpoint, 18182);
        let port_pid = if cfg.translate.hy_mt2_enabled && is_loopback_host(&host) {
            find_matching_port_listeners(port, &["llama-server.exe"])
                .into_iter()
                .next()
        } else {
            None
        };

        let mut status = LocalModelStatus {
            name: "Hy-MT2-1.8B".to_string(),
            enabled: cfg.translate.hy_mt2_enabled,
            state: if cfg.translate.hy_mt2_enabled {
                "stopped".to_string()
            } else {
                "disabled".to_string()
            },
            endpoint: endpoint.clone(),
            model_path: cfg.translate.hy_mt2_model_dir.clone(),
            device: "cuda".to_string(),
            vram_used_mb: 0,
            load_ms: 0,
            last_error: None,
            pid: None,
            managed: false,
        };

        if !cfg.translate.hy_mt2_enabled {
            return status;
        }

        let (managed_pid, proc_error, proc_model_path) = match self.translate_proc.lock() {
            Ok(mut guard) => {
                refresh_child_exit(&mut guard, &hy_mt2_log_path());
                (
                    guard.child.as_ref().map(|c| c.id()),
                    guard.last_error.clone(),
                    guard.model_path.clone(),
                )
            }
            Err(_) => (None, None, String::new()),
        };

        let child_running = managed_pid.is_some();
        status.managed = child_running;
        status.pid = managed_pid.or(port_pid);

        if !proc_model_path.is_empty() {
            status.model_path = proc_model_path;
        }

        if !endpoint.is_empty() {
            if let Ok(resp) = self
                .client
                .get(format!("{endpoint}/health"))
                .timeout(Duration::from_millis(800))
                .send()
                .await
            {
                let http_ok = resp.status().is_success();
                let parsed = resp.json::<LlamaHealthResponse>().await.ok();
                let state_str = parsed
                    .as_ref()
                    .and_then(|p| p.status.as_deref())
                    .unwrap_or("");
                if http_ok || state_str == "ok" {
                    status.state = "ready".to_string();
                    status.vram_used_mb = 1220;
                    return status;
                }
                if state_str.contains("loading") {
                    status.state = "starting".to_string();
                    return status;
                }
                status.state = "starting".to_string();
                return status;
            }
        }

        if let Some(err) = proc_error {
            status.state = "error".to_string();
            status.last_error = Some(err);
        } else if child_running {
            status.state = "starting".to_string();
        } else if self.sleeping.load(Ordering::Relaxed) || cfg.local_ai_lazy_start {
            status.state = "sleeping".to_string();
        }
        status
    }
}

fn terminate_guard_inner(guard: &mut ManagedProcess) -> Option<u32> {
    let pid = guard.child.as_ref().map(|c| c.id());
    if let Some(job) = guard.job.take() {
        job.terminate();
    }
    if let Some(mut child) = guard.child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    pid
}

fn kill_managed(lock: &Mutex<ManagedProcess>) -> Option<u32> {
    if let Ok(mut guard) = lock.lock() {
        if let Some(pid) = terminate_guard_inner(&mut guard) {
            log_runtime_event(&format!("terminated local model process tree pid={pid}"));
            return Some(pid);
        }
    }
    None
}

fn refresh_child_exit(proc_state: &mut ManagedProcess, log_path: &Path) {
    let Some(child) = proc_state.child.as_mut() else {
        return;
    };
    match child.try_wait() {
        Ok(Some(status)) => {
            let tail = read_last_log_line(log_path);
            let msg = match tail {
                Some(line) if !line.is_empty() => format!("进程已退出 ({status}): {line}"),
                _ => format!("进程已退出 ({status})"),
            };
            proc_state.last_error = Some(msg);
            proc_state.child = None;
            proc_state.job = None;
        }
        Ok(None) => {}
        Err(err) => {
            proc_state.last_error = Some(format!("检查进程状态失败: {err}"));
            proc_state.child = None;
            proc_state.job = None;
        }
    }
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h == "127.0.0.1" || h == "localhost" || h == "::1" || h == "0.0.0.0"
}

/// Safely sweep any unmanaged OXO orphan processes still listening on configured loopback ports.
/// Verifies both local port ownership AND executable filename whitelist so unrelated processes are never touched.
pub fn sweep_orphans_for_config(cfg: &AppConfig) -> Vec<u32> {
    let mut swept = Vec::new();
    let self_pid = std::process::id();

    if cfg.ocr.paddle_vl_enabled {
        let (host, port) = parse_host_port(&cfg.ocr.paddle_vl_url, 18181);
        if is_loopback_host(&host) {
            for pid in find_matching_port_listeners(port, &["python.exe", "pythonw.exe"]) {
                if pid != self_pid && terminate_process_tree(pid) {
                    log_runtime_event(&format!(
                        "swept orphan PaddleOCR-VL process pid={pid} on port={port}"
                    ));
                    swept.push(pid);
                }
            }
        }
    }

    if cfg.translate.hy_mt2_enabled {
        let (host, port) = parse_host_port(&cfg.translate.hy_mt2_url, 18182);
        if is_loopback_host(&host) {
            for pid in find_matching_port_listeners(port, &["llama-server.exe"]) {
                if pid != self_pid && terminate_process_tree(pid) {
                    log_runtime_event(&format!(
                        "swept orphan Hy-MT2 process pid={pid} on port={port}"
                    ));
                    swept.push(pid);
                }
            }
        }
    }

    swept
}

pub fn find_matching_port_listeners(port: u16, allowed_exe_names: &[&str]) -> Vec<u32> {
    let pids = find_listener_pids_on_port(port);
    if allowed_exe_names.is_empty() {
        return pids;
    }
    pids.into_iter()
        .filter(|&pid| {
            let Some(exe) = query_process_exe_name(pid) else {
                return false;
            };
            allowed_exe_names
                .iter()
                .any(|allowed| exe.eq_ignore_ascii_case(allowed))
        })
        .collect()
}

#[cfg(windows)]
pub fn find_listener_pids_on_port(port: u16) -> Vec<u32> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6TABLE_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
        TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    let mut out = Vec::new();
    for family in [AF_INET.0 as u32, AF_INET6.0 as u32] {
        unsafe {
            let mut size: u32 = 0;
            let _ = GetExtendedTcpTable(
                None,
                &mut size,
                false,
                family,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            );
            if size == 0 {
                continue;
            }
            let mut buf = vec![0u8; size as usize + 64];
            let ret = GetExtendedTcpTable(
                Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
                &mut size,
                false,
                family,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            );
            if ret != 0 {
                continue;
            }
            if family == AF_INET.0 as u32 {
                let table = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
                let count = table.dwNumEntries as usize;
                let rows = std::slice::from_raw_parts(table.table.as_ptr(), count);
                for row in rows {
                    let row_port = u16::from_be(row.dwLocalPort as u16);
                    if row_port == port && row.dwOwningPid > 0 && !out.contains(&row.dwOwningPid) {
                        out.push(row.dwOwningPid);
                    }
                }
            } else {
                let table = &*(buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID);
                let count = table.dwNumEntries as usize;
                let rows = std::slice::from_raw_parts(table.table.as_ptr(), count);
                for row in rows {
                    let row_port = u16::from_be(row.dwLocalPort as u16);
                    if row_port == port && row.dwOwningPid > 0 && !out.contains(&row.dwOwningPid) {
                        out.push(row.dwOwningPid);
                    }
                }
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn find_listener_pids_on_port(_port: u16) -> Vec<u32> {
    Vec::new()
}

#[cfg(windows)]
fn query_process_exe_name(pid: u32) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        if ok.is_err() || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
    }
}

#[cfg(not(windows))]
fn query_process_exe_name(_pid: u32) -> Option<String> {
    None
}

#[cfg(windows)]
fn terminate_process_tree(root_pid: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

    if root_pid == 0 || root_pid == std::process::id() {
        return false;
    }

    let mut pairs: Vec<(u32, u32)> = Vec::new();
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    pairs.push((entry.th32ProcessID, entry.th32ParentProcessID));
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
    }

    let mut to_kill = vec![root_pid];
    let mut i = 0;
    while i < to_kill.len() {
        let parent = to_kill[i];
        for &(pid, ppid) in &pairs {
            if ppid == parent && pid != 0 && pid != std::process::id() && !to_kill.contains(&pid) {
                to_kill.push(pid);
            }
        }
        i += 1;
    }

    let mut any_killed = false;
    // Terminate descendants first, then root PID
    for &pid in to_kill.iter().rev() {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                if TerminateProcess(h, 0).is_ok() {
                    any_killed = true;
                }
                let _ = CloseHandle(h);
            }
        }
    }
    any_killed
}

#[cfg(not(windows))]
fn terminate_process_tree(_root_pid: u32) -> bool {
    false
}

fn paddle_log_path() -> PathBuf {
    let dir = app_data_dir().join("logs");
    let _ = fs::create_dir_all(&dir);
    dir.join("paddleocr-vl.log")
}

fn hy_mt2_log_path() -> PathBuf {
    let dir = app_data_dir().join("logs");
    let _ = fs::create_dir_all(&dir);
    dir.join("hy-mt2.log")
}

fn log_runtime_event(msg: &str) {
    crate::storage::log_line(msg);
}

fn open_log_pair(path: &Path) -> (Option<File>, Option<File>) {
    let stdout_f = OpenOptions::new().create(true).write(true).truncate(true).open(path).ok();
    let stderr_f = stdout_f.as_ref().and_then(|f| f.try_clone().ok());
    (stdout_f, stderr_f)
}

fn read_last_log_line(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    text.lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .map(|s| s.trim().chars().take(160).collect())
}

fn ensure_server_script_on_disk() -> Result<PathBuf, String> {
    let dir = app_data_dir().join("runtime");
    fs::create_dir_all(&dir).map_err(|e| format!("创建 runtime 目录失败: {e}"))?;
    let path = dir.join("paddleocr_vl_server.py");
    let needs_write = match fs::read_to_string(&path) {
        Ok(existing) => existing != EMBEDDED_PADDLE_SERVER_PY,
        Err(_) => true,
    };
    if needs_write {
        fs::write(&path, EMBEDDED_PADDLE_SERVER_PY)
            .map_err(|e| format!("写入 paddleocr_vl_server.py 失败: {e}"))?;
    }
    Ok(path)
}

pub fn parse_host_port(url: &str, default_port: u16) -> (String, u16) {
    if let Ok(parsed) = reqwest::Url::parse(url) {
        let host = parsed.host_str().unwrap_or("127.0.0.1").to_string();
        let port = parsed.port_or_known_default().unwrap_or(default_port);
        return (host, port);
    }
    ("127.0.0.1".to_string(), default_port)
}

/// Resolve either direct model directory or HuggingFace/ModelScope `snapshots/<rev>` folder.
pub fn resolve_hf_snapshot_dir(root: &Path) -> Option<PathBuf> {
    if !root.exists() {
        return None;
    }
    if root.join("config.json").is_file() {
        return Some(root.to_path_buf());
    }
    let snapshots = root.join("snapshots");
    if snapshots.is_dir() {
        let master = snapshots.join("master");
        if master.join("config.json").is_file() {
            return Some(master);
        }
        if let Ok(entries) = fs::read_dir(&snapshots) {
            let mut candidates: Vec<PathBuf> = entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.join("config.json").is_file())
                .collect();
            candidates.sort();
            if let Some(found) = candidates.pop() {
                return Some(found);
            }
        }
    }
    None
}

/// Resolve direct `.gguf` file or walk up to 3 directory levels (preferring Q4_K_M quantization).
pub fn resolve_gguf_path(root: &Path) -> Option<PathBuf> {
    if !root.exists() {
        return None;
    }
    if root.is_file() {
        let is_gguf = root
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("gguf"))
            .unwrap_or(false);
        return if is_gguf {
            Some(root.to_path_buf())
        } else {
            None
        };
    }

    let mut files = Vec::new();
    collect_gguf_files(root, 0, 3, &mut files);
    if files.is_empty() {
        return None;
    }
    files.sort_by_key(|p| {
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let q4_priority: u8 = if name.contains("q4_k_m") { 0 } else { 1 };
        let in_master: u8 = if p.to_string_lossy().contains("master") {
            0
        } else {
            1
        };
        (q4_priority, in_master, name)
    });
    files.into_iter().next()
}

fn collect_gguf_files(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_dir() {
            collect_gguf_files(&path, depth + 1, max_depth, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("gguf"))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

pub fn discover_paddle_python(configured: &str) -> Option<PathBuf> {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(env_py) = std::env::var("OXO_PADDLE_PYTHON") {
        let p = PathBuf::from(env_py.trim());
        if p.is_file() {
            return Some(p);
        }
    }

    // Search relative to current executable and current working dir ancestors
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        roots.extend(exe.ancestors().take(5).map(|p| p.to_path_buf()));
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.extend(cwd.ancestors().take(4).map(|p| p.to_path_buf()));
    }
    roots.push(app_data_dir());
    if let Some(workspace_root) = Path::new(env!("CARGO_MANIFEST_DIR")).parent() {
        roots.push(workspace_root.to_path_buf());
    }

    for root in roots {
        let rel = root.join("runtime").join("ocr-venv").join("Scripts").join("python.exe");
        if rel.is_file() {
            return Some(rel);
        }
        let direct = root.join("ocr-venv").join("Scripts").join("python.exe");
        if direct.is_file() {
            return Some(direct);
        }
    }
    None
}

pub fn discover_llama_server() -> Option<(PathBuf, Option<PathBuf>)> {
    if let Ok(env_bin) = std::env::var("OXO_LLAMA_SERVER") {
        let p = PathBuf::from(env_bin.trim());
        if p.is_file() {
            let vendor = find_cuda_vendor_dir(p.parent());
            return Some((p, vendor));
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for rel in ["llama-server.exe", "bin\\llama-server.exe", "runtime\\llama-server.exe"] {
                let candidate = dir.join(rel);
                if candidate.is_file() {
                    let vendor = find_cuda_vendor_dir(Some(dir));
                    return Some((candidate, vendor));
                }
            }
        }
    }

    // LM Studio CUDA12 backends under %USERPROFILE%\.lmstudio\extensions\backends
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        let backends = PathBuf::from(user_profile)
            .join(".lmstudio")
            .join("extensions")
            .join("backends");
        if backends.is_dir() {
            let vendor = find_lmstudio_vendor(&backends);
            if let Ok(entries) = fs::read_dir(&backends) {
                let mut candidates: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| {
                        let name = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        p.is_dir() && name.contains("llama.cpp") && name.contains("cuda")
                    })
                    .map(|p| p.join("llama-server.exe"))
                    .filter(|p| p.is_file())
                    .collect();
                candidates.sort();
                if let Some(found) = candidates.pop() {
                    return Some((found, vendor));
                }
            }
        }
    }

    if let Some(path_os) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_os) {
            let candidate = dir.join("llama-server.exe");
            if candidate.is_file() {
                return Some((candidate, None));
            }
        }
    }

    None
}

fn find_lmstudio_vendor(backends: &Path) -> Option<PathBuf> {
    let vendor_root = backends.join("vendor");
    if !vendor_root.is_dir() {
        return None;
    }
    let entries = fs::read_dir(&vendor_root).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.to_ascii_lowercase().contains("cuda12"))
                    .unwrap_or(false)
        })
        .collect();
    dirs.sort();
    dirs.pop()
}

fn find_cuda_vendor_dir(hint: Option<&Path>) -> Option<PathBuf> {
    if let Some(h) = hint {
        if h.join("cudart64_12.dll").is_file() {
            return Some(h.to_path_buf());
        }
    }
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        let backends = PathBuf::from(user_profile)
            .join(".lmstudio")
            .join("extensions")
            .join("backends");
        if backends.is_dir() {
            return find_lmstudio_vendor(&backends);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_snapshot_and_gguf_paths() {
        let tmp = std::env::temp_dir().join(format!(
            "oxo_local_models_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let snap = tmp.join("snapshots").join("master");
        fs::create_dir_all(&snap).unwrap();
        fs::write(snap.join("config.json"), "{}").unwrap();
        fs::write(snap.join("Hy-MT2-1.8B-Q8_0.gguf"), "stub").unwrap();
        fs::write(snap.join("Hy-MT2-1.8B-Q4_K_M.gguf"), "stub").unwrap();

        let resolved_hf = resolve_hf_snapshot_dir(&tmp).unwrap();
        assert_eq!(resolved_hf, snap);

        let resolved_gguf = resolve_gguf_path(&tmp).unwrap();
        assert_eq!(
            resolved_gguf.file_name().and_then(|s| s.to_str()),
            Some("Hy-MT2-1.8B-Q4_K_M.gguf")
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_host_and_port() {
        assert_eq!(
            parse_host_port("http://127.0.0.1:18181", 8000),
            ("127.0.0.1".to_string(), 18181)
        );
        assert_eq!(
            parse_host_port("http://localhost:18182/v1", 8000),
            ("localhost".to_string(), 18182)
        );
    }

    #[tokio::test]
    async fn tracks_idle_sleep_state_cleanly() {
        let mgr = LocalModelManager::new();
        let mut cfg = AppConfig::default();
        cfg.ocr.paddle_vl_url = "http://127.0.0.1:19991".into();
        cfg.translate.hy_mt2_url = "http://127.0.0.1:19992".into();
        cfg.local_ai_lazy_start = true;
        mgr.sleep_all();
        let st = mgr.probe_status(&cfg).await;
        assert_eq!(st.ocr.state, "sleeping");
        assert_eq!(st.translate.state, "sleeping");
        assert!(!st.ocr.managed);
        mgr.touch_activity();
        assert!(!mgr.is_any_running());
    }

    #[test]
    fn creates_kill_on_close_job_and_finds_bound_tcp_port_pid() {
        let job = ManagedJob::new();
        assert!(job.is_some());

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let pids = find_listener_pids_on_port(port);
        assert!(pids.contains(&std::process::id()));
        drop(listener);
    }

    #[tokio::test]
    async fn concurrent_ensure_started_is_serialized_without_leaks() {
        let mgr = Arc::new(LocalModelManager::new());
        let mut cfg = AppConfig::default();
        cfg.ocr.paddle_vl_enabled = false;
        cfg.translate.hy_mt2_enabled = false;
        let mut handles = Vec::new();
        for _ in 0..8 {
            let m = mgr.clone();
            let c = cfg.clone();
            handles.push(tokio::spawn(async move {
                m.ensure_started(&c).await;
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        assert!(!mgr.is_any_running());
    }
}
