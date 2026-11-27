# 04. Master Development Documentation — OXO OCR v2 (Next-Gen)

| Field | Specification |
| :--- | :--- |
| **Project Name** | **OXO OCR v2** (Next-Gen Screenshot OCR, In-Region Translation & Document Tool) |
| **Repository** | `oxo-ocr-v2` |
| **Target Platform** | Windows 10 (2004+, Build 19041+) / Windows 11 x64 |
| **Tech Stack** | **Tauri v2** (Rust 1.98 Backend) + **Vue 3.5 + TypeScript + Vite 6** |
| **Design Philosophy** | **Instant (`< 80 ms` capture)** · **Fast Translation (`150–350 ms` online / `20–60 ms` offline)** · **In-Place Overlay** · **Private & Lightweight (`~6–10 MB` base)** |

---

## 1. Product Scope & Enhanced Feature Matrix

OXO OCR v2 inherits every capability of `oxo-ocr` v0.1.4, fixes all 12 audited bugs, and introduces major enhancements:

| ID | Feature | Priority | Upgrade Over `oxo-ocr` v0.1.4 |
| :--- | :--- | :--- | :--- |
| **F1** | **Instant Multi-Monitor Capture & Precision Selector** | **P0** | Pre-warmed frameless overlay (`< 60 ms`), spans all monitors, resizable/draggable selection box, pixel magnifier loupe, zero disk PNG thrashing |
| **F2** | **Direct In-Region Chinese-English Translation Overlay** *(NEW)* | **P0** | Translates and displays Chinese↔English **directly inside the selected screen area** (Smart In-Place Replacement, Bilingual Card, Hold-to-Peek, Pin, Click-Through) |
| **F3** | **Ultra-Fast Translation Engine** | **P0** | Rust `reqwest` HTTP/2 pool + Edge cached JWT batching + adaptive hedged racing + BLAKE3 SQLite cache + optional Local Offline NMT (`MTranServer` / ONNX) + LLM SSE streaming |
| **F4** | **Dual Offline OCR + Fixed Cloud OCR** | **P0 / P1** | Native `windows-rs` WinRT OCR (`40–120 ms`, 0 MB) + optional **PP-OCRv5 ONNX** (`ort` DirectML/CUDA/CPU, ~22 MB pack) + fixed Baidu `accurate` (with bboxes) + Vision LLM OCR + OS language-pack detection |
| **F5** | **Unified Recognition & Translation Panel** | **P0** | Always-editable dual pane, 4 copy modes (Smart Join / Keep Lines / Single Line / Append), Re-OCR with engine/lang switch, Clipboard Image (`Ctrl+V`) & File Drag-Drop OCR, Clipboard Hot Translate (`Alt+T`) |
| **F6** | **Enhanced Table Reconstruction & Export** | **P1** | Visual ruling-line projection + word clustering, true **`rowSpan` + `colSpan` inference**, fixed `TableEditor` row/col deletion, one-click `"Convert to Table"` from any OCR, HTML rich-table clipboard copy, zero-dep `.xlsx` / `.csv` / `.md` / `.html` export |
| **F7** | **Hybrid Word Document Reconstruction** | **P1** | Mixed heading + paragraph + list + **embedded table** segmentation, multi-column Gap-Tree ordering, `.docx` / `.doc` export |
| **F8** | **SQLite History, Pin-to-Screen & Live Watch** | **P1 / P2** | Reactive SQLite history (inspect, re-OCR, re-translate, search), raw image pin-to-screen, `WDA_EXCLUDEFROMCAPTURE` live region watch auto-translate, DPAPI key encryption |

---

## 2. System Architecture

