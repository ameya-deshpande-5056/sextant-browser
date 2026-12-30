# M2 Audit Report — `sextant-render`

Date: 2026-12-30  
Branch / Commit: `main` (after merging `feat/m2-rendering-window`)

## Summary
- **Milestone M1 (`M1-01`..`M1-10`)**: **Complete** (`SpiderMonkeyEngine` added to `sextant-js-engine`, passing `6/6` contract & isolated-world tests alongside `QuickJsEngine`).
- **Milestone M2 (`M2-01`..`M2-04`)**: **`partial`** — core vertical slice verified (`tested`), but Stylo `TNode`/`Stylist` cascade, inline formatting, positioning, floats, tables, upstream WPT subset, and live `sextant-view` screenshots remain incomplete. **Do NOT start M3** (except the one-time experimental `https://` preview in `sextant-view`).

## Delivered & Tested (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2"`)
- **`sextant-render`** (`crates/render`, pure safe Rust — **0 `unsafe` blocks**, **0 clippy warnings** on `--lib --bins`):
  - **Stylo (`stylo 0.26.0`, `MPL-2.0`)** stylesheet parsing (`Stylesheet::from_str`, `CssRule::Style`, `PropertyDeclarationBlock`, `Origin::UserAgent`/`Author`).
  - **Parley (`parley 0.7.0`, `Apache-2.0 OR MIT`)** text shaping & wrapping with system fonts (`fontique`). Pinned per [ADR-0007](../adr/0007-parley-pin.md) to avoid an `icu_normalizer` conflict with `mozjs_sys v153.9.0-1` (`~2.1.1` vs `^2.4.0`).
  - **Taffy (`taffy 0.17.0`, `MIT`)** block/flex box layout with Parley text measurement callback.
  - **Vello CPU (`vello_cpu 0.5.0`, `Apache-2.0 OR MIT`)** rasterizer producing premultiplied RGBA8 `Pixmap`s and PNG output.
  - **`winit 0.30.13` (`Apache-2.0`) + `softbuffer 0.4.8` (`MIT OR Apache-2.0`)** native window (`sextant-view` binary) rendering local HTML/CSS with resize, redraw, Escape/close handling, and `MAX_FRAMEBUFFER_DIM = 4096` safety cap.
- **Screenshot Reference Tests (`crates/render/tests/screenshot_refs.rs`)**: **3/3 passed (`tested`)**
  - `screenshot_flex_color_grid_matches_golden` (exact golden PNG + pixel spot checks)
  - `screenshot_box_model_cascade_matches_golden` (exact golden PNG + pixel spot checks)
  - `parley_text_renders_dark_glyph_pixels_inside_text_box` (verifies `DrawGlyphRun` + dark rasterized pixels)
- **Selected WPT Suite (`crates/render/tests/wpt_selected.rs`)**: **12/12 passed (`tested`)**
  - Selectors (tag/class/id, descendant/child combinators, comma list), cascade (specificity, source order, inline style, `!important` origin order), color formats (`#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, named) & inheritance, `display: none` & metadata elements, box model shorthand, flexbox row/column + `gap`, Stylo rule count, `<template>` isolation, and security regression (`#aé`, `rgba(..., NaN)`, `border: none`, `! IMPORTANT`).

## Independent Review (`93585cfe`) & Fixes Applied (`0adab79`)
- Fixed non-ASCII hex slicing panic in `parse_color` (`if !hex.is_ascii() { return None; }`).
- Fixed framebuffer size/stride mismatch & OOM risk in `window.rs` (`MAX_FRAMEBUFFER_DIM = 4096` applied to both `surface.resize` and `render_html_to_pixmap`).
- Fixed `rgba()` `NaN` alpha handling (`filter(|a| a.is_finite())`).
- Fixed CSS Cascade `!important` origin inversion (`UA !important > Author !important`) and case-insensitive `!important` parsing with optional whitespace.
- Fixed `border: none` / `border: 0` shorthand reset.

## Honest Gaps (Remaining Partial Subset)
- Stylo is currently used for **CSS parsing only**; selector matching, cascade, and inheritance are custom code in `crates/render/src/style.rs` (not Stylo's full `TNode`/`TElement`/`Stylist`).
- CPU-only `vello_cpu` presented via `softbuffer` (no GPU `vello`/`wgpu` surface yet).
- `DisplayMode::Inline` maps to `taffy::Display::Block`; no true inline formatting context, floats, tables, positioning, CSS Grid, `overflow` clipping, per-side border strokes, or images yet.
- `wpt_selected.rs` contains 12 hand-authored WPT-style Rust cases, not an external upstream WPT test harness.
- Desktop window `sextant-view` compiles cleanly (`tested`); interactive window display on Wayland/X11 was **not** run in this headless step (`untested`).
- Remote Windows/macOS CI remains `untested` (waiting on GitHub remote in `NEEDS_HUMAN.md`).
