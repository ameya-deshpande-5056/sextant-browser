# Sextant Browser — STATUS

Last updated: 2026-12-30  
Branch: `feat/m2-stylo-layout-upstream-wpt` (feature commits `7063cd9`, `03ff185`, `e67b4a5`, `1edc1c7`, `de81e43`, `c9b2361`, `c8d9d13`, `3b1f8cd`, `0cada41`, on top of `main` at `4e6895b`)  
Mission status: **NOT complete.** **M2 is `partial`** (do NOT start M3); M3–M10 remain open.

## Current Task
- **Current state:** M2 depth work is implemented and tested on `feat/m2-stylo-layout-upstream-wpt` at code commit `0cada41`; M2 remains `partial` because advanced table/layout/rendering gaps and browser chrome remain. Do not start M3.
- **Table column groups and separate-mode row/group borders (`done`, `tested`):** `<colgroup>` and `<col>` now map to `DisplayMode::TableColumnGroup`/`TableColumn`; column widths (divided across `span` columns) size table columns, and in `border-collapse: collapse` column/column-group left/right borders take part in outer and shared vertical border conflict resolution with lower priority than rows/cells (widest wins, cells win ties). In `border-collapse: separate`, row and row-group borders and row-group padding are ignored per CSS 2.1. `layout_features` **20/20 passed** (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render --test layout_features`, commit `0cada41`).
- **Anonymous table box fixup (`done`, `tested`):** bare `display: table-cell` and `display: table-row` boxes in normal flow are grouped into anonymous table/row boxes with real cell geometry. Consecutive bare cells form one anonymous row; direct cells inside a table or row-group also form anonymous rows; a bare row wraps its cells in an anonymous table row/table. Anonymous tables respect `border-collapse: collapse` (collapsed outer border widths/colors in the table box, cells offset inside) and `separate` sizing, paint cell borders/backgrounds, and push following blocks below the whole anonymous table. `layout_features` **20/20 passed** (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render --test layout_features`, commit `3b1f8cd`).
- **Row/row-group collapsed borders and padding (`done`, `tested`):** under `border-collapse: collapse`, table, row-group, row, and cell borders all participate at outer and shared edges; the widest border wins (cell wins ties), is included in the table box, and is painted once at the resolved position. Row-group padding under collapsed borders insets its rows/cells horizontally and adds top/bottom space, with the row-group box and table height including that padding. `layout_features` **20/20 passed** (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render --test layout_features`, commit `3b1f8cd`).
- **Table captions with `caption-side` (`done`, `tested`):** `ComputedStyle.caption_side` exposes parsed Stylo `caption-side`. Captioned tables lay out as a wrapper: top captions sit above the grid border box, bottom captions sit below the grid border box, the table used height includes caption blocks, and following blocks are pushed down. `layout_features` **20/20 passed** (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render --test layout_features`, commit `3b1f8cd`).
- **Collapsed table borders (`done`, `tested`):** `ComputedStyle.border_collapse` exposes Stylo's parsed `border-collapse`. For `border-collapse: collapse`, layout resolves outer table/cell borders (larger width wins, cell wins a tie), includes collapsed outer widths in the table used box, lays cells without doubled borders, and paints shared inner border strips between adjacent columns and rows. `border-collapse: separate` keeps the existing path. `layout_features` currently **20/20 passed** (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render --test layout_features`, commit `3b1f8cd`).
- **M2-06 — Stylo `TNode`/`TElement`/`Stylist` cascade (`done`, `tested`):** `crates/render/src/style.rs` now implements Stylo's `TNode`, `TElement`, `TDocument`, `TShadowRoot`, `NodeInfo`, selector matching, `Stylist`, `StyleResolverForElement`, inline style parsing, UA/author origins, and `!important` over `sextant_html::ParsedDocument`. The custom selector parser and cascade (`ParsedRule`, `SimpleSelector`, `SelectorChain`, `parse_selector_list`, `apply_declaration`) were deleted; code search finds 0 matches. Zero `unsafe` blocks (Stylo trait methods are declared with `// SAFETY:` comments only).
- **M2-07 — Layout features (`done`, `tested`):** custom layout engine in `crates/render/src/layout.rs` (Taffy dependency still present in crate for style conversion/enum types, but scene layout is custom) supports block flow, flexbox row/column + gap, inline formatting with Parley word wrapping and inline-block boxes, relative/absolute/fixed positioning, left/right floats with `clear: left|right|both`, and simple tables (`table`/`tbody`/`tr`/`td`/`th`, equal/explicit column widths, row height stretch, `colspan`/`rowspan` grid placement, top/bottom captions outside table borders, and `border-collapse: collapse` cell/table borders). Also implements sibling vertical margin collapsing (whitespace-only inline text does not interrupt collapse), anonymous table-cell flow fallback for tables with inline children, anonymous table/row fixup for bare `table-cell` and `table-row` boxes (separate and collapsed sizing), row-group/row/cell collapsed-border conflict resolution and row-group padding under collapsed borders, and per-side border widths/colors (`SceneItem::BorderSides`, uniform borders still via `StrokeBorder` so goldens stay byte-identical). `layout_features` currently **20/20 passed** (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render --test layout_features`, commit `3b1f8cd`).
- **M2-08 — Upstream WPT + real screenshots (`done`, `tested`):**
  - Pinned real upstream WPT subset copied from `web-platform-tests/wpt` commit `542a238f92a317d1c6bb0e4a172f8d75904b3435` under `crates/render/tests/wpt_upstream/` with `manifest.tsv`, `PINNED_COMMIT`, and BSD-3-Clause attribution. Harness: `crates/render/tests/wpt_upstream.rs`; command `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render --test wpt_upstream -- --nocapture`. Result at `3b1f8cd`: **pass=16, fail=0, skip=4, total=20**. `hex-003` and `whitespace-001` now pass (both diff counts below tolerance; `whitespace-001` 0 differing pixels). Skips: `color-mix-basic-001` (needs JS), `color-svg-visited` (needs SVG image URL), `table-cell-width-0` (needs table intrinsic widths with collapsed borders) and `row-group-margin-border-padding` (needs direction:rtl and separate-mode row-group semantics). Harness tolerance: channel delta ≤16, ≤0.5% differing pixels (mirrors a small WPT fuzzy allowance; documented in test).
  - Real `sextant-view` screenshots captured on **X11** (`DISPLAY=:0`) from the compiled binary using `xdotool search --onlyvisible --pid`, `xwd -id`, and `ffmpeg` conversion: `docs/screenshots/article.png`, `dashboard.png`, `table.png`, `layout-lab.png` (960×640 each), with source pages in `examples/pages/`. Build: `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo build -j 2 -p sextant-render --bin sextant-view` (exit 0).
- **M2-05 — Experimental HTTPS preview (one-time exception, still `experimental`, `tested`):** `crates/render/src/preview.rs` + `sextant-view https://...` (rustls cert validation, native roots, redirect/size limits, chunked decoding, `sextant-net-policy` pinned-IP private-address protections; no JS, cookies, or forms). `preview_tests` **5/5 passed**; live remote TLS fetch remains `untested` offline. Returned to M2.

## Verification (this branch, commit `0cada41`)
- `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render` → exit 0:
  - `layout_features`: 20/20 passed
  - `preview_tests`: 5/5 passed
  - `screenshot_refs`: 3/3 passed (golden PNGs unchanged; `parley_text` glyph pixels)
  - `wpt_selected`: 1 test running 12/12 cases passed
  - `wpt_upstream`: 1 test, pinned upstream WPT subset **16 pass / 0 fail / 4 skip**
- `cargo fmt --all -- --check` → exit 0.
- `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo clippy -j 2 -p sextant-render --all-targets` → exit 0, **0 warnings** across all targets; pre-existing test-target `unwrap_used` warnings were fixed by replacing test `.unwrap()` calls with `.expect(...)` (no assertions weakened). The pre-existing rustls `default_provider` deprecation is explicitly allowed in `preview.rs`.
- Fresh warning check: see final docs commit note; do not start M3 while M2 is partial.

## What Works Now (`tested`)
- **M0–M1 complete:** `sextant-core`, `sextant-net-policy`, `sextant-ipc` (150k fuzz), `sextant-dom-gc` (archived ref), `sextant-dom-arena` (Design B, 0 `unsafe`; SpiderMonkey/QuickJS/ASan+LSan), `sextant-js-engine` (QuickJS + SpiderMonkey, 6/6 contract tests), `sextant-wasm-bridge` spike.
- **M2 (`partial`):**
  - `sextant-render` (`0 unsafe`): Stylo full `TNode`/`Stylist` cascade, Parley text shaping, custom block/flex/inline/position/float/table layout, Vello CPU rasterization, `winit` window (`sextant-view`), golden refs 3/3, selected WPT 12/12, layout features 20/20, pinned upstream WPT subset 16 pass / 0 fail / 4 skip, X11 screenshots saved.
  - `sextant-html`: `html5ever 0.40.1` → arena, foster parenting, `<template>`.

## Remaining M2 Gaps (why M2 is still `partial`)
- Upstream WPT subset has 0 failures and 4 skips (JS testharness, SVG image, collapsed table borders/direction).
- Tables lack RTL row-group semantics and remaining anonymous table box fixup edge cases (mixing table-internal boxes with non-table siblings, missing row-groups; `colspan`/`rowspan`, top/bottom captions outside borders, table/row-group/row/cell/column-group `border-collapse` conflict resolution, row-group padding under collapse, column widths, separate-mode border/padding rules, and bare row/cell fixup are supported).
- No CSS Grid, images, overflow clipping, GPU `vello`/`wgpu` surface, or browser chrome/UI design system implementation yet; per-side border strokes are now implemented.
- `sextant-layout` legacy crate and `sextant-browser` integration not unified; `sextant-view` Wayland path untested; remote HTTPS preview live fetch untested; remote CI untested.

## Handoff & UI Design Confirmation
- `HANDOFF.md` and `UI_DESIGN.md` are tracked in git (`git ls-files HANDOFF.md UI_DESIGN.md` lists both).
- `HANDOFF.md` rules are followed: status recorded before/with work, `STATUS.md`/`BACKLOG.md`/`docs/audits/M2-AUDIT.md` updated, `docs/adr/0007-parley-pin.md` present, claims labeled `tested`/`untested`/`failed`, low-RAM `-j 2` commands used, feature branch commits.
- `UI_DESIGN.md` is the browser chrome/UX brief. M2 renders only the page viewport in `sextant-view`; no browser chrome, tokens, or themes have been built yet, so UI design work has not started. This is recorded honestly as a remaining M2/UI gap, not claimed as implemented.

## Known Failures & Untested Items
- **Failed:** none in the current pinned upstream WPT subset at `3b1f8cd` (4 tests remain skipped as listed above).
- **Untested:** `sextant-view` under Wayland; live remote `https://` preview fetch; remote Windows/macOS CI; real browser chrome/UI (not built).
- **Tooling note:** Always use `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2"` (no swap).
- **Known non-blocking warning:** `rustls::crypto::ring::default_provider` is deprecated upstream; explicitly allowed in `preview.rs`.

## Next 3 Actions
1. Fill remaining M2 gaps: advanced tables (RTL row-group semantics), CSS Grid, images, overflow clipping; keep M2 `partial` until the audit gaps close.
2. Expand the pinned WPT subset or close the 4 skipped cases where feasible (RTL/row-group rules and table intrinsic widths with collapsed borders), and refresh dashboard screenshot text if counts change.
3. Before any merge to `main`, run a fresh-context reviewer and full workspace checks; do NOT start M3 until M2 is complete.

## History
See [docs/HISTORY.md](docs/HISTORY.md) for failed approaches, resolved bugs, and naming/license checks.
