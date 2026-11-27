# OXO OCR v2

**High-Speed Windows Screenshot OCR, Real-Time In-Region Graphic Translation & Document Reconstruction Suite**  
Built with **Tauri v2 (Rust Native Core) + Vue 3 + TypeScript** · Single ~6.5 MB native binary for Windows 10/11.

[![License: MIT](https://img.shields.io/badge/License-MIT-0284c7.svg)](LICENSE)
[![Platform: Windows 10/11](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0369a1.svg)](#installation--packaging)
[![Stack: Tauri v2 + Rust + Vue 3](https://img.shields.io/badge/Stack-Tauri%20v2%20%7C%20Rust%20%7C%20Vue%203-38bdf8.svg)](#architecture)

---

## Core Capabilities

1. **Real-Time In-Region Graphic Translation (`Alt+Q` — 选区原地翻译)**
   - Drag over any region in design tools, videos, games, or documents to display **frosted-glass rounded Chinese↔English translation frames** aligned directly over the original text (`1:1` Per-Monitor DPI v2 physical pixel mapping).
   - **Detached Top Optical Control Dock**: Floating toolbar sits strictly **above** the translation stage so controls never cover translated lines—even on narrow single-line selections.
   - Supports **Bilingual / In-Place** toggle, **3 Glass Presets** (Adaptive / Dark / Light), **Peek Original (`Space` / Eye hover)**, **Live Region Watch** (auto-retranslates changing subtitles/UI via `dHash`), **Click-Through (`Alt+Shift+P` unlock)**, **Pin Always-on-Top**, drag-to-detach, and dynamic `Esc` instant dismiss.

2. **Ultra-Fast In-Memory Capture & Multi-Engine OCR (`Alt+O`)**
   - Zero temp-file disk I/O: multi-monitor GDI RAM capture (`< 30 ms`) + automatic `CF_DIB` clipboard copy (ready to `Ctrl+V` paste screenshots anywhere) + `Ctrl+V` / drag-drop image recognition inside the main workbench.
   - **Built-in `Windows.Media.Ocr`** (`~35–45 ms` warm, zero model download, automatic `2×` Lanczos3 upscaling on small crops & automatic dark-theme polarity inversion).
   - Optional pluggable engines: **Local PP-OCR / Umi-OCR HTTP**, **Baidu Cloud Accurate** (with word bounding boxes), and **OpenAI-compatible Vision LLM** (`GPT-4o-mini`, `Qwen-VL`, `Ollama`).

3. **Proxy-Immune High-Speed Translation Router**
   - Dual Rust `reqwest` HTTP/2 clients: a `no_proxy` direct domestic channel (**Youdao Direct**, works out-of-the-box without API keys or broken local system proxies) raced/routed alongside **Local Offline NMT (`MTranServer`)**, **Microsoft Edge Batch**, **Google `gtx`**, **MyMemory**, and **OpenAI-compatible LLMs** (`DeepSeek`, `Qwen`, `Ollama`).
   - Single-RTT batch paragraph translation + **BLAKE3 persistent SQLite cache** (`< 2 ms` repeat hits, zero prefix-collision bugs).

4. **Table & Hybrid Document Reconstruction (`Alt+B`)**
   - Reconstructs `rowSpan` / `colSpan` merged cells into an interactive span-safe spreadsheet editor and mixed Heading / Paragraph / List / Embedded-Table document preview.
   - Zero-dependency native exports to **`.xlsx`**, **`.docx`**, **`.csv`**, **`.md`**, **`.html`**, and **`CF_HTML`** rich clipboard (paste directly into Excel or Word).

5. **History & Protected Favorites Vault**
   - Retains the latest **50 rolling records** together with original lossless PNG screenshots (click any thumbnail to inspect/zoom/copy in `PhotoLightbox`).
   - **Favorites (`收藏夹`)**: Starred records and their original screenshots are permanently protected from the 50-record rolling cap, retention expiration, and `"Clear Non-Favorites"` cleanup.

6. **Precision Optical Instrument Console UI**
   - Two contrast-calibrated flagship themes (**Dark Optical Slate `暗夜光学`** & **Light Lab Porcelain `白昼镜面`**) and 40+ bespoke `1.5px` duotone geometric SVG icons (`OxoIcon.vue` — zero emoji icons).
   - Optional cloud/LLM API keys are encrypted locally with **Windows DPAPI (`CryptProtectData`)**.

---

## Default Global Shortcuts

| Shortcut | Action | Selector HUD Keys |
| :--- | :--- | :--- |
| `Alt + Q` | **In-Place Region Translation** (drag & release to translate in place; hold `Shift` to fine-tune first) | `Q` In-Place · `Enter` Text · `B` Table |
| `Alt + O` | **Screenshot Capture** (opens multi-monitor optical selector HUD) | `Ctrl + C` Copy Image · `P` Pin Image |
| `Alt + B` | **Table Capture** (extracts structured spreadsheet & switches to Table Editor) | `Tab` Switch Monitor · `Arrow Keys` Nudge `1px` (`Shift` `10px`) |
| `Alt + T` | **Clipboard Smart Translate / Image OCR** | `Esc` / Right-Click Cancel |
| `Alt + X` | **Show / Toggle Main Workbench** | `Space` (in Overlay) Hold to Peek Original |
| `Alt + Shift + P` | **Unlock All Click-Through Overlays** | `Esc` Close Latest Overlay |

> All global shortcuts can be customized in **Settings (`设置`)**, with automatic conflict detection and one-click `Ctrl+Shift+*` conflict resolution.

---

## Installation & Packaging

### Prebuilt Release Packages
Download from **GitHub Releases** (or build locally into `release/`):
- **`OXOOCR-v2.0.0-win-x64-setup.exe`** — Standard Windows NSIS installer (Start Menu & uninstaller support).
- **`OXOOCR-v2.0.0-win-x64-portable.exe`** / **`.zip`** — Standalone single-file portable executable (~6.5 MB, no installation required; requires Windows 10/11 WebView2 Runtime, preinstalled on Windows 10 21H2+ and Windows 11).

### Build from Source

#### Prerequisites
- **Windows 10 / 11 (x64)** with at least one Windows OCR language pack installed (e.g., Simplified Chinese / English)
- **Node.js 20+** and **npm**
- **Rust stable toolchain** (`rustup`, MSVC `x86_64-pc-windows-msvc`) + Visual Studio C++ Build Tools

#### Commands
```powershell
# 1. Install frontend dependencies
npm install

# 2. Run in development mode (hot reload)
npm run tauri:dev

# 3. Run frontend & Rust test suites
npm test
npm run test:rust

# 4. Build standalone portable release binary -> src-tauri/target/release/oxo-ocr-v2.exe
npm run tauri:build

# 5. Build full NSIS installer + portable bundle
npx tauri build
```

---

## Project Structure

```text
oxo-ocr-v2/
├── src/                          # Vue 3 + TypeScript frontend
│   ├── components/               # OxoIcon (42 duotone SVGs), ResultPanel, TableEditor, DocPreview, HistoryList, SettingsPanel, PhotoLightbox
│   ├── core/                     # Typed Tauri IPC bridge, reactive store, CJK↔EN typography fitter, span-safe table engine, OOXML (.xlsx/.docx) exporters
│   ├── styles/                   # Precision Optical Instrument Console CSS token & component system (Dark / Light flagship themes)
│   └── windows/                  # MainWindow, SelectorWindow (multi-monitor HUD + 13×13 loupe), RegionOverlayWindow (detached top dock + frosted blocks)
├── src-tauri/                    # Rust native backend (Tauri v2)
│   ├── src/
│   │   ├── capture.rs            # Per-Monitor DPI v2 GDI RAM capture, CF_DIB & CF_HTML clipboard
│   │   ├── hotkeys.rs            # Global shortcuts + dynamic Esc lifecycle & pause-on-record
│   │   ├── ocr/                  # WinRT OCR (auto-upscale + dark-bg inversion), Local HTTP, Baidu Accurate, Vision LLM
│   │   ├── overlay/              # Spatial paragraph block merger, perimeter median color/contrast sampler, topmost non-overlapping window geometry
│   │   ├── structure/            # Row/column projection table reconstructor & hybrid document analyzer
│   │   ├── storage/              # Bundled SQLite (50-cap rolling history + protected favorites + BLAKE3 cache), atomic config v5, Windows DPAPI secrets
│   │   └── translate/            # Health-scored router: Local NMT, Youdao Direct (no_proxy), Edge JWT batch, Google gtx, MyMemory, OpenAI LLM
│   └── tests/live_benchmark.rs   # End-to-end WinRT OCR + block merge + translation + BLAKE3 cache benchmark
├── tests/frontend.test.ts        # Vitest suite (auto-fitter, span-safe table ops, OOXML ZIP exporters, reactive proxy safety)
├── docs/                         # Architecture, benchmark research, and in-region overlay engineering specs
├── DESIGN.md                     # Visual design system tokens & component rules
└── PRODUCT.md                    # Product scope, user workflows, and principles
```

---

## Documentation

- [Design System Specification (`DESIGN.md`)](DESIGN.md)
- [Product Specification (`PRODUCT.md`)](PRODUCT.md)
- [01. Legacy Audit & Open-Source OCR Research](docs/01-audit-and-oss-research.md)
- [02. Architecture & Translation Speed Engineering](docs/02-architecture-and-translation-speed.md)
- [03. Real-Time In-Region Translation Specification](docs/03-in-region-translation-spec.md)
- [04. Master Development Guide](docs/04-development-guide.md)

---

## License

Released under the [MIT License](LICENSE).