```mermaid
flowchart TB
    subgraph Windows["Tauri v2 Multi-Window Layer (Vue 3 + TypeScript)"]
        MainWin["main Window<br/>Workspace / TableEditor / DocPreview / History / Settings"]
        SelectorWin["selector Window (Pre-Warmed)<br/>Multi-Monitor Capture + Loupe + Resizable Box"]
        OverlayWins["overlay-{id} Windows (1..8)<br/>Transparent Always-On-Top In-Region Translation / Pin"]
        Tray["Native System Tray + Menu"]
    end

    subgraph RustCore["Rust Native Core (src-tauri/src)"]
        Hotkey["hotkey.rs<br/>tauri-plugin-global-shortcut"]
        Capture["capture.rs<br/>xcap / Win32 BitBlt → Arc&lt;RgbaImage&gt;<br/>capture:// custom protocol"]
        OcrMgr["ocr/mod.rs<br/>WinRT (windows-rs) | PP-OCRv5 (ort DirectML) | Cloud"]
        Merger["overlay/block_merger.rs &amp; color_sampler.rs<br/>Paragraph Clustering + BG/FG Sampling"]
        Trans["translate/mod.rs<br/>BLAKE3 Cache → Local NMT / Edge JWT Batch / Hedged Race / SSE"]
        Layout["structure/<br/>Table (Line Projection + rowSpan) &amp; Hybrid Layout"]
        DB["storage/db.rs &amp; secrets.rs<br/>SQLite (WAL) + Windows DPAPI"]
    end

    Tray --> Hotkey
    Hotkey --> Capture
    Capture --> SelectorWin
    SelectorWin -->|In-Place Translate| OcrMgr
    OcrMgr --> Merger
    Merger --> Trans
    Trans --> OverlayWins
    OcrMgr --> MainWin
    OcrMgr --> Layout --> MainWin
    Trans --> DB
    MainWin --> DB
```

---

## 3. Recommended Dependencies

### 3.1 Rust Backend (`src-tauri/Cargo.toml`)
- **Framework & System**: `tauri = "2"`, `tauri-plugin-global-shortcut = "2"`, `tauri-plugin-clipboard-manager = "2"`, `tauri-plugin-dialog = "2"`, `tauri-plugin-autostart = "2"`, `tauri-plugin-single-instance = "2"`
- **Windows Native & Capture**:
  - `xcap = "0.3"` (fast multi-monitor capture)
  - `windows = "0.58"` (features: `Media_Ocr`, `Graphics_Imaging`, `Storage_Streams`, `Globalization`, `Security_Cryptography`, `Win32_UI_WindowsAndMessaging`, `Win32_Graphics_Gdi`, `Win32_Foundation`)
  - `image = "0.25"` (in-memory crop, Lanczos3 2× upscale, color sampling, ruling-line projection)
- **Async Runtime & Fast Translation HTTP**: `tokio = { version = "1", features = ["full"] }`, `reqwest = { version = "0.12", features = ["json", "http2", "gzip", "brotli", "stream", "rustls-tls"] }`, `futures = "0.3"`
- **Storage, Cache & Security**: `rusqlite = { version = "0.32", features = ["bundled"] }`, `blake3 = "1"`, `lru = "0.12"`, `serde`, `serde_json`, `uuid`
- **Optional High-Accuracy Local OCR (Feature-Gated)**: `ort` (with `directml` feature for RTX 3080 / Windows GPU) or `paddle-ocr-rs`

### 3.2 Frontend (`package.json`)
- `vue = "^3.5"`, `typescript = "^5.7"`, `vite = "^6"`, `@tauri-apps/api = "^2"`
- Zero heavy UI or Office libraries: retain clean custom CSS + zero-dependency TypeScript OOXML exporter (`src/core/export.ts`, migrated and tested from `oxo-ocr`).

---

## 4. Directory Structure

