#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // CRITICAL COMPATIBILITY GUARD:
    // Prevent Windows WebView2 from routing internal `http://tauri.localhost` and `http://ipc.localhost`
    // requests through system proxies (e.g. Clash 127.0.0.1:7897 where `*.localhost` is not in ProxyOverride).
    std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "--no-proxy-server");
    oxo_ocr_v2_lib::run();
}
