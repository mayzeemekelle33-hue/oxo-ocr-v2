# 01. Existing Tool Audit (`oxo-ocr` v0.1.4) & Open-Source Research Report

> **Audited Baseline:** `oxo-ocr` v0.1.4 (Neutralino.js 6.3 + Vue 3 + PowerShell 5.1 Helpers)  
> **Target Repository:** `oxo-ocr-v2`  
> **Host Toolchain Verified:** Windows 11 Build 26200, Rust 1.98 / Cargo, Node.js v24.13 / npm 11.8

---

## 1. Executive Summary

`oxo-ocr` v0.1.4 is a lightweight (~2.80 MB single exe) Windows OCR screenshot tool covering screenshot text extraction, Chinese-English translation, heuristic table reconstruction (`xlsx`/`csv`/`md`/`html`), and Word document export (`docx`/`doc`).

A full file-by-file source audit and review of its recorded runtime baselines show that **`oxo-ocr` has reached the hard ceiling of its Neutralino + PowerShell architecture**:

1. **Per-operation PowerShell cold starts + double full-screen PNG disk I/O** cause `713 ms` hotkey→overlay latency (target `<150 ms`), `552–1,151 ms` crop latency, and `431 ms` OCR latency (when WinRT itself only takes `95–170 ms`).
2. **Translation latency (`1.5 s – 16 s`) is severely bottlenecked** by sequential cold-start timeouts (Google 10 s timeout in China → un-cached Bing HTML scrape failing 2× → MyMemory), per-chunk PowerShell launches, zero HTTP keep-alive pooling, and serial chunk requests.
3. **Single-window morphing** (`App.vue:118-158`) destroys the overlay on confirm, locks selection to one monitor, broke native titlebar dragging, and **architecturally prevents displaying Chinese-English translations directly inside the selected screen area**.
4. **Twelve concrete bugs and functional gaps** exist across OCR, caching, table editing, layout analysis, and history refresh.

Recreating the tool in **Tauri v2 (Rust core + Vue 3 / TypeScript)** keeps the compact footprint and reuses the proven zero-dependency OOXML export design while enabling **5×–15× faster capture/OCR**, **5×–30× faster translation**, **dual offline OCR engines (WinRT + optional PP-OCRv5 ONNX/DirectML)**, and **native transparent/click-through in-region translation overlays**.

---

## 2. Deep Audit of `oxo-ocr` (v0.1.4)

### 2.1 Measured Runtime Baseline (from `oxo-ocr` Logs & Docs)

| Pipeline Stage | Measured (`v0.1.4`) | Target (`v0.1`) | Root Cause |
| :--- | :--- | :--- | :--- |
| Hotkey → Overlay Visible | **713 ms** | `< 150 ms` | PS cold start (~350 ms) + `Add-Type` C# compile + full 6700×1440 PNG write + IPC read + Canvas JPEG re-encode |
| Confirm → Crop PNG Ready | **552 – 1,151 ms** | `< 50 ms` | Re-reads full multi-MB PNG from disk a 2nd time (`capture.js:64`), decodes again, encodes PNG, writes to disk |
| Crop → Local OCR Complete | **431 ms** (full screen 622 ms) | `< 200 ms` | WinRT takes `95–170 ms`; remaining `~260–330 ms` is PS cold start + WinRT reflection + `StorageFile` disk I/O |
| Translation (CN Cold Start) | **12,000 – 16,000 ms** | `< 500 ms` | Sequential Google 10 s timeout + Bing 2× scrape failure + MyMemory fallback |
| Translation (Warm Sticky) | **1,500 ms** (1 chunk) / **6,000 ms+** (4 chunks) | `< 350 ms` | Per-chunk PS cold start + fresh TCP/TLS handshake + serial `for` loop over 450-char chunks |

### 2.2 Concrete Bugs & Weaknesses Audited in Source Code

