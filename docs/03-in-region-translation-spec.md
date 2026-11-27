# 03. Feature Specification: Direct In-Region Chinese-English Translation Overlay

> **User Requirement:** *"Added feature: Chinese-English translation can be displayed directly in the selected area."*

---

## 1. Product Vision & User Flow

Instead of forcing users to switch focus to a separate main window and mentally map lines back to the screen, **In-Region Translation (`原地翻译`)** renders Chinese↔English translations **directly on top of the selected screen area**, preserving spatial alignment, background appearance, and visual continuity.

### 1.1 Entry Points
1. **Dedicated Instant Hotkey (`Alt+Q` — Quick In-Region Translate)**:
   - Press `Alt+Q` → fullscreen frozen capture overlay appears in `< 60 ms`.
   - Drag selection box over target region → **on mouse-up (zero extra clicks!)**, the dimming mask disappears, and a frameless, always-on-top **Region Overlay Window** spawns at the exact physical screen coordinates of the selection.
   - Subtle skeleton shimmer runs for `~150–400 ms` (online) or `~80–180 ms` (local NMT), then translated text smoothly fades in directly inside the selected box.
2. **Unified Capture Toolbar (`Alt+O` Standard Capture)**:
   - Selection toolbar provides 4 direct actions: `[原地翻译 / In-Place]` · `[文字 / Text]` · `[表格 / Table]` · `[贴图 / Pin]` (plus keyboard shortcuts `Q` / `Enter` / `B` / `P` while a selection is active).

---

## 2. Three Visual Rendering Modes (Instant Switch)

A minimal floating pill toolbar appears above (or below if near top screen edge) the selected area on hover and auto-hides when the mouse moves away:

| Mode | Visual Behavior | Best Use Case |
| :--- | :--- | :--- |
| **1. Smart In-Place Replacement (`沉浸原地覆盖`, Default)** | Samples each text block's background color, masks the source text cleanly, and typesets translated Chinese/English text in place with auto-fitted font size & contrast-guaranteed text color. | Reading foreign software UI, PDFs, web pages, documentation, slides, games. |
| **2. Bilingual Frosted Card (`双语对照浮层`)** | Renders a compact glassmorphic card inside/anchored to the selected region with paired Original + Translation lines, full text selection, and quick copy. | Studying technical phrasing, code errors, or dense paragraphs where seeing both languages matters. |
| **3. Hold-to-Compare / Peek (`按住对比原文`)** | Holding `Space` (or hovering the eye icon `👁`) smoothly transitions overlay opacity to `0` to reveal the original pixels underneath; releasing restores the translation immediately. | Verifying numbers, variable names, or subtle translation nuances. |

---

## 3. Core Technical Pipeline

```mermaid
flowchart LR
    A["In-Memory Crop<br/>(RgbaImage + Monitor DPI)"] --> B["OCR Engine<br/>(WinRT / PP-OCRv5)<br/>→ lines[] & words[]"]
    B --> C["Spatial Block Merger<br/>(Paragraph vs. UI Label Clustering)"]
    C --> D["Color & Style Sampler<br/>(Perimeter BG / FG Luminance)"]
    C --> E["Batch Translator<br/>(1 HTTP/2 Call or Local NMT<br/>+ BLAKE3 Block Cache)"]
    D --> F["Adaptive Typography Fitter<br/>(CJK↔EN Binary-Search Font Fit)"]
    E --> F
    F --> G["Native Transparent Overlay Window<br/>(Per-Monitor DPI v2 + Click-Through + Pin)"]
```

### 3.1 Step 1 — Spatial Text-Block / Paragraph Merger (Critical for Translation Quality)

**Why raw OCR lines cannot be translated 1-to-1:**  
OCR engines return line-by-line bounding boxes. A 3-line English sentence split by column width (`"Click the button below to"` / `"confirm your account"` / `"settings."`) produces broken grammar if each line is translated independently — especially between SVO English and topic-prominent Chinese! Conversely, two UI buttons sitting side-by-side (`[Cancel]` `[Confirm]`) must **NOT** be merged.

**Rust Clustering Algorithm (`src-tauri/src/overlay/block_merger.rs`):**
1. **Normalize & Sort**: Sort OCR lines top-to-bottom (`y`), left-to-right (`x`). Compute median line height `H_med`.
2. **Horizontal Split Check (Multi-Column / Buttons / Tables)**:
   - Within a line, if two adjacent words have horizontal gap `> 1.8 × H_med`, split into separate micro-segments so table cells and side-by-side buttons stay isolated.
