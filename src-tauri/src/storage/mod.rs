pub mod config;
pub mod db;
pub mod secrets;

use std::io::Write;
use std::path::PathBuf;

pub fn app_data_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("oxo-ocr-v2");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Lightweight privacy-safe diagnostic logger (`%APPDATA%\oxo-ocr-v2\runtime.log`).
/// Logs lifecycle/timings/errors only (never user OCR/translated text).
pub fn log_line(msg: &str) {
    let path = app_data_dir().join("runtime.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 262_144 {
            let _ = std::fs::rename(&path, app_data_dir().join("runtime.log.1"));
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}
