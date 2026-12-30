# ADR-0006: DOM Ownership Model — Rust-Owned Arena with Lazy JS Wrappers

## Status
**Accepted** (2026-12-30) — validated on **source-built `debugmozjs` (`mozjs_sys v153.9.0-1`) with GC zeal modes 2 and 14 (compacting GC at freq 10 and freq 1)**, QuickJS (`rquickjs 0.15.0`), mutation testing, remove/move/adopt/randomized GC tests, ASan+LSan (Rust side), `O(N)` reclaim benchmark, and fresh-process real-wrapper 0%/10%/100% benchmarks.

## Context
Sextant must support:
- Two distinct JS engines: **SpiderMonkey (`mozjs`, tracing GC)** and **QuickJS (`rquickjs`, reference counting + cycle collector)**.
- **Stylo** and **layout** traversal (`Sync` read-only parallel walks).
- Smooth multi-tab operation on **4 GB devices**.
- Minimal `unsafe` surface and strong memory-safety guarantees.

## Validation Summary

### Design A (`crates/dom-gc` — archived reference)
- Mutation tests: `children`, `listeners`, and `parent` trace edges all confirmed caught.
- `NonIncrementalGC(cx, GCOptions::Shrink, GCReason::API)` → **7/7 passing**.
- `debugmozjs` / `JS_SetGCZeal`: **untested** (sudo password needed for `autoconf2.13`, `lld`, `nasm`).

### Design B (`crates/dom-arena` — candidate)
- Rust-owned contiguous `Vec<DomNode>` arena with `free_list` slot recycling and generation-checked `NodeId { index, generation }` (**0 `unsafe` blocks** in the arena crate).
- **SpiderMonkey (`design_b_spidermonkey.rs`, `mozjs 0.29.2` + `GCOptions::Shrink`):** **5/5 passed**, including `remove_move_adopt_and_randomized_gc`. All 4 mutations (`identity`, `component`, `listeners`, `reclaim`) caught.
- **QuickJS (`design_b_quickjs.rs`, `rquickjs 0.15.0` + `JsClass`/`Trace` + `neighbors`):** **6/6 passed**, including `removeChild` detach isolation, reparenting (`appendChild(p2, c)`), self-append guard, and `remove_move_adopt_and_randomized_gc`. All 4 mutations (`identity`, `listeners`, `reclaim`, `detach`) caught.
- **ASan + LSan (`nightly-2026-12-01`):** Both `design_b_spidermonkey` (**5/5**) and `design_b_quickjs` (**6/6**) passed with exit code `0` (`detect_leaks=1:halt_on_error=1`).
  - **Covered:** All Rust allocations, `Document` arena, `HashMap` wrapper/listener tables, FFI boundary, `rquickjs` Rust wrappers, process-exit leak detection.
  - **NOT covered:** Prebuilt SpiderMonkey C++ internals (`mozjs_sys v153.9.0-1`) and `rquickjs-sys`'s compiled `quickjs.c` (not built with `-fsanitize=address`).

## Real SpiderMonkey Wrapper Comparison (Fresh Process Each, Release, Linux x86_64 RSS)

| Design & Wrap % | 10,000 nodes (RSS / B per node) | 100,000 nodes (RSS / B per node) | 100k create | 100k reclaim/teardown |
|---|---:|---:|---:|---:|
| **Design B + real SM — 0% wrapped** | `1,536 KiB` (`157.3 B/node`) | `15,588 KiB` (`159.6 B/node`) | `9.41 ms` | `9.00 ms` |
| **Design B + real SM — 10% wrapped** | `1,688 KiB` (`172.9 B/node`) | `16,852 KiB` (`172.6 B/node`) | `12.63 ms` | `11.65 ms` |
| **Design B + real SM — 100% wrapped** | `2,848 KiB` (`291.6 B/node`) | `24,332 KiB` (`249.2 B/node`) | `36.86 ms` | `22.72 ms` |
| **Design A `mozjs` — 100% wrapped** | `4,692 KiB` (`480.5 B/node`) | `27,456 KiB` (`281.1 B/node`) | `23.74 ms` | `9.90 ms` |

**Honest trade-off correction:**
- Earlier benchmarks compared *unwrapped* Design B against *100%-wrapped* Design A. With **real SpiderMonkey wrappers**:
  - At **0–10% wrapped**, Design B is clearly better: **1.6×–1.8× smaller RSS at 100k nodes** (`160–173 B/node` vs `281 B/node`) and **1.9×–2.5× faster to create** (`9.4–12.6 ms` vs `23.7 ms`).
  - At **100% wrapped**, Design B uses slightly less RSS (`249 B/node` vs `281 B/node` at 100k), **but is slower to create (`36.86 ms` vs `23.74 ms`) and slower on reclaim+drop (`22.72 ms` vs `9.90 ms`)** due to the extra `HashMap` wrapper table + `Box<Heap<*mut JSObject>>` overhead.

## Large-Tree Detached-Subtree Reclamation (O(N) Verification)
- **10,000 nodes detached subtree:** `reclaimed=10001` in **`1.24 ms`** (`0.12 µs/node`).
- **100,000 nodes detached subtree:** `reclaimed=100001` in **`11.70 ms`** (`0.12 µs/node`).
- **Scaling ratio (10× nodes):** `9.4×` — **linear `O(N)`**, no quadratic blowup.

- **`debugmozjs` + GC zeal (`mozjs_sys v153.9.0-1`, `JS::SetGCZeal`):**
  - Caught **two real bugs** on compacting GC (zeal 14):
    1. `BridgeState` (`Heap<*mut JSObject>` entries) must drop **before** `drop(rt)` so `Heap::drop` write barriers never touch freed GC chunks.
    2. `ClassExtension::objectMovedOp` is **mandatory** for any weak/side wrapper table holding `Heap<*mut JSObject>` so single-node wrappers relocated by compacting GC are updated in place (otherwise SpiderMonkey triggers `chunk->isNurseryChunk() || chunk->kind == ChunkKind::TenuredArenas`).
  - After fixing both:
    - `SEXTANT_GC_ZEAL=2 SEXTANT_GC_ZEAL_FREQ=10` → **5/5 passed**
    - `SEXTANT_GC_ZEAL=14 SEXTANT_GC_ZEAL_FREQ=10` (compacting) → **5/5 passed**
    - `SEXTANT_GC_ZEAL=14 SEXTANT_GC_ZEAL_FREQ=1` (compacting every allocation) → **5/5 passed**

## Decision (Accepted)
Adopt **Design B (Rust-owned arena with lazy JS wrappers)** — **promoted from Provisional to Accepted** after passing source-built `debugmozjs` GC zeal (including compacting GC on every allocation). Future SpiderMonkey wrapper tables **must** implement `ClassExtension::objectMovedOp` and drop all `Heap<*mut JSObject>` values before `Runtime` teardown.
