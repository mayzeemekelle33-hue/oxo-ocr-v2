# 02. Structural Optimization & Translation Speed Acceleration Architecture

> **Objective:** Eliminate every latency and structural bottleneck audited in `oxo-ocr` v0.1.4, and deliver a quantified **5×–15× speedup on Capture + OCR** and **5×–30× speedup on Chinese-English Translation**.

---

## 1. End-to-End Latency Comparison (`oxo-ocr` v0.1.4 vs. Recreated v2)

| Pipeline Stage | `oxo-ocr` v0.1.4 (Measured) | Recreated v2 Target (Online) | Recreated v2 Target (Local NMT) | Key Optimization Lever |
| :--- | :--- | :--- | :--- | :--- |
| **Hotkey → Overlay Visible** | `713 ms` | **`35 – 70 ms`** (~12× faster) | **`35 – 70 ms`** | Pre-warmed hidden native overlay window + in-process DXGI/GDI capture (`xcap` / Win32) + Tauri custom protocol (`capture://`) |
| **Confirm → Region Cropped** | `552 – 1,151 ms` | **`2 – 8 ms`** (~150× faster) | **`2 – 8 ms`** | Crop directly from in-memory `RgbaImage` snapshot in Rust (zero disk PNG read/write, zero WebSocket transfer) |
| **Crop → Local OCR Result** | `431 ms` (WinRT only 95–170 ms) | **`45 – 120 ms`** (~4–8× faster) | **`30 – 90 ms`** (PP-OCRv5 GPU) | Direct `windows-rs` WinRT `SoftwareBitmap` from memory OR persistent ONNX Runtime (`ort` DirectML/CUDA) session |
| **Spatial Block Merging** | Not implemented | **`1 – 3 ms`** | **`1 – 3 ms`** | Pure Rust O(N log N) spatial line clustering before translation |
| **Translation (Cold Start CN)** | `12,000 – 16,000 ms` | **`180 – 380 ms`** (~40× faster) | **`20 – 60 ms`** (~250× faster) | Eliminated sequential 10 s Google timeout; hedged racing + cached Edge JWT + HTTP/2 pooling + optional local NMT |
| **Translation (Warm / Repeat)** | `1,500 – 6,000 ms` | **`150 – 350 ms`** (`< 2 ms` cached) | **`20 – 60 ms`** (`< 2 ms` cached) | Single-RTT native batch array API + bounded concurrent chunking + BLAKE3 SQLite cache |
| **In-Region Overlay Render** | Not supported | **`10 – 25 ms`** | **`10 – 25 ms`** | Native transparent frameless overlay window + fast perimeter bg sampling + adaptive Canvas/DOM typography |
| **Total End-to-End (Confirm → Translated On-Screen)** | **`2,600 – 17,500 ms`** | **`~250 – 550 ms`** | **`~100 – 220 ms`** | Full in-process zero-disk zero-PS1 pipeline |

---

## 2. Structural Optimizations (Replacing Legacy Weaknesses)

### 2.1 Desktop Shell & Process Model: Neutralino + 5× PS1 → Tauri v2 + Native Rust Core

```mermaid
flowchart LR
    subgraph Old["Legacy oxo-ocr (Neutralino + PowerShell)"]
        O1["Alt+O → hotkey.ps1"] --> O2["spawn screen.ps1<br/>(PS cold start + csc.exe + PNG disk)"]
        O2 --> O3["Read full PNG via WS → Canvas JPEG"]
        O3 --> O4["Read full PNG AGAIN → crop PNG disk"]
        O4 --> O5["spawn ocr.ps1<br/>(PS cold start + WinRT reflection)"]
        O5 --> O6["spawn translate.ps1 × N chunks<br/>(PS cold start + fresh TLS each)"]
    end

    subgraph New["Recreated OXO OCR v2 (Tauri v2 + Native Rust)"]
        N1["Alt+Q / Alt+O → Native RegisterHotKey"] --> N2["In-Memory Screen Buffer (xcap / DXGI)<br/>Zero disk I/O (~25 ms)"]
        N2 --> N3["Pre-Warmed Selector Overlay<br/>(Multi-Monitor + Magnifier)"]
        N3 --> N4["In-Memory Rust Crop (~3 ms)<br/>+ Dual OCR (WinRT / PP-OCRv5 ORT)"]
        N4 --> N5["Spatial Block Merger (~2 ms)"]
        N5 --> N6["Rust Async Translation Router<br/>(BLAKE3 Cache / Local NMT / Edge Batch / Race)"]
        N6 --> N7["Native Transparent Region Overlay<br/>+ Optional Main Panel Sync"]
    end
```