| ID | Severity | File & Line | Concrete Finding |
| :--- | :--- | :--- | :--- |
| **W1** | Critical | `src/helpers/cloudocr.ps1:91,110-116` | Calls Baidu `accurate_basic` (which omits `location` bboxes) while parsing `$w.location.left/top/width/height`. Every line gets `(0,0,0,0)`, breaking tables, layout, and in-region overlays under cloud OCR. |
| **W2** | Critical | `src/App.vue:118-158` | Single-window morphing hides/resizes the main panel as an overlay. Cannot keep a persistent/pinned translated overlay on screen or span selections across monitors. |
| **W3** | High | `src/core/translate.js:75-87,109-130` & `src/helpers/translate.ps1:26-84` | Serial provider fallback (10 s hang on Google), un-cached Bing HTML fetch, fresh PS process + TLS per chunk, and serial chunk loop. |
| **W4** | High | `src/helpers/screen.ps1:24,52` & `src/core/capture.js:43-96` | `screen.ps1:24` checks `'OxoNative.Screen' -as [type]` instead of `OxoNative` (always runs `csc.exe`). Full PNG is written, read twice over WebSocket IPC, and re-encoded twice. |
| **W5** | High | `src/core/translate.js:22-24` | Cache key `${provider}|${from}|${to}|${text.length}|${text.slice(0, 120)}` collides on `>120`-char texts sharing prefix & length. RAM-only (lost on restart). |
| **W6** | Medium | `src/components/ResultPanel.vue:108` | `"截取表格 →"` only emits `switch-tab('table')` without calling `buildTable(ocr.lines)`, leaving the Table tab blank after text-mode capture. |
| **W7** | Medium | `src/components/ResultPanel.vue:96,100` | Toggling `"自动翻译"` mutates `config` in memory without calling `saveConfig()` (reverts on restart). Direction dropdown change does not auto-retranslate. |
| **W8** | Medium | `src/components/TableEditor.vue:87-105` | `removeRow()`/`removeCol()` decrements `rowSpan`/`colSpan` across **every** cell in the table, corrupting unrelated merged cells. |
| **W9** | Medium | `src/core/table.js:154` & `src/core/layout.js:43-58` | `table.js` hardcodes `rowSpan: 1` and lacks visual line detection. `layout.js` has unused `tableLinesIdx`/`tableBlock` and cannot mix prose + embedded tables. |
| **W10** | Medium | `src/components/HistoryList.vue:22` & `src/App.vue:450` | Mounted with `v-show`, so `onMounted(refresh)` runs once; new captures never appear until manual Refresh. Items cannot be clicked to inspect or re-OCR. |
| **W11** | Medium | `src/components/CaptureOverlay.vue:94` | No post-drag resize/move handles, no pixel magnifier loupe, no multi-monitor spanning, and unrounded fractional CSS pixel dimensions. |
| **W12** | Low–Med | `src/core/config.js:18` & `src/core/proc.js:130` | Plaintext API keys (no DPAPI); `quote()` misses `$`/backtick escaping; no clipboard-image/file-drop OCR input; no Re-OCR button; no OS language-pack enumeration. |

### 2.3 Valuable Assets Worth Carrying Forward

1. **Zero-dependency OOXML writers (`src/core/export.js`)**: Clean `.xlsx` + `.docx` (with merged cells, headings, lists) verified by Excel/Word COM.
2. **Unified Recognition + Translation Pane UX (`ResultPanel.vue`)**: Always-editable dual-pane layout with 4 copy modes (Smart Join / Keep Lines / Single Line / Append Buffer).
3. **Resilient State-Machine Discipline**: Generation tokens (`hotkey-core.js`) and sequence guards (`captureSeq`) preventing stale async overwrites.

---

## 3. Open-Source Landscape Research

### 3.1 Leading Open-Source Desktop OCR & Overlay Tools

