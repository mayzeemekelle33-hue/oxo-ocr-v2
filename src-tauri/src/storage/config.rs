use crate::models::AppConfig;
use crate::storage::app_data_dir;
use std::path::PathBuf;

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
            if cfg.version < 5 {
                if cfg.history.max_records == 300 || cfg.history.max_records == 10 {
                    cfg.history.max_records = 50;
                }
                cfg.ui_theme = match cfg.ui_theme.trim() {
                    "light" | "frost" => "light".to_string(),
                    _ => "dark".to_string(),
                };
                cfg.version = 5;
                let _ = save_config(&cfg);
            }
            return cfg;
        }
    }
    AppConfig::default()
}

/// Atomic persistence: write `.tmp` then replace target file.
pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, &body).map_err(|e| format!("write tmp config failed: {e}"))?;
    if path.exists() {
        let _ = std::fs::remove_file(&path);
    }
    if let Err(e) = std::fs::rename(&tmp, &path) {
        std::fs::write(&path, &body).map_err(|e2| format!("save config failed: {e}; {e2}"))?;
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(())
}
