# M2 Audit Report — `sextant-render`

Date: 2026-12-30  
Branch / Commit: `main` at `59fb4d2` (prior to this doc cleanup; 57 commits ahead of `origin/main`, not pushed)  
Overall M2 status: **`partial`** — do **NOT** start M3.

## Summary
- **Milestone M1 (`M1-01`..`M1-10`)**: **Complete** (`SpiderMonkeyEngine` + QuickJS contract tests 6/6).
- **Milestone M2**: **`partial`**. Stylo `TNode`/`TElement`/`Stylist` cascade (M2-06), inline/position/float/table layout (M2-07), `background-clip`, `overflow` clipping (incl. single-axis `clip`), basic CSS Grid, safe **PNG/JPEG/WebP/SVG `<img>`** (`image 0.25.10` + `resvg 0.50.0`, `resources_dir = None`, bounded local `base_dir` + dimension/alloc guards), full CSS 2.1 `CollapsedEdge` table borders, `td { width: 0 }` intrinsic floor, `sextant-browser::navigate_url_scene`, token-driven Light/Dark/High-Contrast browser chrome (`ui_tokens.rs` + `chrome.rs` + `F2`/`--theme` switching), pinned upstream WPT subset, and 8 real X11 `sextant-view` screenshots (M2-08) are implemented and `tested`. Remaining gaps (GPU `vello`/`wgpu` surface, interactive chrome controls, remaining table fixup edge cases, 5 skipped upstream WPT cases lacking vendored refs/JS) keep M2 partial.

## Delivered & Tested (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2"`, `main` at `59fb4d2`)
- **M2-06 Stylo embed (`tested`):**
  - `crates/render/src/style.rs` implements Stylo `TNode`/`TNode::ConcreteDocument`/`TShadowRoot`/`NodeInfo`, `selectors::Element` and `TElement` over `sextant_html::ParsedDocument`; handles are pointer-sized (`ElementW`/`NodeW`/`DocumentW`) so Stylo's style-sharing cache size assertion holds.
  - Uses Stylo `Stylesheet::from_str`, `Stylist`, `Device`, `StyleResolverForElement::resolve_primary_style`, inline `parse_style_attribute`, UA + author origins, `!important`, inheritance.
  - Custom selector parser/cascade code was deleted (0 matches for `parse_selector_list`, `SimpleSelector`, `SelectorChain`, `ParsedRule`, `apply_declaration`).
  - Extends `ComputedStyle`/`DisplayMode` with position, float, clear, insets, table display modes, per-side border widths, and flex direction.
  - Added `euclid`, `selectors 0.44.0`, `stylo_atoms 0.26.0`, `stylo_dom 0.26.0`, `app_units`, `html5ever` dependencies in `crates/render/Cargo.toml`.