**Concrete structural wins:**
- **0 external PowerShell processes**: Eliminates `screen.ps1`, `ocr.ps1`, `translate.ps1`, `cloudocr.ps1`, `hotkey.ps1`, BOM hacks, `OXO1:` base64 IPC, orphan-process CIM cleanup, and AV script-blocking alerts.
- **Zero-disk hot path**: Full-screen capture lives in a `RwLock<Option<CaptureSession>>` inside Rust (`Arc<RgbaImage>` + per-monitor metadata). Frontend selector loads it via a custom Tauri URI scheme `capture://localhost/session/{id}/monitor/{idx}` (zero base64 JSON bloat!). On confirm, Rust crops directly in RAM. Temp files are completely eliminated.
- **Native Multi-Window Lifecycle**:
  - `main`: Persistent panel window (hidden to tray on close, never morphed into an overlay).
  - `selector`: Pre-warmed hidden fullscreen frameless window(s) (1 per monitor or spanning virtual screen) — instant show (`< 60 ms`), smooth multi-monitor selection, native `tauri-plugin-window` dragging for `main` without hacky `TitleBar.vue` move loops.
  - `overlay-{uuid}`: Lightweight, frameless, transparent, always-on-top floating windows anchored directly over user-selected regions.

### 2.2 Dual-Engine Offline OCR + Properly-Fixed Cloud OCR

To solve `Windows.Media.Ocr` accuracy limitations (dark themes, rotated text, thin IDE fonts, missing OS language packs) without bloating the default download:

1. **Engine A — `WinRtOcrEngine` (Built-In Default, 0 MB footprint)**:
   - Calls `Windows.Media.Ocr.OcrEngine` natively via `windows-rs` (`SoftwareBitmap::CreateCopyFromBuffer` directly from BGRA8 memory buffer — zero PNG decode, zero `StorageFile`!).
   - Exposes `OcrEngine::AvailableRecognizerLanguages()` to Settings UI so users see installed packs and get a one-click link to Windows Language Settings if missing.
   - Pre-processing toggle in Rust (`image` crate): automatic 2× Lanczos3 upscaling for small crops (`w < 340 || h < 120`) + optional adaptive contrast/luminance inversion for low-contrast dark-mode text!
