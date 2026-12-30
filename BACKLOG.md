# sextant-browser — BACKLOG

Last updated: 2026-12-30

**Overall milestone status: M2 is `partial`** (do NOT start M3). M2-06/M2-07/M2-08 are done; M2-04 and the milestone remain partial due to the gaps listed below and in `docs/audits/M2-AUDIT.md`.

Statuses: `todo` | `in_progress` | `partial` | `blocked_human` | `done`

| ID | Milestone | Item | Acceptance Tests | Dependencies | Status |
|---|---|---|---|---|---|
| M0-01 | M0 | Workspace, docs, ADRs, desktop CI workflow, `sextant-core`/`ipc`/`net-policy` | `m0_acceptance.rs`, `cargo clippy`, `cargo test` | — | `done` (local; remote CI untested) |
| M1-01 | M1 | SpiderMonkey DOM lifetime prototype (`sextant-dom-gc`) + shrinking GC + mutations | `dom_gc_lifetimes.rs` (7/7), ASan/LSan | M0-01 | `done` |
| M1-02 | M1 | Design B (`sextant-dom-arena`) + SpiderMonkey & QuickJS invariants + 0/10/100% bench + ADR-0006 | `design_b_spidermonkey.rs`, `design_b_quickjs.rs`, `compare_designs` | M1-01 | `done` |
| M1-03 | M1 | Source-built `debugmozjs` with GC zeal (`JS::SetGCZeal`) | Zeal mode 2 (freq 10) & mode 14 (compacting, freq 10 & 1) | `autoconf2.13`, `lld`, `nasm`, `llvm`, `libclang-dev` | `done` |
| M1-04 | M1 | QuickJS `removeChild` neighbor-edge cleanup & reparenting guard | Detach + drop child while parent alive; mutation test | M1-02 | `done` |
| M1-05 | M1 | `sextant-js-engine` trait + QuickJS backend | Shared engine contract tests | M1-04 | `done` |
| M1-06 | M1 | `sextant-ipc` Unix socket transport + deterministic fuzz (`decode_frame` + `recv_frame`) | Round-trip, oversized/corrupt frame reject, 150k fuzz no-panic | M0-01 | `done` |
| M1-07 | M1 | M6 spike: MV2 isolated worlds (QuickJS) | Page cannot read/tamper content-script globals; shared DOM | M1-05 | `done` |
| M1-08 | M1 | M8 spike: JIT-less Wasm bridge (`wasmi 2.0.6`) | Execute `add(19,23)==42`, malformed reject, fuel trap | M1-05 | `done` |
| M1-09 | M1 | M1 audit report (`docs/audits/M1-AUDIT.md`) | Full workspace test + audit checklist | M1-01..M1-08 | `done` |
| M1-10 | M1 | SpiderMonkey (`mozjs`) backend for `JsEngine` | Passes exact same contract & isolated-world tests as `QuickJsEngine` (6/6) | M1-03, M1-05 | `done` |
| M2-01 | M2 | `sextant-html` (`html5ever 0.40.1` → `sextant-dom-arena`) | 9/9 tests passed (incl. streaming `StreamingHtmlParser` / `parse_html_chunks`, SVG/MathML/`xlink` namespaces). **Lacks:** upstream WPT HTML5 suite | M1-10 | `partial` |
| M2-02 | M2 | `sextant-layout` (`taffy 0.17.0` → flat `DisplayList`) | 3/3 tests passed. **Lacks:** Stylo cascade, Parley shaping, Vello paint, inline/tables/floats, ref screenshots, WPT | M2-01 | `partial` |
| M2-03 | M2 | `sextant-browser` headless pipeline | 2/2 end-to-end tests (incl. `navigate_url_scene` using `sextant-render` Stylo/Parley/layout with `base_dir = None`). **Lacks:** `winit` window, event loop, JS execution | M2-02 | `partial` |
| M2-04 | M2 | `winit` window rendering local HTML+CSS via **Stylo + Parley + custom layout + Vello** | `sextant-render`: full Stylo `TNode`/`Stylist` cascade, layout features (**34/34**, incl. `background-clip`, `overflow` clipping, basic CSS Grid, hardened PNG/JPEG/WebP `<img>` w/ `base_dir` & aspect ratio, full CSS 2.1 `CollapsedEdge` table borders, `td { width: 0 }` intrinsic floor, and direct 0-red verification of upstream `background-clip-001.html` & `border-conflict-resolution.html`), unit **10/10**, `screenshot_refs` 3/3, `wpt_selected` 12/12, `wpt_upstream` 33 pass/0 fail/5 skip, 4 X11 screenshots. **Lacks:** SVG images, GPU vello, interactive browser chrome controls, remaining table fixup edge cases. M2 overall still `partial`. See `docs/audits/M2-AUDIT.md` & `docs/adr/0007-parley-pin.md` | M1-10, M2-03 | `partial` |
| M2-05 | M2 | Experimental `https://` preview in `sextant-view` (milestone-order exception) | `preview_tests` 5/5 (non-https reject, private/loopback IP block incl. `[::1]`, chunked/size limit, DFS `https://` stylesheet cap, `</style>` breakout guard). **Experimental**; live remote TLS fetch `untested` offline | M0-01, M2-04 | `done` (experimental) |
| M2-06 | M2 | Replace custom CSS matching/cascade with Stylo `TNode`/`Stylist` | Custom selector/cascade code deleted; Stylo `TNode`/`TElement`/`Stylist` cascade over `ParsedDocument`; `cargo test -j 2 -p sextant-render` exit 0 at `7063cd9` (`tested`) | M2-04 | `done` |
| M2-07 | M2 | Inline formatting, positioning, floats, and tables layout | `layout_features` 22/22 passed (`tested`, commit `f8270cd` + border-spacing): inline wrap + inline-block, relative/absolute/fixed, float wrap + clear, table cells/row stretch, colspan/rowspan grid slots, top/bottom captions outside table borders with `caption-side`, `border-collapse: collapse` shared cell/table borders, sibling margin collapse, anonymous table-cell flow fallback, anonymous table/row fixup for bare `table-cell`/`table-row` boxes (separate and collapse sizing), row-group/row/cell collapsed-border conflict resolution and row-group padding under collapse, column/column-group widths and collapsed border conflicts (priority fixed), separate-mode ignoring of row/row-group borders and padding, spec-correct ignoring of row-group padding, RTL table column placement and border mirroring, per-side border widths/colors, and `border-spacing` in separate mode (ignored in collapse mode). Remaining: conflict details for M2-04 | M2-06 | `done` |
| M2-08 | M2 | Pinned real upstream WPT subset & `sextant-view` screenshots | Pinned WPT commit `542a238f92a317d1c6bb0e4a172f8d75904b3435` subset: **pass=33, fail=0, skip=5, total=38** (`tested`, commit `f8270cd`); four real X11 `sextant-view` screenshots saved in `docs/screenshots/` (`article`, `dashboard`, `table`, `layout-lab`). Wayland untested | M2-07 | `done` |
| M3-01 | M3 | `sextant-net` sync pinned-IP HTTP foundation | 5/5 loopback tests. **Lacks:** async `hyper`/`rustls`/`quinn`, TLS cert validation, HTTP/2 & HTTP/3, images, links, persistent history | M2-04 | `partial` |
| M4-01 | M4 | `sextant-security` pure SOP/CORS/mixed-content/cookies/CSP functions | 6/6 unit tests. **Lacks:** live loader/DOM enforcement, cookie jar, CSP nonces/hashes, JS DOM/events/timers/`fetch`/SQLite/Wasm | M3-01 | `partial` |
| M5-01 | M5 | `sextant-tabs` in-memory unload/restore & per-tab `RuntimeConfig` | 2/2 unit tests. **Lacks:** OS sandboxing, site isolation, memory-pressure eviction, IPC wiring | M4-01 | `partial` |
| M6-01 | M6 | `sextant-extensions` MV2 manifest/match-pattern/`onBeforeRequest` core | 3/3 unit tests. **Lacks:** extension process, `browser.*` APIs, background pages, content scripts, messaging, `tabs`/`storage`, uBlock Origin | M5-01 | `partial` |
| M7-01 | M7 | `sextant-downloads` planner/validator/queue/HLS/`PartFile`/sniff core | 11/11 unit tests. **Lacks:** async `sextant-net` wiring, worker pool, hash verification (MD5/SHA-*), parallel HLS fetching & remux, persistent scheduling | M3-01 | `partial` |
| M8-01 | M8 | Full QuickJS backend & WAMR bridge | Test262 & Wasm spec pass-rate tracking | M4-01 | `todo` |
| M9-01 | M9 | Media (LGPL-only FFmpeg, `dav1d`), canvas, WebGL, AccessKit | License audit (`ffmpeg -buildconf`), accessibility tree tests | M4-01 | `todo` |
| M10-01 | M10 | Windows, macOS, Android, iOS (JIT-less sideload) releases | Platform build matrix green | M9-01 | `todo` |