```text
oxo-ocr-v2/
├── docs/
│   ├── 01-audit-and-oss-research.md
│   ├── 02-architecture-and-translation-speed.md
│   ├── 03-in-region-translation-spec.md
│   └── 04-development-guide.md
├── src/                                  # Vue 3 + TypeScript Frontend
│   ├── main.ts                           # Entry router: main | selector | overlay
│   ├── windows/
│   │   ├── MainWindow.vue                # Panel shell (Tabs, TitleBar, Toast)
│   │   ├── SelectorWindow.vue            # Multi-monitor snipping + loupe + resize
│   │   └── RegionOverlayWindow.vue       # In-region translation / pin / peek
│   ├── components/
│   │   ├── ResultPanel.vue               # Unified OCR + Translation + Re-OCR
│   │   ├── TableEditor.vue               # Fixed span math + rich copy + export
│   │   ├── DocPreview.vue                # Hybrid doc+table block editor
│   │   ├── HistoryList.vue               # Live SQLite list + detail inspect
│   │   └── SettingsPanel.vue             # Hotkeys, OCR packs, Providers, Local NMT
│   ├── core/
│   │   ├── ipc.ts                        # Typed Tauri invoke / event wrappers
│   │   ├── typography.ts                 # CJK↔EN binary-search font auto-fitter
│   │   ├── table.ts                      # Dense matrix & span-safe editor ops
│   │   └── export.ts                     # Zero-dep OOXML (.xlsx / .docx / csv / md / html)
│   └── styles/
├── src-tauri/                            # Rust Native Backend
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── capabilities/default.json
│   └── src/
│       ├── main.rs / lib.rs              # App bootstrap, tray, pre-warmed windows
│       ├── commands.rs                   # Tauri IPC handlers
│       ├── capture.rs                    # Multi-monitor capture + capture:// protocol
│       ├── hotkeys.rs                    # Global hotkey manager & conflict report
│       ├── ocr/
│       │   ├── mod.rs                    # Unified OcrResult trait & dispatcher
│       │   ├── winrt.rs                  # Native Windows.Media.Ocr (in-memory)
│       │   ├── rapidocr.rs               # Optional PP-OCRv5 ONNX (DirectML/CPU)
│       │   └── cloud.rs                  # Baidu `accurate` + OpenAI Vision
│       ├── overlay/
│       │   ├── mod.rs                    # Multi-overlay lifecycle + Win32 affinity/click-through
│       │   ├── block_merger.rs           # Spatial line-to-paragraph clustering
│       │   ├── color_sampler.rs          # Perimeter BG/FG + WCAG contrast check
│       │   └── watcher.rs                # WDA_EXCLUDEFROMCAPTURE live-diff watch loop
│       ├── translate/
│       │   ├── mod.rs                    # Health-scored hedged racing router
│       │   ├── cache.rs                  # L1 LRU + L2 SQLite BLAKE3 cache
│       │   ├── edge.rs                   # Cached JWT + single-RTT batch API
│       │   ├── google.rs                 # HTTP/2 gtx + delimiter batching
│       │   ├── local_nmt.rs              # MTranServer / local NMT HTTP client
│       │   ├── llm.rs                    # OpenAI / DeepSeek / Ollama SSE streaming
│       │   └── fallback.rs               # Tencent / Baidu / MyMemory concurrent chunks
│       ├── structure/
│       │   ├── table.rs                  # Line projection + rowSpan/colSpan inference
│       │   └── layout.rs                 # Hybrid doc+table & Gap-Tree column order
│       └── storage/
│           ├── config.rs                 # Atomic config persistence
│           ├── db.rs                     # SQLite history + translation cache
│           └── secrets.rs                # Windows DPAPI credential vault
├── tests/                                # Unit & integration test suites
└── README.md
```

---

## 5. Core IPC Contracts & Data Schemas

### 5.1 Tauri Commands (`invoke`)

