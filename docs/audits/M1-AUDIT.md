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
- **SpiderMonkey C++ ASan coverage:** Prebuilt `mozjs_sys v153.9.0-1` archive is not built with ASan; ASan/LSan covered only Rust allocations and FFI boundary.
- **Cross-platform CI (`windows-latest`, `macos-latest`):** **untested** — no GitHub remote configured yet.
- **Pre-existing `sextant-dom-gc` clippy notes:** `sextant-dom-gc` (archived Design A reference) emits `unsafe_code` warnings and 2 minor `clippy::vec_box` / missing safety comment lints; all other non-`mozjs` crates are clippy-clean with zero `unsafe`.
- **Note for M2+:** `QuickJsEngine`'s `domCreateNode` helper has no per-page node cap yet; future SpiderMonkey wrapper tables **must** implement `ClassExtension::objectMovedOp` and drop all `Heap<*mut JSObject>` entries before `Runtime` teardown (per [ADR-0006](../adr/0006-dom-ownership-model.md)).

## M1 Exit Verdict
**ALL M1 items (`M1-01`..`M1-09`, including `M1-03` source-built `debugmozjs` + GC zeal modes 2 & 14) are tested and merged to `main`.**
- `SEXTANT_GC_ZEAL=2 SEXTANT_GC_ZEAL_FREQ=10` → **5/5 passed**
- `SEXTANT_GC_ZEAL=14 SEXTANT_GC_ZEAL_FREQ=10` (compacting) → **5/5 passed**
- `SEXTANT_GC_ZEAL=14 SEXTANT_GC_ZEAL_FREQ=1` (compacting every allocation) → **5/5 passed**
- **ADR-0006** is formally **Accepted**.

Ready for full **M2** (`stylo`, `parley`, `vello`) and **M3** (async `hyper`/`rustls`/`quinn`).
