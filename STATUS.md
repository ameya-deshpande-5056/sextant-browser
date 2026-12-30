# Sextant Browser — STATUS

Last updated: 2026-12-30  
Branch: `main` (HEAD at handoff-docs commit; last code merge `931f171`)  
Mission status: **NOT complete.** Milestones M3–M10 and remaining M2 depth are open.

## Current Task
- **Current state:** Handoff verified (`60355177`) at commit `4689176` — `cargo fmt --all -- --check`, `cargo clippy -j 2 -p sextant-render --lib --bins`, and `cargo test -j 2 --workspace` all exited `0` (all **87** test functions passed across all 16 crates).
- **Next task:** Continue M2 depth in `sextant-render` (see Next 3 Actions below).

## What Works Now (`tested`)
- **M0–M1 complete (`M1-01`..`M1-10`):**
  - `sextant-core`, `sextant-net-policy`, `sextant-ipc` (150k fuzz): **tested** on `main` (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 --workspace` prior to `M1-10`; re-run recommended after handoff).
  - `sextant-dom-gc` (Design A archived ref): 7/7 tests **tested** on `main` incl. `GCOptions::Shrink` + mutations.
  - `sextant-dom-arena` (Design B, **ADR-0006 *Accepted***, 0 `unsafe`): SpiderMonkey 5/5 (incl. `debugmozjs` GC zeal mode 2 freq 10, mode 14 compacting freq 10 & 1), QuickJS 6/6, mutations, ASan+LSan (Rust side; C/C++ uninstrumented). **tested** on `main`.
  - `sextant-js-engine`: `JsEngine` trait + `QuickJsEngine` + `SpiderMonkeyEngine` + isolated worlds → **`js_engine_contract`: 6/6 passed** (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-js-engine`, commit `48a8bde` / merged `4dc2e5f`). **tested**.
  - `sextant-wasm-bridge` (M8 spike): JIT-less fuel-metered `wasmi 2.0.6`. **tested** on `main`.
- **M2 vertical slice (`M2-04`, see [docs/audits/M2-AUDIT.md](docs/audits/M2-AUDIT.md)):**
  - `sextant-render` (0 `unsafe`, 0 clippy warnings on `--lib --bins`): `stylo 0.26.0` CSS parser + `parley 0.7.0` text shaping + `taffy 0.17.0` layout + `vello_cpu 0.5.0` rasterizer + `winit 0.30.13` (`sextant-view`).
  - `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render` (commit `0adab79` / merged `931f171`, re-verified at `4689176`): `screenshot_refs` **3/3 passed** (golden PNGs + Parley glyph pixels), `wpt_selected` **1 test (`wpt_selected_suite`) running 12/12 cases** (`--nocapture`). **tested**.
  - Full workspace (`CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 --workspace` at `4689176`): **all 87 test functions across 16 crates passed** (`tested`).

## What Is Partial (do NOT add more M3–M10 code before completing required earlier milestones)
| Crate | Milestone | Exists (`tested`) | Lacking |
|---|---|---|---|
| `sextant-html` | M2 | `html5ever 0.40.1` → arena, foster parenting, `<template>` | Streaming parse, NS-aware attrs, upstream WPT HTML5 suite |
| `sextant-layout` | M2 | Legacy `taffy 0.17.0` inline-style → `DisplayList` | Superseded by `sextant-render` pipeline; unify later |
| `sextant-render` | M2 | Stylo parsing, Parley shaping, Taffy box/flex, `vello_cpu`, `winit` window | Full Stylo `TNode`/`Stylist`, GPU `vello`, inline/tables/floats/Grid/images, per-side border strokes, upstream WPT harness |
| `sextant-browser` | M2 | Headless pipeline (MV2 → pinned-IP HTTP → HTML → `taffy` → tab unload) | Wire `sextant-render` & JS execution into main window |
| `sextant-net` | M3 | Sync pinned-IP `TcpStream` HTTP, `UserTyped` vs `PublicPage`, redirect re-check, `POST` refusal | Async `hyper`/`rustls`/`quinn`, HTTP/2 & HTTP/3, TLS cert validation, images, links, persistent history |
| `sextant-security` | M4 | Pure SOP, mixed-content, CORS, cookies, CSP functions | Live loader/DOM enforcement, cookie jar, CSP nonces/hashes |
| `sextant-tabs` | M5 | In-memory `TabManager` unload/restore & per-tab `RuntimeConfig` | OS sandboxing, site isolation, memory-pressure eviction, IPC wiring |
| `sextant-extensions` | M6 | MV2 manifest validation, match patterns, `onBeforeRequest` | Extension process, `browser.*` APIs, background pages, content scripts, uBlock Origin |
| `sextant-downloads` | M7 | `SegmentPlanner`, `ResumeValidator`, backoff, `DownloadQueue`, HLS, `PartFile`, sniff | Async `sextant-net` wiring, worker pool, hash verification, parallel HLS fetch/remux, persistent scheduling |

## Known Failures & Untested Items
- **Untested:** Interactive launch of `sextant-view` on Wayland/X11 (`cargo run -j 2 -p sextant-render --bin sextant-view`).
- **Untested:** Remote Windows/macOS CI in `.github/workflows/ci.yml` (waiting on GitHub remote — see [NEEDS_HUMAN.md](NEEDS_HUMAN.md)).
- **Tooling note:** Always use `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2"` (no swap, ~9.6 GiB available RAM).
- **Clippy note:** `crates/render/tests/wpt_selected.rs` has 20 `unwrap_used` warnings in test assertions (`--lib --bins` is 0 warnings).

## Next 3 Actions
1. **Continue M2 depth (strict milestone order):** Wire full Stylo `TNode`/`TElement`/`Stylist` cascade, per-side border strokes, inline/tables/floats, GPU `vello` surface (or benchmark vs `vello_cpu`), and expand `wpt_selected` toward an upstream WPT harness in `sextant-render`.
2. **Integrate `sextant-render` into `sextant-browser`** and unify/retire legacy `sextant-layout` once M2 rendering replaces it.
3. **Update `docs/audits/M2-AUDIT.md` and `STATUS.md`** in the same commit as every change (keep `STATUS.md` under 150 lines), then begin M3 async `hyper`/`rustls`/`quinn` pinned-IP networking.

## History
See [docs/HISTORY.md](docs/HISTORY.md) for failed approaches, resolved bugs, and naming/license checks.
