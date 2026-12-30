# ADR-0006: DOM Ownership Model — Rust-Owned Arena with Lazy JS Wrappers

## Status
Accepted — validated on **both SpiderMonkey (`mozjs 0.29.2`) and QuickJS (`rquickjs 0.15.0`)** with mutation testing and fresh-process 0%/10%/100% wrapped benchmarks (2026-12-30). `debugmozjs` GC zeal remains pending approval to install system packages (`autoconf2.13`, `lld`, `nasm`).

## Context
Sextant must support:
- Two distinct JS engines: **SpiderMonkey (`mozjs`, tracing GC)** and **QuickJS (`rquickjs`, reference counting + cycle collector)**.
- **Stylo** and **layout** traversal (`Sync` read-only parallel walks).
- Smooth multi-tab operation on **4 GB devices**.
- Minimal `unsafe` surface and strong memory-safety guarantees.

## Design A vs Design B Validation

### Design A (`crates/dom-gc` / `sextant-dom-gc` — archived reference)
- Breaking `children` failed `whole_page_teardown_reclaims_all_dom_nodes` (`left: 3, right: 28`).
- Breaking `listeners` crashed `event_listeners_survive_gc_and_cycles_are_collected` (`SIGSEGV`).
- Breaking `parent` was initially missed; added `child_keeps_parent_alive_via_parent_trace` → caught (`SIGSEGV`).
- Compacting/shrinking GC (`NonIncrementalGC(cx, GCOptions::Shrink, GCReason::API)`) → **7/7 passing**.
- `debugmozjs` / `JS_SetGCZeal`: blocked on missing system packages (`autoconf2.13`, `lld`, `nasm`).

### Design B (`crates/dom-arena` / `sextant-dom-arena` — **dual-engine proven**)
- Rust-owned contiguous `Vec<DomNode>` arena with `free_list` slot recycling and generation-checked `NodeId { index, generation }` (**0 `unsafe` blocks** in the arena crate).
- **SpiderMonkey (`design_b_spidermonkey.rs`, `mozjs 0.29.2` + `GCOptions::Shrink`):** **4/4 passed** — all 4 mutations (`identity`, `component`, `listeners` [`SIGSEGV`], `reclaim`) caught.
- **QuickJS (`design_b_quickjs.rs`, `rquickjs 0.15.0` + `JsClass`/`Trace` + `neighbors`):** **4/4 passed** — all 3 mutations (`identity`, `listeners` [caught + `JS_FreeRuntime: Assertion list_empty(&rt->gc_obj_list)` abort], `reclaim`) caught.
- Initial QuickJS test caught a real subtlety: a bare `WeakRef` wrapper table loses `c.custom` while `parent` is still reachable unless connected wrappers trace each other (`neighbors` vector marked in `Trace::trace`).

## Fresh-Process Comparison: 0%, 10%, 100% Wrapped (Release, Linux x86_64 RSS)

Each row runs in its own fresh process to avoid `glibc malloc` pool reuse contaminating RSS deltas.

| Design & Wrap % | 10,000 nodes (RSS / B per node) | 100,000 nodes (RSS / B per node) | 100k create | 100k teardown |
|---|---:|---:|---:|---:|
| **Design B Arena — 0% wrapped** | `1,628 KiB` (`166.7 B/node`) | `15,632 KiB` (`160.1 B/node`) | `9.81 ms` | `1.98 ms` |
| **Design B Arena — 10% wrapped** | `1,608 KiB` (`164.7 B/node`) | `15,956 KiB` (`163.4 B/node`) | `10.51 ms` | `2.28 ms` |
| **Design B Arena — 100% wrapped** | `1,860 KiB` (`190.5 B/node`) | `17,932 KiB` (`183.6 B/node`) | `14.26 ms` | `2.73 ms` |
| **Design B + QuickJS — 0% wrapped** | `1,580 KiB` (`161.8 B/node`) | `15,636 KiB` (`160.1 B/node`) | `8.99 ms` | `2.39 ms` |
| **Design B + QuickJS — 10% wrapped** | `1,760 KiB` (`180.2 B/node`) | `16,984 KiB` (`173.9 B/node`) | `12.47 ms` | `2.70 ms` |
| **Design B + QuickJS — 100% wrapped** | `2,972 KiB` (`304.3 B/node`) | `29,120 KiB` (`298.2 B/node`) | `37.51 ms` | `7.88 ms` |
| **Design A `mozjs` — 100% wrapped** | `5,016 KiB` (`513.6 B/node`) | `27,664 KiB` (`283.3 B/node`) | `24.33 ms` | `10.15 ms` |

- At **0–10% wrapped** (realistic pages), Design B uses **~160–174 B/node** (**1.6×–3.1× smaller** than Design A `mozjs`), creates **2×–2.7× faster**, and tears down **3.8×–4.2× faster**.
- At **100% wrapped**, Design B + QuickJS (`~298 B/node`) is comparable to Design A `mozjs` (`~283 B/node`), confirming the memory win comes from lazy wrapping.
- Benchmark caught an `O(N²)` duplicate scan in `Document::append_child` (`1,221 ms` → `9.81 ms` at 100k nodes once fixed).

## Decision
**Adopt Design B — Rust-owned, engine-independent DOM arena with lazy JS wrappers.**

## Consequences & Mitigations
- Arena slots are recycled via `free_list` with bumped `generation` so stale `NodeId` handles fail safely (`Option::None`).
- Connected wrapped nodes trace each other (`connected_component` in SpiderMonkey, `neighbors` in QuickJS) so detached subtrees remain alive while ANY node in them is reachable from JS, and reclaim completely once unreachable.
- **Note on complexity to watch:** In QuickJS, maintaining `neighbors` on reparent/detach (`removeChild`) will need clean edge removal so detached subtrees don't stay artificially linked to old parents. We will enforce this in the real `JsEngine` + DOM binding layer.