| Command | Input | Output | Purpose |
| :--- | :--- | :--- | :--- |
| `start_capture_session` | `{ triggerMode: 'in_place' \| 'text' \| 'table' \| 'pin' }` | `CaptureSessionMeta` (`sessionId`, `monitors[]`, `virtualBounds`) | Captures screens in RAM, warms Edge JWT, shows pre-warmed selector |
| `confirm_selection` | `{ sessionId, physRect: Rect, action }` | `SelectionJobId` | Crops in RAM (`<5 ms`), spawns overlay or sends to `main`, launches OCR |
| `run_ocr` | `{ cropId, engine, lang, upscale }` | `OcrResult` (lines, words, polygons, confidence, durationMs) | Runs WinRT / PP-OCRv5 / Cloud OCR in memory |
| `translate_region_blocks` | `{ cropId, ocrResult, direction, provider }` | `Vec<OverlayBlock>` (bbox, bg/fg colors, original, translated, provider, cached) | Runs block merger + color sampler + single-RTT batch translate |
| `translate_text` | `{ text, from, to, provider, streamChannel? }` | `TranslateResult` | Fast translation for ResultPanel / Clipboard Hot Translate (`Alt+T`) |
| `overlay_set_mode` | `{ label, clickThrough?, pinned?, watch? }` | `void` | Controls Win32 `WS_EX_TRANSPARENT`, pinning, and live watch loop |
| `ocr_list_languages` | `{}` | `Vec<OcrLangPack>` | Lists installed WinRT OCR packs & PP-OCRv5 pack status |
| `ocr_from_clipboard_or_file` | `{ path?: string }` | `OcrResult` | OCR from pasted clipboard bitmap or dropped image file |
| `history_query` / `history_delete` | `{ kind?, query?, limit }` | `Vec<HistoryRecord>` | Live SQLite history query & deletion |
| `secrets_set` / `secrets_has` | `{ keyName, secret }` | `bool` | DPAPI-encrypted storage for optional cloud/LLM keys |

### 5.2 SQLite Schema (`%APPDATA%\oxo-ocr-v2\oxo.db`)

```sql
CREATE TABLE history (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  created_at INTEGER NOT NULL,
  kind TEXT NOT NULL,           -- 'in_place' | 'text' | 'translate' | 'table' | 'doc'
  source_text TEXT NOT NULL,
  translated_text TEXT DEFAULT '',
  ocr_json TEXT,                -- Full OcrResult for Re-OCR / Convert-to-Table
  thumb_jpeg BLOB,              -- 280px thumbnail
  crop_png_path TEXT,           -- Optional retained crop for Re-OCR
  engine TEXT,
  provider TEXT,
  duration_ms INTEGER
);

CREATE TABLE translation_cache (
  hash BLOB PRIMARY KEY,        -- 32-byte BLAKE3(provider|from|to|text)
  provider TEXT NOT NULL,
  src_lang TEXT NOT NULL,
  tgt_lang TEXT NOT NULL,
  translated TEXT NOT NULL,
  hit_count INTEGER DEFAULT 1,
  updated_at INTEGER NOT NULL
);
```

### 5.3 Default Global Hotkeys

| Action | Default Hotkey | Behavior |
| :--- | :--- | :--- |
| **In-Region Instant Translate (`选区原地翻译`)** | `Alt+Q` | Drag box → release → Chinese↔English displays directly inside the selected area |
| **Screenshot OCR & Translate (`截图识译`)** | `Alt+O` | Drag box → choose In-Place / Text / Table / Pin (default configurable) |
| **Screenshot Table (`截图表格`)** | `Alt+B` | Drag box → direct table reconstruction into `TableEditor` |
| **Clipboard Hot Translate (`剪贴板翻译`)** | `Alt+T` | Translate clipboard text immediately (or clipboard image if image is copied!) |
| **Toggle Main Window (`显示/隐藏主窗`)** | `Alt+X` | Show/hide main workspace panel |

---

## 6. Phased Development Milestones