- **M2-07 Layout features (`tested`, `layout_features` 35/35 passed):**
  - `crates/render/src/layout.rs` custom layout engine: block flow, flex row/column with gaps, inline formatting with Parley word wrapping and inline-block boxes, relative/absolute/fixed positioning, left/right floats with `clear`, simple tables with stretched cells.
  - `crates/render/tests/layout_features.rs`: inline wrap + inline-block, relative/absolute/fixed, float wrap + clear, table rows/cells + row-height stretch, table `colspan`/`rowspan` grid placement, top/bottom captions outside table borders with `caption-side`, `border-collapse: collapse` shared cell/table borders, adjacent sibling margin collapse, table with inline children anonymous-cell flow, per-side border width/color painting.
  - At `1edc1c7`: table layout builds a span-aware occupancy grid, sizes colspan columns and rowspan rows, stretches spanning cells across their rows, and paints row backgrounds before cells.
  - At `3b1f8cd`: under `border-collapse: collapse`, row-group and row borders now participate with table and cell borders in outer and shared-edge conflict resolution (widest wins, cell wins ties, painted once at the resolved position), and row-group padding under collapsed borders insets rows/cells horizontally and adds top/bottom space included in the row-group box and table height. At `0cada41`: `<colgroup>`/`<col>` map to table column display modes, column widths size table columns, column/column-group left/right borders join collapsed outer/shared border conflict resolution below row/cell priority, and separate-border tables ignore row/row-group borders and row-group padding. At `f8270cd`: `direction: rtl` places table columns right-to-left and mirrors collapsed column/outer border conflict sides; row-group padding is ignored in both border models per CSS/upstream reference; one new RTL table test in `layout_features` (18/18 total).
  - At `3b1f8cd`: anonymous table box fixup wraps bare `display: table-cell` boxes in an anonymous row/table (consecutive bare cells share one row) and wraps a bare `display: table-row` plus its cells in an anonymous table, with real cell geometry, own borders/background paint, collapsed vs separate sizing, and following blocks offset below the anonymous table; direct cells in a table/row-group also form anonymous rows. Three additional fixup tests in `layout_features` (17/17 total).
  - At `c8d9d13`: `ComputedStyle.caption_side` exposes parsed Stylo `caption-side`; captioned tables use a wrapper box with top captions above the grid border box and bottom captions below it, include captions in the used table height, and push following blocks down; paint output shows captions outside the border.
  - At `c9b2361`: `ComputedStyle.border_collapse` exposes parsed Stylo `border-collapse`; collapsed tables resolve outer table/cell borders, include collapsed outer widths in the used table box, lay cells without doubled borders, and paint shared inner horizontal/vertical border strips; `separate` stays on the existing path with unchanged goldens.
  - At `de81e43`: UA maps `caption` to `table-caption`; table layout lays basic top captions above rows inside table content and includes caption height in the table box.
  - Fixed at `e67b4a5`: sibling vertical margins collapse to the larger value; whitespace-only inline text between blocks does not interrupt collapsing; tables with only inline/inline-block children fall back to anonymous-cell block flow; per-side border widths/colors paint through `SceneItem::BorderSides` (uniform borders keep `StrokeBorder` for byte-identical goldens).
  - Existing golden screenshots remain byte-identical (`screenshot_refs` 3/3 passed) and selected WPT-style suite passes 12/12 cases (`wpt_selected`).
- **M2-08 Pinned upstream WPT subset (`tested`, `wpt_upstream` 1 test):**
  - Source: real upstream files copied from `web-platform-tests/wpt` commit `542a238f92a317d1c6bb0e4a172f8d75904b3435` into `crates/render/tests/wpt_upstream/` (`PINNED_COMMIT`, `manifest.tsv`, BSD-3-Clause attribution in `README.md`).
  - Harness: `crates/render/tests/wpt_upstream.rs` renders test + `rel="match"` reference at 800×600 and compares pixels (channel tolerance ≤16, differing pixel fraction ≤0.5%).
  - Result: **pass=34, fail=0, skip=4, total=38**.
    - Skipped: `color-mix-basic-001.html` (JavaScript), `color-svg-visited.html` (SVG URL loader), `table-cell-width-0.html` (ref uses `flex: 1` and `width: fit-content`), and `background-clip-001.html` (ref is XHTML with `<![CDATA[` in `<style>`; direct 0-red pixel test in `layout_features`).
    - Passing: 34 reftests across CSS Color 4 (`hsl`, `rgb`, `hex`, `a98rgb`, `color`), CSS2 floats & positioning, and CSS tables (`whitespace-001`, `row-group-margin-border-padding`, `border-collapse-empty-cell`, `border-collapse-rowspan-cell`, `border-conflict-resolution` at `0/480000` diff, `anonymous-table-ws-001`).