3. **Vertical Paragraph Merge Predicate** — Merge line `B` into active block `A` iff **all** hold:
   - **Vertical proximity**: `0 <= B.y - (A.y + A.h) <= 0.70 × H_med` (tight line spacing, not paragraph break).
   - **Font scale similarity**: `0.75 <= B.h / A.avg_h <= 1.35` (keeps headings separate from body prose).
   - **Horizontal alignment / overlap**: Either left edges align (`|B.x - A.x| <= 1.5 × H_med`), centers align, or horizontal IoU overlap `>= 0.35`.
   - **Background continuity**: Sampled perimeter background color distance `ΔRGB < 32` (prevents merging a dark sidebar label with a light content paragraph).
   - **No hard list/heading break**: `B.text` does not start with a bullet/numbered list marker (`•`, `1.`, `-`).
4. **Smart Text Join**:
   - Join CJK–CJK lines without space; strip English trailing hyphenation (`word-\nwrap` → `wordwrap`); insert single space for Latin–Latin joins.
5. **Output**: `Vec<OverlayBlock>` where each block has:
   - `id`, `union_bbox: { x, y, w, h }` (crop-local device px), `merged_text`, `orig_line_count`, `avg_line_height`, `detected_lang` (`zh` | `en`).

### 3.2 Step 2 — Fast Background / Foreground Sampling (`< 5 ms`, Zero Heavy Models)

For each `OverlayBlock` on the in-memory `RgbaImage`:
1. **Perimeter Ring Sampling**: Sample pixels in a 2–3 px band immediately outside `union_bbox` (clamped to crop bounds), plus sparse interior border pixels.
2. **Dominant Background Color (`bg_color`)**: Compute median (or 2-cluster luminance split) of ring pixels → robust against stray borders/icons. Also measure color variance `σ_bg`:
   - **Low variance (`σ_bg < 18`) — Solid / Flat UI / Docs / PDFs (90% of desktop usage)**: Fill block with opaque `bg_color` + 3 px subtle border-radius & 1 px soft feather. Looks native and seamless!
   - **High variance (`σ_bg >= 18`) — Photos / Gradients / Games**: Render a semi-transparent frosted card (`rgba(bg_r, bg_g, bg_b, 0.86)` with `backdrop-filter: blur(6px)` and subtle shadow) so text remains crisp without ugly solid patches.
3. **Foreground Text Color (`fg_color`) & WCAG Contrast Guard**:
   - Sample interior pixels farthest in luminance from `bg_color` to detect original text polarity (dark-on-light vs. light-on-dark, e.g., VS Code dark theme).
   - Compute WCAG 2.1 contrast ratio against `bg_color`. If `< 4.5`, clamp `fg_color` toward high-contrast `#111827` (light bg) or `#F8FAFC` (dark bg).

### 3.3 Step 3 — Language Direction & Single-RTT Batch Translation

- **Auto Bidirectional Chinese↔English (`direction = "auto"`)**:
  - Detect language **per block** (not only whole-region!), so a mixed region containing an English UI panel + Chinese notes translates each block accurately toward the user's target rule (or lock whole region to dominant language with a 1-click `[中⇄英]` toggle on the overlay toolbar).
  - Skip pure numbers / symbols / punctuation-only blocks (`/^[\d\s.,:%$¥€+-/]+$/`) — keep them untouched so numeric tables and prices never get mangled!
- **Batch Dispatch**:
  - Check L1/L2 BLAKE3 cache per block first (`< 2 ms` for hits).
  - Send all cache-miss blocks in **one single batch request** (Edge JSON array / Local MTranServer / delimiter-batched provider).
  - Emit `overlay:block-translated` events progressively so blocks render as soon as available.

### 3.4 Step 4 — Adaptive CJK↔EN Typography & Auto-Fit Engine

English and Chinese have asymmetric visual density:
- **EN → ZH**: Translated text typically occupies **30–45% less area** → plenty of room; cap font size at `min(orig_line_height * 0.92, 24px)` so Chinese text looks clean and proportional rather than oversized.
- **ZH → EN**: Translated text typically expands by **40–85% in width** → naive fixed-font rendering clips or overflows!

