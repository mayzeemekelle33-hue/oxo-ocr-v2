# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

Designers, media viewers, gamers, and bilingual knowledge workers on Windows who frequently encounter English or Chinese text embedded inside live applications, artwork, videos, UI mockups, and games, and need instantaneous on-screen translation or clean text/table extraction without leaving their active window.

## Product Purpose

OXO OCR v2 is a lightweight, high-speed Windows desktop OCR and real-time in-region translation utility built with Tauri v2 (Rust + Vue 3 + TypeScript). Its primary job is eliminating friction between seeing foreign text on screen and reading or reusing it: drag-select any screen region to render translated text directly over the region in real time, or capture text, tables, and structured documents into a fast local workbench with history and favorites.

Success means near-instant capture-to-translation (< 600ms end-to-end with cached repeats < 5ms), unobstructed readability on live design/media/game surfaces, zero broken hotkeys or proxy/network failures, and effortless retrieval of saved screenshots and translations.

## Positioning

Unlike slow cloud-only OCR utilities or cluttered screen-translation overlays that obscure the underlying artwork or break behind local proxies, OXO OCR combines native in-memory Windows capture + WinRT OCR (~35–45ms), proxy-immune direct Chinese-English translation routing with BLAKE3 caching, a dedicated non-overlapping top control dock for live translation overlays, and local SQLite history with protected favorites and full-resolution screenshot recall—all packaged in a single ~6.5MB native Windows executable.

## Operating Context

- Desktop Windows (10/11), multi-monitor and mixed-DPI environments, often sitting on top of rich visual canvases (Figma, Photoshop, videos, games, documentation, IDEs).
- Primary workflows:
  1. **Live In-Region Graphic Translation (`Alt+Q`)**: Select a screen area -> instantly display translated blocks over the source artwork with frosted translucency, controlled from an independent top bar that never covers line 1. Supports peek-original (`Space` / hover eye), live region change watching, click-through (`Alt+Shift+P` unlock), pin-on-top, drag-to-detach, and `Esc` instant dismiss.
  2. **Screenshot OCR & Translation (`Alt+O`) / Paste (`Ctrl+V`) / Drag-Drop**: Extract text, inspect original screenshot in a lightbox, copy image (`CF_DIB`) or cleaned text, auto-translate EN↔ZH, and bookmark key captures.
  3. **Table & Hybrid Document Reconstruction (`Alt+B`)**: Reconstruct merged-cell tables (`rowspan`/`colspan`) and multi-block documents, edit inline, and export directly to `.xlsx`, `.docx`, `.csv`, `.md`, or HTML clipboard.
  4. **History & Collection Vault**: Retain up to 50 rolling records with original PNG snapshots while permanently protecting favorited records from rolling pruning and retention expiration.

## Capabilities and Constraints

- Confirmed working Tauri v2 Rust backend commands and IPC contract must remain intact (`start_capture_session`, `confirm_selection`, `overlay_*`, `history_*`, `save_config`, `secrets_*`, `re_ocr_crop`, `translate_text`, etc.).
- Existing SQLite database (`%APPDATA%\oxo-ocr-v2\oxo.db`) and config (`config.json`) must stay backward-compatible across theme migrations.
- No external font CDN dependency at runtime when offline: typography must degrade cleanly with crisp installed Windows/system UI & CJK stacks (plus optional local/clean geometric faces).
- Zero emoji/emoticon characters used as UI icons anywhere in the interface; every control icon must be an authored SVG vector glyph.
- Two flagship theme modes (Dark Flagship and Light Flagship), deeply calibrated for contrast and optical clarity.

## Brand Commitments

- Brand name: **OXO OCR** (desktop productivity & optical recognition utility).
- Binding user constraints from redesign brief:
  - Precision Optical Instrument aesthetic (ink-black / cool graphite dark flagship + crisp daylight optical light flagship, optical cyan-blue reticle accent, sharp 1px structural lines, tactile micro-crafted buttons).
  - Custom duotone geometric linework SVG icon set (`1.5px` stroke + subtle translucent accent fill) replacing every emoji/symbol icon.
  - Streamlined to 2 flagship themes (Dark Flagship + Light Flagship) with maximum craft depth rather than 4 diluted skins.
  - Optimized for design/media/game on-screen real-time graphic translation, prioritizing translucent harmony and zero content occlusion on the live overlay.

## Evidence on Hand

- Live Rust + Vue 3 codebase (`src/` and `src-tauri/`).
- Verified unit tests (`tests/frontend.test.ts` + `src-tauri` tests) and live benchmark (`src-tauri/tests/live_benchmark.rs`).
- Packaged Windows executable (`release/OXOOCR-v2.0.0-win-x64-portable.exe`).

## Product Principles

1. **Optical Precision over Decoration**: Every hairline, reticle marker, focus ring, and button bevel serves spatial orientation and immediate task clarity.
2. **Surface Harmony on Live Media**: The live translation overlay and selector HUD must feel native and luminous over artwork, video, and games—never heavy, opaque, or obstructing content.
3. **One Cohesive Icon Grammar**: Every action icon across Main Window, Result Panel, Table/Doc editors, History, Lightbox, Selector HUD, and Overlay Dock shares the same 1.5px duotone geometric vector vocabulary.
4. **Two Flagship Modes, Zero Compromise**: Dark Flagship and Light Flagship are each first-class, contrast-calibrated environments (WCAG AA 4.5:1+ for text and controls), not inverted afterthoughts.
5. **Fast Feedback, Quiet States**: Instant keyboard affordances, clear hover/active/disabled/selected states, and restrained 150–200ms state transitions that never slow down workflow.
