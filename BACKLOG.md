# sextant-browser — BACKLOG

Last updated: 2026-12-30

Statuses: `todo` | `in_progress` | `blocked_human` | `done`

| ID | Milestone | Item | Acceptance Tests | Dependencies | Status |
|---|---|---|---|---|---|
| M0-01 | M0 | Workspace, docs, ADRs, desktop CI workflow, `sextant-core`/`ipc`/`net-policy` | `m0_acceptance.rs`, `cargo clippy`, `cargo test` | — | `done` (local; remote CI untested) |
| M1-01 | M1 | SpiderMonkey DOM lifetime prototype (`sextant-dom-gc`) + shrinking GC + mutations | `dom_gc_lifetimes.rs` (7/7), ASan/LSan | M0-01 | `done` |
| M1-02 | M1 | Design B (`sextant-dom-arena`) + SpiderMonkey & QuickJS 4/4 invariants + 0/10/100% bench + ADR-0006 | `design_b_spidermonkey.rs`, `design_b_quickjs.rs`, `compare_designs` | M1-01 | `done` |
| M1-03 | M1 | Source-built `debugmozjs` with GC zeal (`JS_SetGCZeal`) | Build & run `dom_gc_lifetimes` + `design_b_spidermonkey` with zeal | Human approval for `sudo apt-get install autoconf2.13 lld nasm` | `blocked_human` |
| M1-04 | M1 | QuickJS `removeChild` neighbor-edge cleanup so detached nodes don't stay linked to old parents | Detach + drop child while parent stays alive reclaims child; mutation test | M1-02 | `done` |
| M1-05 | M1 | `sextant-js-engine` trait (per-process engine & JIT config, isolated worlds) + QuickJS backend | Shared engine contract tests (`eval`, globals, errors, isolation) | M1-04 | `done` |
| M1-06 | M1 | `sextant-ipc` Unix socket / OS pipe transport + hostile-bytes fuzz harness | Multi-process/pair round-trip, oversized/corrupt frame rejection, 100k fuzz inputs no-panic | M0-01 | `done` |
| M1-07 | M1 | M6 spike: MV2 isolated worlds (page world vs content-script world sharing DOM `NodeId`) | Page cannot read/tamper content-script globals; both see same DOM node | M1-05 | `done` |
| M1-08 | M1 | M8 spike: JIT-less Wasm bridge evaluation (`wasmi` pure-Rust vs `wamr`) | Execute minimal Wasm module (`add(2,3)==5`) without JIT | M1-05 | `done` |
| M1-09 | M1 | Clean-checkout M1 audit report (`docs/audits/M1-AUDIT.md`) | Fresh worktree build + test + audit checklist | M1-04..M1-08 | `done` |
| M2-01 | M2 | Local HTML parser (`html5ever`) → `sextant-dom-arena` builder | Parse nested HTML, text nodes, attributes, malformed tags into arena | M1-09 | `done` |
| M2-02 | M2 | Basic CSS layout (`taffy`) + text measurement + display list output | Block/flex layout geometry tests + local HTML→layout snapshot | M2-01 | `done` |
| M3-01 | M3 | Pinned-IP HTTP foundation (`sextant-net`), user-typed vs public-page local address guard, redirect re-check | Live loopback SSRF tests, redirect re-check, DNS rebinding fail-closed, no POST replay | M2-02 | `done` (sync HTTP; async `hyper`/`rustls`/`quinn` pending) |
| M4-01 | M4 | Web security core (`sextant-security`: SOP, CORS, mixed-content, cookies) + DOM/events/`fetch`/storage/Wasm | SOP/CORS/mixed-content/cookie tests passed; full WPT/Test262 pending | M3-01 | `in_progress` (security core `done`) |
| M5-01 | M5 | Sandboxing, site isolation, tab unloading & restore (`sextant-tabs`) | Unload/restore preserves URL, history, scroll position; JS engine per new tab | M4-01 | `done` (tab manager; OS sandboxing & site isolation pending) |
| M6-01 | M6 | MV2 extensions core (`sextant-extensions`: manifest, match patterns, permissions, blocking `webRequest`) | Domain-spoofing rejection, MV2 validation, permission-gated blocking | M5-01 | `done` (core engine; `browser.*` APIs & uBlock Origin runtime pending) |
| M7-01 | M7 | Built-in download manager core (`sextant-downloads`, modelled on qtIDM, MIT) | Segmented, split, resume, ETag/Last-Modified, `.part` atomic promotion, backoff, queues, HLS + DRM refusal, no POST replay | M3-01 | `done` (core + `.part` I/O; hash verification & async network wiring pending) |
| M8-01 | M8 | Full QuickJS backend & WAMR bridge | Test262 & Wasm spec pass-rate tracking | M4-01 | `todo` |
| M9-01 | M9 | Media (LGPL-only FFmpeg, `dav1d`), canvas, WebGL, AccessKit | License audit (`ffmpeg -buildconf`), accessibility tree tests | M4-01 | `todo` |
| M10-01 | M10 | Windows, macOS, Android, iOS (JIT-less sideload) releases | Platform build matrix green | M9-01 | `todo` |
