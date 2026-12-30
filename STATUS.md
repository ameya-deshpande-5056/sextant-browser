# sextant-browser — STATUS

Last updated: 2026-12-30

## Current Phase
- **M0 (local baseline complete; remote CI untested — no GitHub remote).**
- **M1 (COMPLETE — `M1-01`..`M1-09` all done; ADR-0006 *Accepted*):**
  - `M1-03` (`debugmozjs` + `JS::SetGCZeal`) **passed and verified** (using `-j 2` low RAM): caught & fixed teardown order (`BridgeState` before `Runtime`) and missing `ClassExtension::objectMovedOp`. Verified **5/5 passing** on zeal mode `2` (freq `10`), zeal mode `14` (compacting, freq `10`), and zeal mode `14` (compacting **every allocation**, freq `1`).
  - **Development-process low-RAM constraint:** Keep builds/tests low-RAM using `CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2"` / `cargo ... -j 2` (this constrains the dev machine during compilation, in addition to the browser's own 4 GB multi-tab runtime target).
- **M2 (`M2-01`..`M2-03` merged to `main`):** `sextant-html` (`html5ever 0.40.1` → `sextant-dom-arena`, 7/7 tests), `sextant-layout` (`taffy 0.17.0` → flat `DisplayList`, 3/3 tests), and `sextant-browser` (headless end-to-end pipeline: MV2 `webRequest` → pinned-IP fetch → HTML5 parse → `taffy` layout → background tab unload, 1/1 end-to-end test) — all pure safe Rust (zero `unsafe`, clippy clean).
- **M4 (`M4-01` + `M4-02` security core merged to `main`):** `sextant-security` implements same-origin policy (default-port normalization), mixed-content blocking, CORS (rejects `*` with credentials), cookie rules (`Secure`, path, domain anti-spoofing, `SameSite`), and Content-Security-Policy (`default-src` fallback, `'none'`, `'self'`, `'unsafe-inline'`, `https:`) (**tested**, 6/6, clippy clean, zero `unsafe`). DOM/events/timers/`fetch`/SQLite remain.
- **M5 (`M5-01` tab manager merged to `main`):** `sextant-tabs` implements background tab unloading/restore preserving URL, navigation history, scroll position, and per-tab `RuntimeConfig` (JS engine applies only to new tabs) (**tested**, 2/2, clippy clean, zero `unsafe`). OS sandboxing & site isolation remain.
- **M6 (`M6-01` MV2 core merged to `main`):** `sextant-extensions` implements MV2 manifest validation, anti-spoofing match-pattern matching (`<all_urls>`, `*.example.com`), and permission-gated blocking `webRequest` (**tested**, 3/3, clippy clean, zero `unsafe`). Full `browser.*` runtime & uBlock Origin remain.
- **M7 (`M7-01`..`M7-03` merged to `main`):** `sextant-downloads` implements 4 KiB-aligned `SegmentPlanner` (two-phase claim/commit, dynamic splitting, 32-conn cap, single-stream fallback), `ResumeValidator` (`ETag`/`Last-Modified`), capped exponential backoff, `DownloadQueue` (concurrency, pause/resume, priority), `parse_hls_playlist` (fMP4 `EXT-X-MAP`, DRM refusal), `validate_segmented_method` (no `POST`), safe `PartFile` writer (traversal guard, positional writes, size check, atomic promotion), and magic-byte format sniffing with executable flagging (**tested**, 11/11, clippy clean, zero `unsafe`). Hash verification & async network wiring remain.
- **Next milestone items:** Async `hyper`/`rustls`/`quinn` integration for M3, full CSS cascade (`stylo`) + `parley` + `vello` for M2, `.part` writer + hash verification for M7.

## Toolchains
- **Default toolchain (builds & normal tests):** `stable-x86_64-unknown-linux-gnu` (`rustc 1.97.1`).
- **Pinned nightly (ASan + LSan tests only):** `nightly-2026-12-01-x86_64-unknown-linux-gnu` (`rustc 1.102.0-nightly (75a3786af 2026-11-30)`).

## Key Completed Items (M0–M1)
- **Workspace & Policy:** MPL-2.0 workspace, LGPL-only FFmpeg documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), ADRs `0001`–`0006`, [BACKLOG.md](BACKLOG.md), [NEEDS_HUMAN.md](NEEDS_HUMAN.md).
- **`sextant-core`:** `JsEngineKind`, `Platform`, `ProcessRole`, `RuntimeConfig` (desktop/Android JIT on; iOS & low-memory JIT off; iOS single-process), Linux RSS helper. (**tested**)
- **`sextant-net-policy`:** IPv4/IPv6/mapped private-IP blocking, DNS-answer fail-closed check, `RedirectHopGuard`, `GET`/`HEAD` replay safety (never replays `POST`). (**tested**; live async wiring pending **M3** with IP-pinning & user-typed vs public-page separation.)
- **`sextant-ipc`:** Bounded `SXPC` v1 framing, shared `decode_header`, chunked `recv_frame` (prevents truncated-frame memory amplification), Unix domain socket pair transport, 100k `decode_frame` fuzz + 50k `recv_frame` fuzz. (**tested**, clippy clean)
- **`sextant-dom-gc` (Design A archived ref):** SpiderMonkey `mozjs 0.29.2` wrapper-owned prototype, 7/7 tests (incl. `GCOptions::Shrink` & parent trace), mutation-tested, ASan/LSan 5/5 earlier. (**tested**; C++ internals not ASan-instrumented)
- **`sextant-dom-arena` (Design B — ADR-0006 *Provisional*):** Rust-owned `Vec<DomNode>` arena with `free_list` + generation-checked `NodeId`, **0 `unsafe` blocks**. SpiderMonkey **5/5** + QuickJS **6/6** (incl. remove/move/adopt/randomized GC + reparenting/self-append guards + mutations). Both suites passed under `nightly-2026-12-01` ASan+LSan (Rust side only; C/C++ internals uninstrumented). Real-SM-wrapper fresh-process 0%/10%/100% benchmark & `O(N)` large-tree reclaim (`1.24 ms` / `11.70 ms` for 10k / 100k nodes) recorded in [ADR-0006](docs/adr/0006-dom-ownership-model.md). (**tested**)
- **`sextant-js-engine`:** Object-safe `JsEngine` trait + `QuickJsEngine` backend with per-runtime memory cap (32 MiB low-mem / 128 MiB normal), config validation, and **M6 isolated-world spike** (separate globals & intrinsics sharing `Document` arena). (**tested**, clippy clean, zero `unsafe`)
- **`sextant-wasm-bridge`:** **M8 spike** — JIT-less fuel-metered `wasmi 2.0.6` (MIT OR Apache-2.0) executing `add(19, 23) == 42`, rejecting malformed Wasm, and trapping infinite loops on out-of-fuel. (**tested**, clippy clean, zero `unsafe`)

## Unfinished / Waiting on Human
See [NEEDS_HUMAN.md](NEEDS_HUMAN.md):
1. `sudo apt-get install -y autoconf2.13 lld nasm` for `debugmozjs` GC zeal (`M1-03`).
2. Add GitHub remote (ask before pushing) so `windows-latest` and `macos-latest` CI jobs execute.

## Next Steps (M2)
1. Branch `feat/m2-html5ever-dom`, write acceptance tests first for `html5ever` → `sextant-dom-arena` parsing (nested HTML, text nodes, attributes, malformed markup).
2. Add `taffy` basic block/flex layout + display list output and real local HTML memory/speed benchmarks.
3. Have a fresh-context reviewer check each diff before merging to `main`.