2. **Engine B — `RapidOcrEngine` (PP-OCRv5 ONNX via Rust `ort`, Optional ~22 MB Pack)**:
   - Uses `ort` (ONNX Runtime) with automatic execution provider selection: **DirectML** (uses the host's NVIDIA RTX 3080 or any AMD/Intel GPU without CUDA DLL hell) → fallback **CPU (AVX2/OpenMP)**.
   - Persistent warmed `Session` held in Rust memory (`OnceLock` / `Mutex`) — warm inference takes **30–80 ms on RTX 3080** or **100–200 ms on CPU**.
   - Outputs polygon/bounding boxes + confidence scores for mixed Chinese/English, vertical text, tilted text, and stylized fonts.
3. **Engine C — `CloudOcrEngine` (Optional, Fixes Bug W1)**:
   - Baidu Cloud uses the **`accurate` endpoint** (returns `location` bounding boxes!) instead of `accurate_basic`, falling back to `accurate_basic` only for pure-text mode if user opts in to save quota.
   - Adds **OpenAI-compatible Vision LLM OCR** (Qwen-VL / GPT-4o-mini / local Ollama VLM) for math formulas, dense tables, and handwriting.
   - All API keys encrypted at rest via **Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`)** — never stored in plaintext JSON.

### 2.3 Structural Fixes to Table, Layout, History & Security

| Subsystem | Legacy Weakness | v2 Structural Upgrade |
| :--- | :--- | :--- |
| **Table Engine** | Hardcoded `rowSpan: 1`; no visual line detection; broken `removeRow`/`removeCol` span updates; `"截取表格 →"` unwired | Add **horizontal/vertical ruling-line projection** (fast grayscale Sobel/projection histogram on the cropped image) fused with word-box clustering; implement true **`rowSpan` inference** (vertical gap/empty-cell continuation heuristic); fix span intersection math in `TableEditor`; wire `"Convert to Table"` directly from any existing OCR result. |
| **Document Layout** | Unused `tableLinesIdx`/`tableBlock`; all-or-nothing table vs. text | Implement **hybrid region segmentation**: identify contiguous table row bands first, emit `{ kind: 'table' }` inline alongside `h1`–`h3`, `p`, `li-ul`, `li-ol`; upgrade multi-column reading order inspired by Umi-OCR's Gap-Tree algorithm. |
| **Storage & History** | Flat `history.json` rewritten on every capture; `v-show` stale list; no inspection/re-OCR | Migrate to embedded **SQLite (`rusqlite`, WAL mode)** storing `history` (with full OCR JSON, crop thumbnail, translation text, source coordinates) + `translation_cache`. Reactive Tauri event pushes instant updates to `HistoryList`; clicking any item opens full detail with **Re-OCR** and **Re-Translate**. |
| **Input Sources** | Live screenshot only | Support **Clipboard Image OCR (`Ctrl+V`)**, **Drag-and-Drop / File Open** (PNG/JPG/WebP/BMP), **Re-OCR** on current crop with engine/language switch, and **Batch Multi-Image Queue** (P2). |

---

## 3. Deep Dive: Can Translation Speed Be Improved? (YES — 5× to 30× Faster)

### 3.1 Root Cause Breakdown of `oxo-ocr`'s Slow Translation

In `oxo-ocr` v0.1.4, translating a single 800-character English screenshot in mainland China takes **1.5 s – 16 s** due to **6 compounding inefficiencies**:

1. **Sequential 10-second timeout wall**: `provider = 'auto'` always tries `google` first (`-TimeoutSec 10`), blocking 10 full seconds in CN before trying `bing` (which fails twice in a retry loop, burning 3–4 s) before reaching `mymemory`.
2. **PowerShell cold start per request AND per chunk**: Every `translate.ps1` invocation launches `powershell.exe` (~300–450 ms).
3. **Zero connection pooling**: Every invocation does fresh DNS + TCP + TLS 1.2 handshakes (~300–600 ms).
4. **Un-cached Bing HTML scraping**: Downloads the entire `bing.com/translator` HTML page to scrape `params_AbusePreventionHelper` on every call.
5. **Serial chunking (`for (const chunk of chunks)`)**: Splitting a 1,800-char text for MyMemory's 450-char limit runs 4 sequential PowerShell processes (`4 × 1.5 s = 6 s`).
6. **Weak RAM-only cache**: Keyed on `text.slice(0, 120)` + `length` (collision bug!) and wiped every restart.

### 3.2 Six-Lever Translation Acceleration Architecture

#### Lever 1: Persistent Native Rust `reqwest` HTTP/2 Client Pool (**Saves 500–900 ms/req**)
- Single shared `reqwest::Client` initialized at app startup with `pool_idle_timeout(90s)`, `http2_adaptive_window(true)`, `tcp_nodelay(true)`, `gzip/brotli`, and system proxy auto-detection (respects Windows Clash/v2ray/system proxy automatically!).
- **Pre-warm on capture start**: The moment the user presses `Alt+Q` / `Alt+O`, silently refresh the Edge auth JWT (if expiring within 60 s) and warm TLS connections in the background while the user drags the rectangle (~400–800 ms of "free" human drag time!).

#### Lever 2: Tier-0 Local Offline Neural MT (**`20 – 60 ms` Latency, 100% Private & Zero-Network**)
- Provide built-in support for a **Local Offline NMT Provider** with two effortless options:
  1. **MTranServer Protocol (`http://127.0.0.1:8989/translate`)**: First-class compatibility with `xxnuo/MTranServer` (CPU average **~50 ms**, <1 GB RAM, Chinese↔English specialized Marian/Bergamot models). Users can either connect to an existing instance OR click **"One-Click Enable Offline Translator"** to download & auto-manage the lightweight local sidecar.
  2. **Embedded ONNX / CTranslate2 Engine (P2)**: Direct Rust ONNX Runtime (`ort`) execution of INT8-quantized `opus-mt-en-zh` / `opus-mt-zh-en` (~45 MB per direction), running in **< 25 ms** on the host's RTX 3080 (DirectML) or **~45–70 ms** on CPU!

#### Lever 3: Fast Zero-Key Primary Engine — Microsoft Edge Translator with JWT Caching & Native Batching (**`150 – 350 ms` Total**)
- Replace `translate.ps1`'s broken Bing HTML scraper with the **Edge Translator JWT flow**:
  1. `GET https://edge.microsoft.com/translate/auth` → returns a compact JWT valid for ~10 minutes. Cache in Rust memory with parsed `exp` claim; proactively refresh in background 60 s before expiry (**0 ms auth overhead during translation!**).
  2. `POST https://api-edge.cognitive.microsofttranslator.com/translate?api-version=3.0&to=zh-Hans` with `Authorization: Bearer <jwt>` and **batch JSON array body**:
     ```json
     [
       { "Text": "Block 1 merged paragraph..." },
       { "Text": "Block 2 button label" },
       { "Text": "Block 3 status caption" }
     ]
     ```
- **Why this is huge for In-Region Translation**: Translating 15 separate text boxes inside a selected screenshot area takes **1 single HTTP/2 round-trip (`~180–320 ms`)** instead of 15 sequential calls!

#### Lever 4: Adaptive Health-Scored Hedged Racing Router (**Eliminates 10 s Timeouts Forever**)
- Each enabled provider maintains an EWMA (Exponentially Weighted Moving Average) latency score and circuit-breaker state (`Healthy` / `Degraded` / `Open` for 5 min on timeout/5xx).
- **Zero-wait cold start**: On startup (background async task, non-blocking), run a tiny 2-second probe (`"hi"`) across configured zero-key providers (`edge`, `google`, `local_nmt`) to rank the fastest reachable provider for the user's actual network environment (CN direct vs. proxy vs. overseas).
- **Hedged Racing (`tokio::select!`)**:
  - Dispatch request to Rank #1 provider immediately.
  - If Rank #1 has not responded within a dynamic hedge delay (`max(450 ms, 1.8 × p50_rtt)`), automatically fire Rank #2 in parallel without cancelling Rank #1.
  - First valid response wins immediately; losing future is dropped!
- **Per-provider timeouts**: Tight connect timeout (`1.5 s`) + response timeout (`4.5 s`), never `10–20 s`.

#### Lever 5: Bounded Concurrent Chunking + Delimiter Batching (**4× Faster Long Text**)
- For providers without native JSON array batching (Google `gtx`, MyMemory, DeepL), combine multiple short overlay blocks using safe sentinel markers (e.g., `⟦B0⟧ ... ⟦B1⟧`) up to provider payload limits, or execute overflow chunks concurrently via `futures::stream::iter(chunks).buffer_unordered(4)` — preserving exact output ordering while cutting 4-chunk latency from `4 × T` down to `~1.1 × T`.
- For **OpenAI-compatible / DeepSeek / Qwen / Ollama LLM providers**, stream SSE tokens (`text/event-stream`) directly to the frontend via Tauri Channel (`ipc::Channel<TranslateDelta>`) so the user sees text rendering within **~250–400 ms TTFT** instead of waiting 3–5 seconds for full completion.

#### Lever 6: BLAKE3 Content-Hash Persistent SQLite Cache (**`< 2 ms` Repeat Latency, Fixes Bug W5**)
- Compute full 256-bit hash: `key = blake3(provider_id || "\0" || from || "\0" || to || "\0" || normalized_text)`.
- **Zero collision risk** (completely fixes `oxo-ocr`'s 120-char prefix collision bug).
- Two-level lookup:
  1. L1 in-memory `LruCache` (500 entries, `< 0.1 ms`).
  2. L2 SQLite table `translation_cache` (up to 10,000 entries, 30-day TTL, `< 2 ms`).
- **Block-level cache granularity**: When translating 12 text blocks in a selected region, if 9 blocks are repeated UI chrome/labels already in cache, ONLY the 3 new blocks are sent over the network!

### 3.3 Provider Priority Matrix (Default `Auto` Mode)

```mermaid
flowchart TD
    Req["TranslateBatchRequest<br/>(blocks[], from, to)"] --> L1["L1 RAM LRU + L2 SQLite BLAKE3 Cache<br/>(< 2 ms per hit; filter out cached blocks)"]
    L1 -->|All hit| Done["Return Immediately (< 2 ms)"]
    L1 -->|Cache misses remain| LocalCheck{"Local Offline NMT<br/>Enabled & Healthy?"}
    LocalCheck -->|Yes| Local["Tier 0: Local NMT<br/>(MTranServer / ONNX Marian)<br/>~20–60 ms"]
    LocalCheck -->|No| Router["Health-Scored Hedged Router"]
    Router --> Primary["Rank #1 Provider<br/>(Default CN: Edge Cached JWT Batch / User Official API)<br/>~150–350 ms"]
    Router -.->|Hedge after 500 ms or error| Secondary["Rank #2 Provider<br/>(Google gtx / Tencent / DeepSeek / Bing)"]
    Primary --> Merge["Merge Cached + Fresh Results → Write Cache"]
    Secondary --> Merge
    Local --> Merge
    Merge --> Done
```

---

## 4. Summary of Quantified Gains

- **Capture + Crop**: `1,265 – 1,864 ms` → **`40 – 80 ms`** (**~20× faster**)
- **Local OCR**: `431 ms` → **`45 – 120 ms`** (**~4–9× faster**, plus higher accuracy via optional PP-OCRv5 GPU)
- **Translation (Online CN)**: `1,500 – 16,000 ms` → **`150 – 350 ms`** (**~5–45× faster**)
- **Translation (Offline Local NMT)**: Not supported → **`20 – 60 ms`** (**~25–100× faster**, 0 network)
- **Repeated UI/Document Phrases**: Re-fetched after restart → **`< 2 ms`** (BLAKE3 persistent cache)