**Auto-Fit Algorithm (Frontend Canvas / DOM Measurement):**
1. Start with `maxFont = clamp(origLineHeight * 0.90, 11, 36)` and `minFont = 10`.
2. **Binary search** `fontSize ∈ [minFont, maxFont]` (5 iterations, `< 0.5 ms` per block) using `CanvasRenderingContext2D.measureText` (with CJK character-wrap + Latin word-wrap) to find the largest font whose wrapped height fits within `block.h * 1.08`.
3. **Overflow Strategy (when even `10px` exceeds `block.h`)**:
   - Check vertical clearance to the nearest block below (`freeBelow`).
   - Allow **elastic box expansion** downward up to `min(neededHeight, block.h + freeBelow - 4)` with a subtle elevated border.
   - If still overflowing (extreme ZH→EN compression in a tiny button), clamp lines with ellipsis + expand cleanly on mouse hover (`title` / popover card) so zero text is ever lost.

---

## 4. Windows Native Overlay Window Architecture

### 4.1 Per-Monitor DPI v2 Coordinate Precision
To guarantee pixel-exact alignment across mixed-DPI multi-monitor setups (e.g., Monitor 1 at 150% 4K + Monitor 2 at 100% 1080p with negative virtual coordinates):
- All capture snapshots, selection coordinates, and OCR bounding boxes are tracked in **Win32 physical device pixels** `(phys_x, phys_y, phys_w, phys_h)` anchored to the virtual screen origin `(vx, vy)`.
- When spawning `overlay-{id}` in Tauri v2, pass exact `PhysicalPosition(phys_x, phys_y)` and `PhysicalSize(phys_w, phys_h)`.
- Inside the overlay webview, divide block coordinates by `window.devicePixelRatio` (or scale via `overlayCssWidth / cropPhysWidth`) so every text box aligns to sub-pixel precision regardless of OS scaling!

### 4.2 Native Win32 Window Capabilities (`windows-rs`)

| Feature | Win32 API / Tauri Config | Behavior |
| :--- | :--- | :--- |
| **Frameless Transparent Always-On-Top** | `decorations: false`, `transparent: true`, `always_on_top: true`, `skip_taskbar: true`, `shadow: false` | Renders only the selected region cleanly with no titlebar or taskbar clutter. |
| **Click-Through Mode (`鼠标穿透`)** | `window.set_ignore_cursor_events(true)` (`WS_EX_TRANSPARENT`) | Mouse clicks & scrolls pass straight through the translated overlay to the underlying app/game/PDF. Hotkey or tray/mini-handle restores interaction. |
| **Capture Exclusion (`WDA_EXCLUDEFROMCAPTURE`)** | `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` (Windows 10 2004+ / Win11) | Underlying screen can be re-captured **without hiding or flickering the overlay** — unlocks Live Watch Mode and clean re-translation! |
| **Multi-Pin Support (`多区域贴图`)** | Independent window labels `overlay-{nanoid}` (up to 8 concurrent) | Users can translate and pin multiple screen regions simultaneously, drag them by the border, adjust opacity (`mouse wheel`), or close individually (`Esc` / double-click / `✕`). |

### 4.3 Live Region Watch Mode (P1/P2 Extension Enabled by Architecture)
Because the overlay uses `WDA_EXCLUDEFROMCAPTURE`, clicking the **`🔄 实时追踪 (Watch)`** toggle on an overlay toolbar runs a lightweight background loop (every `400 ms`):
1. Capture only that small `(phys_x, phys_y, phys_w, phys_h)` rectangle (`< 3 ms`, own overlay automatically invisible to capture!).
2. Compute a 64-bit perceptual hash / pixel diff against the previous frame (`< 0.5 ms`).
3. If changed (e.g., video subtitle changed, dialog advanced, webpage scrolled), automatically re-run OCR + batch translation and smoothly update the in-region text!

---

## 5. Overlay Mini-Toolbar Controls

Hovering over the translated region reveals a compact floating control bar (`height: 28px`, auto-hiding):
- **`原地 / 双语`** — Toggle Smart In-Place vs. Bilingual Card mode.
- **`👁 原文`** — Hold (or `Space`) to peek at original pixels underneath.
- **`中⇄英`** — Flip translation direction immediately.
- **`📋 复制`** — Dropdown/click: Copy Translation / Copy Original / Copy Bilingual.
- **`📌 固定`** — Keep pinned even when starting another capture.
- **`👻 穿透`** — Toggle click-through mode (`Alt+Shift+P` to unlock).
- **`↗ 主窗`** — Send crop + OCR + translation to Main Window (for editing, Table mode, or Word export).
- **`✕`** (`Esc`) — Close this region overlay.