| Project | Stack | OCR Engines | Key Capabilities & Takeaways |
| :--- | :--- | :--- | :--- |
| **Umi-OCR** (`hiroi-sora/Umi-OCR`) | Python + PySide/QML + C++/ONNX | PaddleOCR / RapidOCR (PP-OCRv4/v5) | **Gap-Tree** multi-column layout ordering, decoupled OCR worker, local HTTP API. |
| **pot-desktop** (`pot-app/pot-desktop`) | **Tauri (Rust + Web)** | WinRT, Tesseract, RapidOCR, Cloud/VLM | Validates **Tauri + Rust** for compact size, native hooks, fast HTTP, modular translation providers. |
| **Snow Shot** (`mg-chao/snow-shot`) | C++/Qt + **Rust** (`paddle-ocr-rs`) | Native Rust `ort` (DirectML/CUDA) PP-OCRv4/v5 | Proves **Rust ONNX Runtime + DirectML** achieves GPU-accelerated local PP-OCR without Python bloat; best-in-class pin-to-screen UX. |
| **eSearch** (`xushengfeng/eSearch`) | Electron + Canvas | Local PaddleOCR (ONNX) | Multi-monitor capture, pinning, **in-place screen translation**, seamless post-capture workflow. |
| **OverTranslate** (`Hon-Lu/OverTranslate`) & **screen-translator** (`nimbus-translate/screen-translator`) | Windows Native / Qt / WPF | Windows.Media.Ocr / PaddleOCR | **Click-through transparent topmost overlays (`WS_EX_LAYERED \| WS_EX_TRANSPARENT`)** + `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` for flicker-free watch mode. |
| **LunaTranslator** (`HIllya51/LunaTranslator`) | C++ / Python / Qt | WinRT, OneOCR, Manga-OCR, PP-OCR | Multi-tier translation routing (offline NMT + online APIs + streaming LLMs) & aggressive caching. |
| **manga-image-translator** (`zyddnys`) & **koharu** (`koharu-rs`) | Python / **Rust** | DBNet/CTD + OCR | Reference algorithms for **spatial line-to-paragraph clustering**, background color fill/inpainting, and CJK↔EN font auto-fitting. |

### 3.2 Local OCR Engine Trade-Offs (Windows)

| Engine | Integration | Typical Latency | Extra Size | Role in v2 |
| :--- | :--- | :--- | :--- | :--- |
| **`Windows.Media.Ocr` (`windows-rs`)** | Direct WinRT on in-memory `SoftwareBitmap` | **40–120 ms** | **0 MB** | **Default built-in engine** (instant, zero setup, clean UI/docs) |
| **PP-OCRv5 ONNX (`ort` + DirectML/CPU)** | Native Rust `paddle-ocr-rs` / `rapidocr-rs` | **30–80 ms** (RTX 3080) / **100–220 ms** (CPU) | **~20–30 MB** (optional pack) | **High-accuracy offline engine** (dark themes, vertical/tilted, stylized fonts, mixed CJK-EN) |
| **Cloud / VLM (Baidu `accurate`, Tencent, OpenAI/Qwen-VL)** | Native Rust `reqwest` + DPAPI keys | **350–1,200 ms** | **0 MB** | **Optional fallback** (complex tables, math, handwriting) |

### 3.3 Fast Translation Backend Trade-Offs (CN-Reachable & Offline)

| Backend | Mechanism | Typical Latency | Native Batch | Role in v2 |
| :--- | :--- | :--- | :--- | :--- |
| **MTranServer (`xxnuo/MTranServer`) / CTranslate2 Opus-MT** | Local HTTP/IPC or ONNX/INT8 Marian | **20–60 ms** | Yes | **Tier 0: Optional Offline Local NMT** (zero network, private) |
| **Microsoft Edge Translator** (`edge.microsoft.com/translate/auth` + `api-edge`) | Cached JWT (~10 min) + HTTP/2 JSON array POST | **150–350 ms** | **Yes (≤100 blocks/req)** | **Tier 1 Primary Free Online** (fast in CN, single-RTT overlay batch) |
| **Domestic Cloud APIs (Tencent TMT / Volcengine / Baidu)** | Official HTTPS + HTTP/2 keep-alive | **100–300 ms** | Yes | **Tier 1 Official High-Reliability** (user API key) |
| **Google `gtx`** | Direct HTTP/2 via `reqwest` | **180–350 ms** (if reachable) | Delimiter batch | **Tier 1 Parallel Racer** (auto-deprioritized when blocked) |
| **LLM Streaming (DeepSeek / Qwen / Ollama)** | SSE streaming via Tauri Channel | TTFT **250–600 ms** | Streamed | **Tier 1 High-Quality Mode** |
| **MyMemory** | Bounded concurrent HTTP/2 chunks | **600–1,200 ms** | No (500-char limit) | **Tier 2 Last-Resort Fallback** |
