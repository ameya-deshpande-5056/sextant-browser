# sextant-browser — STATUS

Last updated: 2026-12-30

## Current Phase
- **M0 (local baseline complete; remote CI untested — no GitHub remote).**
- **M1 (closing final gap):** `M1-01`..`M1-09` complete (incl. `debugmozjs` GC zeal modes 2 & 14; **ADR-0006 *Accepted***). Closing **M1-10**: implementing a **SpiderMonkey (`mozjs`) backend** for `JsEngine` passing the exact same contract & isolated-world tests as `QuickJsEngine`.
- **M2 (partial foundation — next active milestone after M1-10):** Must deliver a `winit` window rendering local HTML & CSS via **Stylo, Parley, layout (`taffy`), and Vello**, with screenshot reference tests and a selected set of Web Platform Tests.
- **Mission status:** **NOT complete.** All milestones M2–M10 remain open.

## Toolchains & Constraints
- **Default toolchain (builds & normal tests):** `stable-x86_64-unknown-linux-gnu` (`rustc 1.97.1`).
- **Pinned nightly (ASan + LSan tests only):** `nightly-2026-12-01-x86_64-unknown-linux-gnu` (`rustc 1.102.0-nightly (75a3786af 2026-11-30)`).
- **Development-process low-RAM constraint:** Always build/test with `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2"` / `cargo ... -j 2` to avoid exhausting RAM during compilation (separate from the browser's own 4 GB multi-tab runtime target).

## Completed Crates (M0–M1)
- **`sextant-core`:** `JsEngineKind`, `Platform`, `ProcessRole`, `RuntimeConfig`, Linux RSS helper. (**tested**)
- **`sextant-net-policy`:** IPv4/IPv6/mapped private-IP blocking, DNS fail-closed check, `RedirectHopGuard`, `GET`/`HEAD` replay safety. (**tested**)
- **`sextant-ipc`:** Bounded `SXPC` v1 framing, shared `decode_header`, chunked `recv_frame`, Unix domain socket pair transport, 150k deterministic fuzz. (**tested**)
- **`sextant-dom-gc` (Design A ref):** SpiderMonkey `mozjs 0.29.2` wrapper-owned prototype, 7/7 tests incl. `GCOptions::Shrink` + mutations + ASan/LSan (Rust side). (**tested**)
- **`sextant-dom-arena` (Design B — ADR-0006 *Accepted*):** Rust-owned `Vec<DomNode>` arena with `free_list` + generation-checked `NodeId`, 0 `unsafe` blocks. SpiderMonkey 5/5 (incl. `debugmozjs` GC zeal mode `2` freq `10`, mode `14` compacting freq `10` & freq `1`), QuickJS 6/6, mutations, ASan+LSan (Rust side), `O(N)` reclaim, real-SM 0/10/100% bench. (**tested**)
- **`sextant-js-engine`:** Object-safe `JsEngine` trait + `QuickJsEngine` + M6 isolated worlds (**tested**). **Gap being closed (`M1-10`):** add `SpiderMonkeyEngine` passing the exact same contract & isolated-world tests.
- **`sextant-wasm-bridge`:** M8 spike — JIT-less fuel-metered `wasmi 2.0.6`. (**tested**)

## Partial Foundations (M2–M7 — do NOT add more later-milestone code until M2 completes)
| Crate | Milestone | What Exists (tested) | What Is Lacking |
|---|---|---|---|
| `sextant-html` | M2 | `html5ever 0.40.1` → `sextant-dom-arena`, foster parenting, `<template>` isolation | Streaming parse, namespace-aware attributes, full WPT HTML5 parser suite |
| `sextant-layout` | M2 | `taffy 0.17.0` block/flex + inline `style` subset → flat `DisplayList` | **Stylo** CSS cascade, **Parley** text shaping, **Vello** painting, `winit` window, inline/tables/floats, screenshot ref tests, WPT |
| `sextant-browser` | M2 | Headless pipeline (MV2 check → pinned-IP HTTP → HTML → `taffy` `DisplayList` → tab unload) | Real `winit`+`egui` window, event loop, JS execution, `stylo`/`parley`/`vello`, real rendering |
| `sextant-net` | M3 | Sync pinned-IP `TcpStream` HTTP, `UserTyped` vs `PublicPage`, redirect re-check, `POST` refusal | Async `hyper`/`rustls`/`quinn`, HTTP/2 & HTTP/3, TLS cert validation, images, links, persistent history, connection pooling |
| `sextant-security` | M4 | Pure policy functions for SOP, mixed-content, CORS, cookies, CSP | Live enforcement wired into `fetch`/DOM/iframe/subresource loader, cookie jar persistence, full CSP nonces/hashes/report-only |
| `sextant-tabs` | M5 | In-memory `TabManager` with unload/restore & per-tab `RuntimeConfig` | OS-sandboxed content/extension processes, site isolation, real memory-pressure eviction, IPC wiring |
| `sextant-extensions` | M6 | MV2 manifest validation, anti-spoofing match patterns, permission-gated `onBeforeRequest` | Extension process, `browser.*` APIs, background pages, content-script injection, messaging, `tabs`/`storage`, uBlock Origin |
| `sextant-downloads` | M7 | `SegmentPlanner`, `ResumeValidator`, backoff, `DownloadQueue`, HLS parser/DRM refusal, `PartFile`, magic-byte sniff | Live async `sextant-net` integration, dynamic connection worker pool, hash verification (MD5/SHA-1/SHA-256/SHA-512), parallel HLS fetching & remux, scheduling persistence |

## Waiting on Human ([NEEDS_HUMAN.md](NEEDS_HUMAN.md))
- **GitHub remote:** Add a remote when ready (I will ask before pushing) to run `windows-latest` and `macos-latest` CI.

## Immediate Next Steps (strict milestone order)
1. **M1-10:** Add `SpiderMonkeyEngine` to `sextant-js-engine`, passing the exact same contract & isolated-world tests as `QuickJsEngine`.
2. **M2:** Build a `winit` window rendering local HTML & CSS using **Stylo, Parley, layout (`taffy`), and Vello**, with screenshot reference tests and a selected set of Web Platform Tests.
