---
name: OXO OCR v2
description: Precision Optical Instrument Console UI for desktop OCR and real-time in-region translation
colors:
  bg-dark: "#090c11"
  surface-dark: "#10151d"
  surface2-dark: "#161e2a"
  accent-dark: "#0284c7"
  reticle-dark: "#38bdf8"
  text-dark: "#edf2f7"
  bg-light: "#f2f5f9"
  surface-light: "#ffffff"
  surface2-light: "#e9eef5"
  accent-light: "#0369a1"
  text-light: "#0f172a"
typography:
  body:
    fontFamily: "Segoe UI, Microsoft YaHei UI, system-ui, -apple-system, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.45
  title:
    fontFamily: "Segoe UI, Microsoft YaHei UI, system-ui, -apple-system, sans-serif"
    fontSize: "13.5px"
    fontWeight: 700
    letterSpacing: "0.04em"
  label:
    fontFamily: "Segoe UI, Microsoft YaHei UI, system-ui, -apple-system, sans-serif"
    fontSize: "12px"
    fontWeight: 500
rounded:
  sm: "6px"
  md: "8px"
  lg: "10px"
  pill: "999px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "16px"
components:
  button-primary:
    backgroundColor: "{colors.accent-dark}"
    textColor: "#ffffff"
    rounded: "{rounded.md}"
    padding: "0 11px"
    height: "30px"
  button-secondary:
    backgroundColor: "{colors.surface2-dark}"
    textColor: "{colors.text-dark}"
    rounded: "{rounded.md}"
    padding: "0 11px"
    height: "30px"
  button-compact:
    backgroundColor: "{colors.surface2-dark}"
    textColor: "{colors.text-dark}"
    rounded: "7px"
    padding: "0 9px"
    height: "26px"
---

## Overview

**Creative North Star: "Optical Precision over Live Media"**

OXO OCR v2 follows a **Precision Optical Instrument Console** visual language tailored to high-frequency desktop OCR, bilingual text/table extraction, and unobstructed real-time translation over design canvases, video, and game UIs.

## Colors

- **Two Calibrated Flagship Modes**: Users toggle instantaneously between Dark Optical Slate (`#090c11` canvas, `#10151d` bay, `#38bdf8` cyan reticle highlights) and Light Lab Porcelain (`#f2f5f9` canvas, `#ffffff` plate, `#0369a1` high-contrast action ink). Legacy theme identifiers (`obsidian`, `aurora`, `titanium`, `frost`) migrate cleanly via `normalizeTheme`.
- **Contrast Floor**: Body labels maintain >= 4.5:1 contrast in both flagship modes, with white primary button labels reaching >= 5.9:1 on `#0369a1` in light mode.

## Typography

- System-native CJK + Latin stack (`"Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif`) for instant zero-network rendering in WebView2.
- `font-variant-numeric: tabular-nums` enforced on latencies (`ms`), zoom percentages, screenshot coordinates, pixel dimensions, and history counts.

## Layout

- **Main Workbench**: Compact 48px optical titlebar -> sharp 34px tab rail with active bottom reticle indicator -> full-height flex workspace.
- **Detached Top Overlay Dock**: A 34px translucent control strip sits in its own 40px physical header band strictly above the translation stage (`ov-stage`), eliminating first-line occlusion on narrow or short selections.

## Elevation & Depth

- Structural separation relies on 1px tinted hairlines (`rgba(148,173,206,0.16)` dark / `rgba(15,23,42,0.12)` light) and subtle machined button bevels (1px top inset specular highlight + grounded 1–2px shadow).

## Shapes

- Uniform tight optical geometry: `10px` panels/cards, `8px` standard controls, `7px` compact controls, `6px` status chips, and `2px` crisp crosshair frame inside the screenshot selector HUD.

## Components

- **Custom Duotone SVG Library (`OxoIcon.vue`)**: Every interactive action, tab, alert, toggle, and empty state uses a bespoke `20x20` SVG vector glyph (`1.5px` stroke, round caps/joins, 14%–24% translucent accent fill).
- **Consistent Control Tiers**: `.btn-primary` (primary CTA), `.btn` (machined secondary key), `.btn-sm` (panel/toolbar utility), `.btn-icon` (square icon trigger with `aria-label`), `.btn-group` (segmented copy/table controls), and `.ov-btn` (overlay dock control).

## Do's and Don'ts

- **Do** use `<OxoIcon>` vector glyphs for all actions and status icons across main workbench, selector HUD, and floating overlay.
- **Do** preserve keyboard focus rings (`:focus-visible`), `tabular-nums`, and `prefers-reduced-motion` support.
- **Don't** place emoji, Unicode arrows, or raw font symbols inside buttons or tabs.
- **Don't** overlap translated text with hover control bars inside `.ov-stage`.
