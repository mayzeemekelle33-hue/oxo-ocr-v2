# Changelog

All notable changes to **OXO OCR** are documented in this file.

## [2.0.0] - 2026-11-27

### Added
- **Real-Time In-Region Graphic Translation (`Alt+Q`)**: Select any screen region to display frosted-glass rounded translation blocks directly over live design canvases, media, or games, paired with a detached top optical control dock that never covers translated text.
- **Precision Optical Instrument Console UI**: Ground-up redesign featuring two calibrated flagship themes (**Dark Optical Slate** & **Light Lab Porcelain**) and a bespoke 40+ glyph `1.5px` duotone geometric SVG icon system (`OxoIcon.vue`) with zero emoji icons.
- **Multi-Engine OCR Pipeline**: Native zero-bloat `Windows.Media.Ocr` (~35–45 ms in-memory, automatic 2× Lanczos3 small-crop upscaling & dark-background polarity inversion), plus optional Local PP-OCR/Umi-OCR HTTP, Baidu Cloud Accurate (word boxes), and OpenAI-compatible Vision LLM.
- **Proxy-Immune High-Speed Translation Router**: Dual HTTP/2 clients (`no_proxy` direct CN Youdao + health-scored Edge / Google / MyMemory / Local NMT `MTranServer` / LLM), single-RTT batch array translation, and persistent BLAKE3 SQLite translation cache (`< 2 ms` hit).
- **Table & Hybrid Document Reconstruction (`Alt+B`)**: Span-safe interactive table editor (`rowSpan` / `colSpan` merge & split) and mixed heading/paragraph/list/embedded-table document reconstructor with zero-dependency `.xlsx`, `.docx`, `.csv`, `.md`, and `CF_HTML` clipboard exporters.
- **History & Protected Favorites Vault**: Rolling 50-record SQLite history with original PNG screenshot recall (`PhotoLightbox` zoom & copy) and permanent favorite protection immune to rolling cap and retention pruning.
- **Direct Clipboard Image Integration**: Cut screenshots go straight onto the Windows clipboard (`CF_DIB`) for instant `Ctrl+V` anywhere, and `Ctrl+V` inside the main window immediately runs OCR + translation.
- **Windows DPAPI Secret Vault**: Optional cloud/LLM API keys encrypted at rest via native `CryptProtectData`.

### Fixed
- Eliminated WebView2 black-screen / proxy hang on Windows systems with broken local proxy settings (`--no-proxy-server` + embedded production assets).
- Fixed Vue 3 `reactive()` Proxy cloning crashes (`clonePlain`) across Settings, Table Editor, and Document Preview.
- Dynamic `Esc` shortcut registration active only while capture selector or floating translation overlays are open, avoiding conflicts with other apps.
