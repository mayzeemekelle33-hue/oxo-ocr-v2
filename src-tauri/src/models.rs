use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub rel_x: i32,
    pub rel_y: i32,
    pub scale_factor: f64,
    pub primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSessionMeta {
    pub session_id: String,
    pub trigger_mode: String, // "in_place" | "text" | "table" | "pin"
    pub virtual_bounds: Rect,
    pub active_monitor_index: usize,
    pub capture_bounds: Rect,
    pub cursor_x: i32,
    pub cursor_y: i32,
    pub monitors: Vec<MonitorInfo>,
    pub capture_ms: u64,
    pub image_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrWord {
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrLine {
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub words: Vec<OcrWord>,
    #[serde(default)]
    pub confidence: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrResult {
    pub engine: String,
    pub lang: String,
    pub duration_ms: u64,
    pub text: String,
    pub lines: Vec<OcrLine>,
    pub crop_w: u32,
    pub crop_h: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrLangPack {
    pub tag: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayBlock {
    pub id: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub orig_line_count: usize,
    pub avg_line_height: f32,
    pub source_text: String,
    pub translated_text: String,
    pub detected_lang: String,
    pub bg_color: String,
    pub fg_color: String,
    pub is_noisy_bg: bool,
    pub skip_translate: bool,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayInitPayload {
    pub overlay_id: String,
    pub crop_id: String,
    pub crop_url: String,
    pub phys_rect: Rect,
    pub scale_factor: f64,
    pub header_phys_h: i32,
    pub mode: String, // "in_place" | "pin"
    pub direction: String,
    pub ocr: Option<OcrResult>,
    pub blocks: Vec<OverlayBlock>,
    pub provider: String,
    pub ocr_ms: u64,
    pub translate_ms: u64,
    pub status: String, // "loading" | "ready" | "error"
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateResult {
    pub text: String,
    pub provider: String,
    pub from_used: String,
    pub to_used: String,
    pub duration_ms: u64,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchTranslateItem {
    pub text: String,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchTranslateResult {
    pub items: Vec<BatchTranslateItem>,
    pub provider: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableCell {
    pub r: usize,
    pub c: usize,
    pub row_span: usize,
    pub col_span: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableModel {
    pub n_rows: usize,
    pub n_cols: usize,
    pub cells: Vec<TableCell>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocBlock {
    pub kind: String, // "h1" | "h2" | "h3" | "p" | "li-ul" | "li-ol" | "table"
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub table: Option<TableModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRecord {
    pub id: i64,
    pub created_at: i64,
    pub kind: String,
    pub source_text: String,
    pub translated_text: String,
    pub engine: String,
    pub provider: String,
    pub duration_ms: u64,
    pub thumb_data_url: String,
    pub has_original_image: bool,
    pub is_favorite: bool,
    pub ocr_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyConfig {
    pub in_place_translate: String,
    pub capture: String,
    pub capture_table: String,
    pub translate_clipboard: String,
    pub show_main: String,
    pub unlock_click_through: String,
}

fn default_paddle_vl_enabled() -> bool {
    true
}

fn default_paddle_vl_auto_start() -> bool {
    true
}

fn default_paddle_vl_url() -> String {
    "http://127.0.0.1:18181".to_string()
}

fn default_paddle_vl_model_dir() -> String {
    r"C:\Users\NO boy\Downloads\models\PaddlePaddle--PaddleOCR-VL-1.8".to_string()
}

fn default_paddle_vl_python_path() -> String {
    String::new()
}

fn default_fallback_to_winrt() -> bool {
    true
}

fn default_hy_mt2_enabled() -> bool {
    true
}

fn default_hy_mt2_auto_start() -> bool {
    true
}

fn default_hy_mt2_url() -> String {
    "http://127.0.0.1:18182".to_string()
}

fn default_hy_mt2_model_dir() -> String {
    r"C:\Users\NO boy\Downloads\models\Tencent-Hunyuan--Hy-MT2-1.8B-GGUF".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrConfig {
    pub engine: String, // "paddleocr_vl" | "winrt" | "local_http" | "baidu" | "vision_llm"
    pub local_lang: String, // "auto" | BCP-47 tag
    pub upscale_small: bool,
    pub local_http_url: String,
    pub vision_base_url: String,
    pub vision_model: String,
    #[serde(default = "default_paddle_vl_enabled")]
    pub paddle_vl_enabled: bool,
    #[serde(default = "default_paddle_vl_auto_start")]
    pub paddle_vl_auto_start: bool,
    #[serde(default = "default_paddle_vl_url")]
    pub paddle_vl_url: String,
    #[serde(default = "default_paddle_vl_model_dir")]
    pub paddle_vl_model_dir: String,
    #[serde(default = "default_paddle_vl_python_path")]
    pub paddle_vl_python_path: String,
    #[serde(default = "default_fallback_to_winrt")]
    pub fallback_to_winrt: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateConfig {
    pub provider: String, // "auto" | "hy_mt2" | "local_nmt" | "edge" | "google" | "mymemory" | "llm"
    pub direction: String, // "auto" | "zh" | "en" | "ja" | "ko"
    pub auto_translate: bool,
    pub local_nmt_enabled: bool,
    pub local_nmt_url: String,
    pub llm_base_url: String,
    pub llm_model: String,
    #[serde(default = "default_hy_mt2_enabled")]
    pub hy_mt2_enabled: bool,
    #[serde(default = "default_hy_mt2_auto_start")]
    pub hy_mt2_auto_start: bool,
    #[serde(default = "default_hy_mt2_url")]
    pub hy_mt2_url: String,
    #[serde(default = "default_hy_mt2_model_dir")]
    pub hy_mt2_model_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureConfig {
    pub mask_opacity: f32,
    pub default_mode: String, // "in_place" | "text" | "table"
    pub show_magnifier: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayConfig {
    pub default_style: String, // "in_place" | "bilingual"
    #[serde(default = "default_glass_preset")]
    pub glass_preset: String, // "adaptive" | "dark" | "light"
    pub watch_interval_ms: u64,
}

fn default_glass_preset() -> String {
    "adaptive".to_string()
}

fn default_ui_theme() -> String {
    "dark".to_string()
}

fn default_local_ai_lazy_start() -> bool {
    true
}

fn default_local_ai_idle_unload_minutes() -> u32 {
    3
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryConfig {
    pub enabled: bool,
    pub max_records: usize,
    pub retention_days: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub version: u32,
    pub autostart: bool,
    #[serde(default = "default_ui_theme")]
    pub ui_theme: String, // "dark" | "light"
    #[serde(default = "default_local_ai_lazy_start")]
    pub local_ai_lazy_start: bool,
    #[serde(default = "default_local_ai_idle_unload_minutes")]
    pub local_ai_idle_unload_minutes: u32,
    pub hotkeys: HotkeyConfig,
    pub ocr: OcrConfig,
    pub translate: TranslateConfig,
    pub capture: CaptureConfig,
    pub overlay: OverlayConfig,
    pub history: HistoryConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: 7,
            autostart: false,
            ui_theme: "dark".to_string(),
            local_ai_lazy_start: default_local_ai_lazy_start(),
            local_ai_idle_unload_minutes: default_local_ai_idle_unload_minutes(),
            hotkeys: HotkeyConfig {
                in_place_translate: "Alt+Q".to_string(),
                capture: "Alt+O".to_string(),
                capture_table: "Alt+B".to_string(),
                translate_clipboard: "Alt+T".to_string(),
                show_main: "Alt+X".to_string(),
                unlock_click_through: "Alt+Shift+P".to_string(),
            },
            ocr: OcrConfig {
                engine: "paddleocr_vl".to_string(),
                local_lang: "auto".to_string(),
                upscale_small: true,
                local_http_url: "http://127.0.0.1:1224/api/ocr".to_string(),
                vision_base_url: "https://api.openai.com/v1".to_string(),
                vision_model: "gpt-4o-mini".to_string(),
                paddle_vl_enabled: default_paddle_vl_enabled(),
                paddle_vl_auto_start: default_paddle_vl_auto_start(),
                paddle_vl_url: default_paddle_vl_url(),
                paddle_vl_model_dir: default_paddle_vl_model_dir(),
                paddle_vl_python_path: default_paddle_vl_python_path(),
                fallback_to_winrt: default_fallback_to_winrt(),
            },
            translate: TranslateConfig {
                provider: "auto".to_string(),
                direction: "auto".to_string(),
                auto_translate: true,
                local_nmt_enabled: false,
                local_nmt_url: "http://127.0.0.1:8989/translate".to_string(),
                llm_base_url: "https://api.deepseek.com/v1".to_string(),
                llm_model: "deepseek-chat".to_string(),
                hy_mt2_enabled: default_hy_mt2_enabled(),
                hy_mt2_auto_start: default_hy_mt2_auto_start(),
                hy_mt2_url: default_hy_mt2_url(),
                hy_mt2_model_dir: default_hy_mt2_model_dir(),
            },
            capture: CaptureConfig {
                mask_opacity: 0.35,
                default_mode: "in_place".to_string(),
                show_magnifier: true,
            },
            overlay: OverlayConfig {
                default_style: "in_place".to_string(),
                glass_preset: "adaptive".to_string(),
                watch_interval_ms: 500,
            },
            history: HistoryConfig {
                enabled: true,
                max_records: 50,
                retention_days: 30,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderHealthInfo {
    pub id: String,
    pub healthy: bool,
    pub ewma_ms: u64,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelStatus {
    pub name: String,
    pub enabled: bool,
    pub state: String, // "ready" | "starting" | "sleeping" | "stopped" | "error" | "disabled"
    pub endpoint: String,
    pub model_path: String,
    pub device: String,
    pub vram_used_mb: u64,
    pub load_ms: u64,
    pub last_error: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub managed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelRuntimeStatus {
    pub ocr: LocalModelStatus,
    pub translate: LocalModelStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdlePurgeReport {
    pub killed_pids: Vec<u32>,
    pub closed_overlays: usize,
    pub cleared_crops: usize,
    pub pruned_temp_files: usize,
    pub host_working_set_mb: f64,
    pub status: LocalModelRuntimeStatus,
}
