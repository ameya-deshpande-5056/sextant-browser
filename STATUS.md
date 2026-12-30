# Sextant Browser — STATUS

Last updated: 2026-12-30  
Branch: `main` (at `59fb4d2` prior to this doc cleanup; clean working tree; 57 commits ahead of `origin/main`, not pushed)  
Mission status: **NOT complete.** **M2 is `partial`** (do NOT start M3); M3–M10 remain open.

## What Works Now (`tested`)
- **M0–M1 (`done`):** `sextant-core`, `sextant-net-policy`, `sextant-ipc` (150k fuzz), `sextant-dom-gc` (Design A archived ref), `sextant-dom-arena` (Design B / ADR-0006, 0 `unsafe`, ASan/LSan + `debugmozjs` GC zeal), `sextant-js-engine` (QuickJS + SpiderMonkey, **6/6** contract tests), `sextant-wasm-bridge` (`wasmi 2.0.6` spike).
- **M2 (`partial`):**
  - `sextant-html` (`M2-01`, **9/9** `html_parser_tests`): `html5ever 0.40.1` → arena, `<template>`, foster parenting, streaming parser (`StreamingHtmlParser`), SVG/MathML/`xlink` namespaces.
  - `sextant-render` (`0 unsafe {}` blocks; 5 `unsafe fn` Stylo `TElement` impls with `/// # Safety`):
    - Stylo `0.26.0` full `TNode`/`TElement`/`Stylist` cascade (`M2-06`; custom selector/cascade deleted).
    - Parley `0.7.0` text shaping (pinned per [docs/adr/0007-parley-pin.md](docs/adr/0007-parley-pin.md)).
    - Custom layout (`M2-07`): block, flex, basic CSS Grid (`px`/`%`/`fr`/`auto`/`repeat()` capped at 128 + `gap`), inline + inline-block, relative/absolute/fixed positioning, floats + clear, tables (`colspan`/`rowspan`, `caption-side`, `colgroup`/`col`, `border-spacing`, RTL direction, anonymous table fixup, `td { width: 0 }` intrinsic floor), `background-clip`, `overflow` clipping (incl. single-axis `clip`), full CSS 2.1 `CollapsedEdge` border conflict resolution, exact `StrokeBorder` rects.
    - Safe `<img>` decoding (`crates/render/src/image.rs`): PNG/JPEG/WebP (`image 0.25.10`, `MIT OR Apache-2.0`) and SVG (`resvg 0.50.0`, `default-features = false`, `Apache-2.0 OR MIT`, `resources_dir = None`). Supports bounded `data:` URIs and canonicalized local paths inside `base_dir`; enforces `MAX_IMAGE_DIM = 4096`, `MAX_IMAGE_PIXELS = 16 MP`, `MAX_DOC_IMAGE_PIXELS = 64 MP`.
    - Token-driven browser chrome (`crates/render/src/ui_tokens.rs` + `chrome.rs` + `window.rs`): Light, Dark, and High-Contrast palettes (WCAG AA/AAA contrast tests), **multi-tab strip** (`run_window_with_tabs`, clickable tabs + `×` close-tab + `+` new-tab button + `Tab` cycling, single-line clipped labels), `←`/`→`/`↻` nav buttons (disabled glyphs dimmed with `text_disabled`; clicking `↻` or pressing `F5` reloads active tab), editable local-path address bar (`Ctrl+L`), `Ctrl+T`/`Ctrl+W` new/close tab, `Ctrl+R`/`F5` reload, `--theme` CLI flag, `F2` live theme toggle (ignores key repeat), hit-testing and hover/press/focus/disabled states wired to `winit` pointer events.
    - Experimental `https://` preview (`M2-05`, `crates/render/src/preview.rs`): TLS cert validation, native roots, redirect/size limits, chunked decode, `sextant-net-policy` pinned-IP protections (no JS, cookies, or forms). Milestone-order exception; returned to M2.
    - 8 real X11 screenshots in `docs/screenshots/`: `article.png`, `dashboard.png`, `table.png`, `layout-lab.png`, `chrome-article.png`, `chrome-article-dark.png`, `chrome-article-high-contrast.png`, `chrome-multitab.png`.
  - `sextant-browser`: `Browser::navigate_url_scene` wired to `sextant-render` with `base_dir = None` (**2/2** `pipeline_tests`, incl. local PNG blocking assertion). Legacy `Browser::navigate_url` (`sextant-layout`) kept intact for now.

## Verification
- `cargo fmt --all -- --check` → exit `0` (`59fb4d2`).
- `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo clippy -j 2 -p sextant-render -p sextant-browser --all-targets` → exit `0` (**0 warnings**).
- `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render` → **exit `0`**: `lib` **14/14** (`chrome::tests` 7/7, `image::tests` 5/5, `layout::tests` 1/1, `ui_tokens::tests` 1/1), `layout_features` **35/35**, `preview_tests` **5/5**, `screenshot_refs` **3/3**, `wpt_selected` **12/12**, `wpt_upstream` **34 pass / 0 fail / 4 skip** (`542a238f92a317d1c6bb0e4a172f8d75904b3435`).
- `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-browser` → **2/2 passed**.
- `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-html` → **9/9 passed**.
- `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 --workspace` → **exit `0`** across all 16 crates (`e8840f5`).

## Remaining M2 Gaps & Untested Items
- **Upstream WPT skips (4 of 38):** `color-mix-basic-001` (needs JS), `color-svg-visited` (needs SVG URL loader), `table-cell-width-0` (ref uses `flex: 1` and `width: fit-content`), and `background-clip-001` (diff `14.5%` vs `.xht` ref: `width: auto` tables in `layout.rs:2150-2185` fill containing block width instead of shrink-to-fit `100px`; direct 0-red pixel test passes in `layout_features`). `border-conflict-resolution.html` now **PASSES (`0/480000` diff)** against its pinned upstream ref!
- **Tables:** remaining complex anonymous table box fixup edge cases (mixing table-internal boxes with non-table siblings).
- **GPU:** GPU `vello`/`wgpu` surface deferred to M9 per [docs/adr/0008-rasterizer-backend.md](docs/adr/0008-rasterizer-backend.md) (keeps `vello_cpu` + `softbuffer` for M2 and permanent software fallback).
- **Legacy cleanup:** `sextant-layout` still backs `Browser::navigate_url` while `Browser::navigate_url_scene` uses `sextant-render`.
- **Untested:** `sextant-view` under Wayland; live mouse hover/click inside X11 window; live remote `https://` preview fetches; remote Windows/macOS CI.

## Handoff & UI Design Confirmation
- `HANDOFF.md` and `UI_DESIGN.md` are tracked in git and followed.
- Token-driven chrome foundation (`ui_tokens.rs` + `chrome.rs` + Light/Dark/High-Contrast themes + X11 screenshots) is implemented; interactive controls remain open.

## Next 3 Actions (stay in M2; do NOT start M3)
1. **Close remaining M2 layout/WPT gaps:** complex anonymous table fixup edge cases and vendoring the 3 missing upstream WPT `-ref.html` files.
2. **GPU & interactive chrome:** evaluate GPU `vello`/`wgpu` surface, add editable address bar input and clickable reload/tab actions, and verify Wayland / live X11 mouse events.
3. **Full workspace test + fresh-context review** on `main` before deciding whether to retire legacy `sextant-layout` or mark M2 complete.

## History
See [docs/HISTORY.md](docs/HISTORY.md) for failed approaches, resolved bugs, and naming/license checks.
