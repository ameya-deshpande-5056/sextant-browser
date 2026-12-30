# M1 Milestone Audit — `sextant-browser`

Date: 2026-12-30  
Branch / commit: `main` (`b47adc1`)  
Default toolchain: `stable-x86_64-unknown-linux-gnu` (`rustc 1.97.1`)  
Sanitizer toolchain (pinned): `nightly-2026-12-01-x86_64-unknown-linux-gnu` (`rustc 1.102.0-nightly (75a3786af 2026-11-30)`)

## Workspace Test Results
| Crate | Result | Status |
|---|---|---|
| `sextant-core` | 4 unit + 3 M0 acceptance tests passed | **tested** |
| `sextant-net-policy` | 6 unit tests (IPv4/IPv6/mapped, DNS resolution, redirect hops, no POST replay) passed | **tested** |
| `sextant-ipc` | 3 unit + 4 transport/fuzz tests (Unix pair, chunked recv, oversized reject, 100k fuzz) passed | **tested** |
| `sextant-dom-gc` (Design A ref) | 7/7 tests passed on stable (incl. `GCOptions::Shrink` & parent-trace); 5/5 passed earlier under ASan+LSan | **tested** |
| `sextant-dom-arena` (Design B) | 2 unit + 4 SpiderMonkey + 5 QuickJS (incl. `removeChild` detach cleanup & mutations) passed | **tested** |
| `sextant-js-engine` | 3 contract & M6 isolated-world tests passed (zero `unsafe`, clippy clean) | **tested** |
| `sextant-wasm-bridge` | 3 JIT-less `wasmi 2.0.6` tests (add, malformed reject, fuel trap) passed (zero `unsafe`, clippy clean) | **tested** |

## Known Gaps / Untested Items
- **`M1-03` (`debugmozjs` + `JS_SetGCZeal`):** **untested / `blocked_human`** — missing `autoconf2.13`, `lld`, `nasm` (documented in [NEEDS_HUMAN.md](../../NEEDS_HUMAN.md)).
- **SpiderMonkey C++ ASan coverage:** Prebuilt `mozjs_sys v153.9.0-1` archive is not built with ASan; ASan/LSan covered only Rust allocations and FFI boundary.
- **Cross-platform CI (`windows-latest`, `macos-latest`):** **untested** — no GitHub remote configured yet.
- **Pre-existing `sextant-dom-gc` clippy notes:** `sextant-dom-gc` (archived Design A reference) emits `unsafe_code` warnings and 2 minor `clippy::vec_box` / missing safety comment lints; `sextant-core`, `sextant-ipc`, `sextant-net-policy`, `sextant-dom-arena`, `sextant-js-engine`, and `sextant-wasm-bridge` are clean.
- **Note for M2+:** `QuickJsEngine`'s `domCreateNode` helper has no per-page node cap yet, and reparenting in the `design_b_quickjs` test harness (`appendChild(p2, c)`) should be handled in the real DOM binding layer.

## M1 Exit Verdict
All unblocked M1 items (`M1-01`, `M1-02`, `M1-04`, `M1-05`, `M1-06`, `M1-07`, `M1-08`) are **tested and merged to `main`**. `M1-03` is cleanly escalated in `NEEDS_HUMAN.md`. Ready for **M2** (local HTML and CSS parsing/layout).