| Phase | Scope & Deliverables | Acceptance Criteria |
| :--- | :--- | :--- |
| **M1 — Native Foundation & Instant Capture** | Tauri v2 + Vue 3 + TS scaffold, native tray + global hotkeys, in-memory multi-monitor capture (`capture://`), pre-warmed selector with resize handles + loupe, native `windows-rs` WinRT OCR, DPAPI config & SQLite store | Hotkey → selector **`< 80 ms`**; confirm → WinRT OCR **`< 150 ms`**; multi-monitor mixed-DPI (100% + 150%) pixel-exact; zero PowerShell processes |
| **M2 — Ultra-Fast Translation Router & Cache** | Rust `reqwest` HTTP/2 pool, Edge cached JWT batching, health-scored hedged racing (Edge / Google / Tencent / MyMemory), BLAKE3 L1+L2 SQLite cache, Local MTranServer / LLM SSE streaming support, unified `ResultPanel` + `Alt+T` | Cold-start CN translation **`< 450 ms`**; warm batch **`< 350 ms`**; local NMT **`< 60 ms`**; cache hit **`< 2 ms`**; zero cache collision on unit tests |
| **M3 — Direct In-Region Chinese-English Overlay** *(Core New Feature)* | Spatial block merger, perimeter BG/FG sampler + WCAG guard, CJK↔EN binary-search font fitter, multi-overlay transparent windows, Smart In-Place / Bilingual Card / Hold-to-Peek modes, Pin + Click-Through (`WS_EX_TRANSPARENT`) | Select English or Chinese region via `Alt+Q` → translated text renders directly inside selected box in **`< 550 ms`**; mixed DPI aligned; ZH→EN no clipping; Hold `Space` reveals original cleanly |
| **M4 — Enhanced OCR, Tables, Docs & History** | Optional PP-OCRv5 ONNX (`ort` DirectML GPU) pack loader, fixed Baidu `accurate` bbox OCR, Clipboard/File image OCR, Table ruling-line + `rowSpan` inference, fixed `TableEditor` + rich HTML clipboard copy, hybrid `DocPreview` + `.xlsx`/`.docx` export, reactive SQLite history with Re-OCR | PP-OCRv5 runs on RTX 3080 via DirectML (`< 80 ms`); 5×5 + merged-row/col tables export cleanly to Excel; mixed doc+table exports cleanly to Word; all 12 legacy bugs closed |
| **M5 — Live Watch Mode, Packaging & QA** | `WDA_EXCLUDEFROMCAPTURE` live-watch auto-translate loop, automated Rust + Vitest suite, multi-monitor DPI E2E tests, release build (portable `.exe` + NSIS installer) | Base release binary **`≤ 12 MB`**; 100× continuous capture/overlay stress test with zero handle/memory leaks; all unit & E2E checks green |

---

## 7. Risk Register & Mitigations

| # | Risk | Severity | Mitigation |
| :--- | :--- | :--- | :--- |
| **R1** | Microsoft Edge unofficial JWT endpoint changes or rate-limits | High | Never single-provider dependent: hedged router transparently falls back to Google / user official keys (Tencent/Volcengine/Baidu/DeepSeek) / optional offline Local NMT (`MTranServer`). |
| **R2** | ZH→EN text expansion overflows tight UI buttons in In-Region mode | High | Binary-search font fitter + elastic box expansion into free vertical margin + hover full-text popover + instant switch to Bilingual Card mode. |
| **R3** | Mixed-DPI multi-monitor coordinate drift on transparent overlays | High | All capture/OCR/window coordinates stay strictly in Win32 physical pixels (`PhysicalPosition`/`PhysicalSize`), dividing by live `devicePixelRatio` only at final DOM render. |
| **R4** | Windows OCR language pack missing on target machine | Medium | Startup check via `AvailableRecognizerLanguages()`; UI shows installed packs + one-click guide OR one-click download of offline PP-OCRv5 ONNX pack (zero OS language dependency). |
| **R5** | WebView2 transparent window flicker on first show | Medium | Pre-warm hidden overlay/selector pool; keep window hidden until first frame paint (`requestAnimationFrame`), then reveal with `show()`. |
| **R6** | `ort` DirectML GPU driver edge cases on older GPUs | Low | Automatic fallback chain: `DirectML` → `CPU (AVX2)` with graceful error handling and user toggle in Settings. |
