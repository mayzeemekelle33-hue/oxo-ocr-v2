---
version: 1
slug: "src-windows-mainwindow-vue"
primary_target: "src/windows/MainWindow.vue"
related_targets: ["src/windows/RegionOverlayWindow.vue","src/windows/SelectorWindow.vue","src/styles/app.css"]
---

# Surface Brief: OXO OCR Desktop Suite

- **Scope**: Main Workbench (`MainWindow`, `ResultPanel`, `TableEditor`, `DocPreview`, `HistoryList`, `SettingsPanel`, `PhotoLightbox`), Live Region Translation Overlay (`RegionOverlayWindow`), and Multi-Monitor Optical Selector (`SelectorWindow`).
- **Visitor Mode**: Operate (desktop precision OCR & live graphic/media/game translation utility).
- **Audience & Job**: Designers, media viewers, gamers, and bilingual power users needing unobstructed real-time on-screen translation and rapid text/table/history workflows.
- **Constraints**: Preserve all Tauri v2 Rust IPC contracts, backward-compatible `config.json` & SQLite `oxo.db`, offline-ready system/Segoe/YaHei typography, zero emojis/Unicode icons, WCAG AA 4.5:1+ contrast across both themes, and non-overlapping top control dock on the live translation overlay.

## Direction contract

- **THESIS**: An optical-precision screen translation instrument where every frame, reticle, and duotone geometric icon aligns like a calibrated rangefinder—never obscuring live artwork, video, or game UI. Refuses generic gradient-card SaaS kits and emoji button toolbars.
- **OWN-WORLD**: Two deeply calibrated flagship surfaces—Dark Flagship (`#090C11` ink canvas, `#10151D` instrument bay, `#171E29` control deck, `#38BDF8` optical cyan reticle, `#0369A1` high-contrast action ink) and Light Flagship (`#F3F6FA` lab porcelain, `#FFFFFF` optical plate, `#EBF0F6` recessed well, `#0369A1` calibrated blue-cyan)—unified by razor-crisp 1px hairlines, recessed/machined button states, tabular measurements, and a bespoke 1.5px duotone geometric SVG icon system (`OxoIcon.vue`).
- **STORY**: User sees foreign text on design/media/game canvas, invokes capture (`Alt+Q` / `Alt+O`) or clicks the primary reticle button, verifies crisp translated frosted-glass blocks directly beneath a quiet floating top dock, or switches seamlessly between text, table, document, history/favorites, and settings with zero visual friction.
- **FIRST VIEWPORT**: Compact 48px optical header with custom SVG brand reticle mark, tactile segmented action cluster (primary In-Place Translate CTA + Capture, Table, Paste, Open), clean 2-state Dark/Light toggle pill, and custom SVG window controls; streamlined navigation bar with crisp active reticle indicator and tabular shortcut chips; split 50/50 Source/Translation workspace with integrated thumbnail/original-photo/favorite bar.
- **FORM**: Precision Optical Instrument Console (`seed: none (pinned)` — user explicitly selected Precision Optical Instrument Console, Precision Duotone Geometric 1.5px SVG icons, 2 Flagship Dark/Light themes, and Real-time Design/Media/Game Screen Translation focus).
- **FINISH**: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