- **M2-08 Real `sextant-view` screenshots (`tested`, X11 `DISPLAY=:0`):**
  - Built: `cargo build -j 2 -p sextant-render --bin sextant-view`.
  - Captured from the live winit/softbuffer window via `xdotool search --onlyvisible --pid` + `xwd -id` + `ffmpeg`: `docs/screenshots/article.png`, `dashboard.png`, `table.png`, `layout-lab.png` (960×640).
  - Source pages: `examples/pages/article.html`, `dashboard.html`, `table.html`, `layout-lab.html`.
  - Wayland capture remains `untested`.
- **M2-05 Experimental HTTPS preview (`tested`, still `experimental`):** `preview_tests` 5/5 passed; live remote TLS fetch `untested` offline; no JS, cookies, or forms; cert validation, redirects, size limits, private-address protections covered by tests. Recorded as milestone-order exception.
- **Text/font pin:** `docs/adr/0007-parley-pin.md` exists (parley `0.7.0` due `mozjs_sys`/`icu_normalizer` conflict) with a plan to return to a current release.
- **Handoff/UI docs:** `HANDOFF.md` and `UI_DESIGN.md` are tracked in the repo. `HANDOFF.md` rules followed. Token-driven browser chrome foundation is implemented in `crates/render/src/ui_tokens.rs` (Light, Dark, High-Contrast palettes verified for WCAG AA/AAA contrast) and `crates/render/src/chrome.rs` (tab strip, single-line clipped labels, `←`/`→`/`↻` nav buttons, address bar), wired into `sextant-view` with `--theme light|dark|high-contrast` and `F2` live theme cycling. Interactive chrome controls (editable address bar, clickable nav buttons, multi-tab UI) remain open.

## Verification Commands
```bash
cargo fmt --all -- --check
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo clippy -j 2 -p sextant-render --all-targets
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render --test wpt_upstream -- --nocapture
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-browser
```
- All exit 0 on `main` at `59fb4d2` (and full 16-crate workspace `cargo test -j 2 --workspace` exit 0 at `e8840f5`); clippy has 0 warnings across all targets; render suite: `lib` **14/14** (`chrome::tests` 7/7, `image::tests` 5/5, `layout::tests` 1/1, `ui_tokens::tests` 1/1), `layout_features` **35/35**, `preview_tests` **5/5**, `screenshot_refs` **3/3** (goldens unchanged), `wpt_selected` **12/12** cases, `wpt_upstream` pass=34 fail=0 skip=4; `sextant-browser` `pipeline_tests` **2/2**; `sextant-html` `html_parser_tests` **9/9**.

## Honest Gaps (why M2 remains `partial`)
- 0 pinned upstream WPT failures remain; 4 upstream entries are skipped (`color-mix-basic-001` needs JS, `color-svg-visited` needs SVG URL loader, `table-cell-width-0` ref uses `flex: 1`/`fit-content`, and `background-clip-001` ref is XHTML with `<![CDATA[` in `<style>`). Direct 0-red pixel tests exist in `layout_features` for both `background-clip-001.html` and `border-conflict-resolution.html`, and `border-conflict-resolution.html` also passes `wpt_upstream` (`0/480000` diff).
- Tables lack remaining anonymous table box fixup edge cases (mixing table-internal boxes with non-table siblings in complex nestings).
- GPU `vello`/`wgpu` surface deferred to M9 per `docs/adr/0008-rasterizer-backend.md` (keeps `vello_cpu` + `softbuffer` for deterministic CI, low-RAM builds, and permanent fallback).
- Multi-tab strip, `+` new-tab button, per-tab `×` close button, clickable tab switching, `Tab` cycling, `Ctrl+T`/`Ctrl+W`/`Ctrl+L`/`Ctrl+R` shortcuts, editable local-path address bar, `Reload`/`F5`, hover/press/focus/disabled states, and hit-testing are implemented and wired into `sextant-view`.
- Legacy `sextant-layout` crate is still present for `Browser::navigate_url` while `Browser::navigate_url_scene` uses `sextant-render`.
- `sextant-view` Wayland capture untested; live remote HTTPS preview fetch untested; remote Windows/macOS CI untested.
