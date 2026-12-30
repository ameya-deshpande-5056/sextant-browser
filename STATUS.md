# sextant-browser — STATUS

Last updated: 2026-12-30

## Current Phase
- **M0 (local baseline complete; remote CI untested — no GitHub remote).**
- **M1 (all unblocked items complete & merged to `main`; audit in [M1-AUDIT.md](docs/audits/M1-AUDIT.md)).**
  - `M1-03` (`debugmozjs` + `JS_SetGCZeal`) is `blocked_human` / **untested** — waiting on approval for `sudo apt-get install -y autoconf2.13 lld nasm` (see [NEEDS_HUMAN.md](NEEDS_HUMAN.md)).
- **Next milestone: M2** (`html5ever` local HTML parser → `sextant-dom-arena`, then `taffy` basic layout & text measurement).

## Toolchains
- **Default toolchain (builds & normal tests):** `stable-x86_64-unknown-linux-gnu` (`rustc 1.97.1`).
- **Pinned nightly (ASan + LSan tests only):** `nightly-2026-12-01-x86_64-unknown-linux-gnu` (`rustc 1.102.0-nightly (75a3786af 2026-11-30)`).

## Key Completed Items (M0–M1)
- **Workspace & Policy:** MPL-2.0 workspace, LGPL-only FFmpeg documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), ADRs `0001`–`0006`, [BACKLOG.md](BACKLOG.md), [NEEDS_HUMAN.md](NEEDS_HUMAN.md).
- **`sextant-core`:** `JsEngineKind`, `Platform`, `ProcessRole`, `RuntimeConfig` (desktop/Android JIT on; iOS & low-memory JIT off; iOS single-process), Linux RSS helper. (**tested**)
- **`sextant-net-policy`:** IPv4/IPv6/mapped private-IP blocking, DNS-answer fail-closed check, `RedirectHopGuard`, `GET`/`HEAD` replay safety (never replays `POST`). (**tested**; live async wiring pending **M3** with IP-pinning & user-typed vs public-page separation.)
- **`sextant-ipc`:** Bounded `SXPC` v1 framing, shared `decode_header`, chunked `recv_frame` (prevents truncated-frame memory amplification), Unix domain socket pair transport, and 100k deterministic fuzz test. (**tested**, clippy clean)
- **`sextant-dom-gc` (Design A archived ref):** SpiderMonkey `mozjs 0.29.2` wrapper-owned prototype, 7/7 tests (incl. `GCOptions::Shrink` & parent trace), mutation-tested, ASan/LSan 5/5 earlier. (**tested**; C++ internals not ASan-instrumented)
- **`sextant-dom-arena` (Design B — ADR-0006 accepted):** Rust-owned `Vec<DomNode>` arena with `free_list` + generation-checked `NodeId`, **0 `unsafe` blocks**, dual-engine proven (SpiderMonkey 4/4 + mutations; QuickJS 5/5 incl. `removeChild` detach cleanup + mutations), fresh-process 0%/10%/100% wrapped release benchmark. (**tested**)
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
