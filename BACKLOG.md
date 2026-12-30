# sextant-browser — BACKLOG

Last updated: 2026-12-30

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
| M2-01 | M2 | `sextant-html` (`html5ever 0.40.1` → `sextant-dom-arena`) | 7/7 tests passed. **Lacks:** streaming parse, NS-aware attrs, WPT HTML5 suite | M1-10 | `partial` |
| M2-02 | M2 | `sextant-layout` (`taffy 0.17.0` → flat `DisplayList`) | 3/3 tests passed. **Lacks:** Stylo cascade, Parley shaping, Vello paint, inline/tables/floats, ref screenshots, WPT | M2-01 | `partial` |
| M2-03 | M2 | `sextant-browser` headless pipeline | 1/1 end-to-end test. **Lacks:** `winit` window, event loop, real rendering, JS execution | M2-02 | `partial` |
| M2-04 | M2 | `winit` window rendering local HTML+CSS via **Stylo + Parley + layout (`taffy`) + Vello** | `sextant-render`: `screenshot_refs` 3/3, `wpt_selected` 1 test (12/12 cases), `sextant-view` builds cleanly. **Lacks:** Stylo `TNode`/`Stylist`, inline formatting, positioning, floats, tables, upstream WPT pass/fail/skip counts, saved `sextant-view` screenshots. See `docs/audits/M2-AUDIT.md` & `docs/adr/0007-parley-pin.md` | M1-10, M2-03 | `partial` |
| M2-05 | M2 | Experimental `https://` preview in `sextant-view` (milestone-order exception) | `preview_tests` 5/5 (non-https reject, private/loopback IP block incl. `[::1]`, chunked/size limit, DFS `https://` stylesheet cap, `</style>` breakout guard). **Experimental**; live remote TLS fetch `untested` offline | M0-01, M2-04 | `done` (experimental) |
| M2-06 | M2 | Replace custom CSS matching/cascade with Stylo `TNode`/`Stylist` | Delete custom selector/cascade code in `crates/render/src/style.rs`; tests green | M2-04 | `in_progress` |
| M2-07 | M2 | Inline formatting, positioning, floats, and tables layout | Unit & layout tests for inline line boxes, `relative`/`absolute`/`fixed`, `float`/`clear`, and `table`/`tr`/`td` | M2-06 | `todo` |
| M2-08 | M2 | Pinned real upstream WPT subset & `sextant-view` screenshots | Upstream WPT pass/fail/skip counts reported; realistic-page screenshots saved from X11/Wayland/Xvfb | M2-07 | `todo` |
| M3-01 | M3 | `sextant-net` sync pinned-IP HTTP foundation | 5/5 loopback tests. **Lacks:** async `hyper`/`rustls`/`quinn`, TLS cert validation, HTTP/2 & HTTP/3, images, links, persistent history | M2-04 | `partial` |
| M4-01 | M4 | `sextant-security` pure SOP/CORS/mixed-content/cookies/CSP functions | 6/6 unit tests. **Lacks:** live loader/DOM enforcement, cookie jar, CSP nonces/hashes, JS DOM/events/timers/`fetch`/SQLite/Wasm | M3-01 | `partial` |
| M5-01 | M5 | `sextant-tabs` in-memory unload/restore & per-tab `RuntimeConfig` | 2/2 unit tests. **Lacks:** OS sandboxing, site isolation, memory-pressure eviction, IPC wiring | M4-01 | `partial` |
| M6-01 | M6 | `sextant-extensions` MV2 manifest/match-pattern/`onBeforeRequest` core | 3/3 unit tests. **Lacks:** extension process, `browser.*` APIs, background pages, content scripts, messaging, `tabs`/`storage`, uBlock Origin | M5-01 | `partial` |
| M7-01 | M7 | `sextant-downloads` planner/validator/queue/HLS/`PartFile`/sniff core | 11/11 unit tests. **Lacks:** async `sextant-net` wiring, worker pool, hash verification (MD5/SHA-*), parallel HLS fetching & remux, persistent scheduling | M3-01 | `partial` |
| M8-01 | M8 | Full QuickJS backend & WAMR bridge | Test262 & Wasm spec pass-rate tracking | M4-01 | `todo` |
| M9-01 | M9 | Media (LGPL-only FFmpeg, `dav1d`), canvas, WebGL, AccessKit | License audit (`ffmpeg -buildconf`), accessibility tree tests | M4-01 | `todo` |
| M10-01 | M10 | Windows, macOS, Android, iOS (JIT-less sideload) releases | Platform build matrix green | M9-01 | `todo` |
