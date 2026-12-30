# ADR-0006: DOM Ownership Model — Rust-Owned Arena with Lazy JS Wrappers

## Status
Accepted (M1 architectural evaluation complete — 2026-12-30)

## Context
Sextant must support:
- Two distinct JS engines: **SpiderMonkey (`mozjs`, tracing GC)** and **QuickJS (`rquickjs`, reference counting + cycle collector)**.
- **Stylo** and **layout** traversal (`Sync` read-only parallel walks).
- Smooth multi-tab operation on **4 GB devices**.
- Minimal `unsafe` surface and strong memory-safety guarantees.

We prototyped and compared two designs in M1:
- **Design A (`crates/dom-gc` / `sextant-dom-gc`):** SpiderMonkey wrapper-owned `Box<DomNode>` with `JSClassOps::trace` and `finalize`.
- **Design B (`crates/dom-arena` / `sextant-dom-arena`):** Rust-owned contiguous `Vec<DomNode>` arena addressed by generation-checked `NodeId { index, generation }`, with JS wrappers created lazily.

## Mutation Testing & GC Verification (Design A)
Breaking each tracing edge in `sextant-dom-gc` individually confirmed:
- `children` trace disabled → **caught** (assertion failure `left: 3, right: 28` in `whole_page_teardown_reclaims_all_dom_nodes`).
- `listeners` trace disabled → **caught** (`SIGSEGV` in `event_listeners_survive_gc_and_cycles_are_collected`).
- `parent` trace disabled → **initially missed** by the first 5 tests; added `child_keeps_parent_alive_via_parent_trace`, re-tested mutation → **caught** (`SIGSEGV`).
- **Compacting/shrinking GC:** Added `compacting_shrinking_gc_preserves_live_graph` calling `NonIncrementalGC(cx, GCOptions::Shrink, GCReason::API)` — **7/7 tests passed**.
- **GC zeal / `debugmozjs`:** Could **not** run on this machine because `JS_SetGCZeal` is not exported in the prebuilt non-debug `mozjs_sys v153.9.0-1` archive and `autoconf2.13` (required to compile SpiderMonkey from source with `debugmozjs`) is not installed.

## Quantitative Comparison (Release Build, Linux x86_64 RSS)

| Metric | Design A (`mozjs` wrapper-owned) | Design B (Rust arena, lazy wrappers) |
|---|---:|---:|
| **10,000 nodes — create** | `1.99 ms` | **`0.87 ms`** (2.3× faster) |
| **10,000 nodes — teardown** | `0.94 ms` (GC) | **`0.16 ms`** (5.9× faster) |
| **10,000 nodes — RSS delta** | `2,856 KiB` (`~292.5 B/node`) | **`1,580 KiB`** (`~161.8 B/node`, 1.8× smaller) |
| **100,000 nodes — create** | `22.99 ms` | **`8.36 ms`** (2.8× faster) |
| **100,000 nodes — teardown** | `9.26 ms` (GC) | **`1.77 ms`** (5.2× faster) |
| **100,000 nodes — RSS delta** | `22,072 KiB` (`~226.0 B/node`) | **`15,224 KiB`** (`~155.9 B/node`, 1.5× smaller) |
| **Stylo-style DFS (100k nodes)** | Not naturally `Sync`; requires raw-ptr bridge | **`1.30 ms`**, pure safe Rust, `Document: Sync` |
| **QuickJS (`rquickjs`) lifetime** | Poor fit — must emulate tracing GC graph over RC | Natural — JS wrapper holds only copyable `NodeId`; RC+GC owns only JS objects |
| **Safety complexity** | 69 `unsafe_code` warnings (`trace`/`finalize`/write barriers) | **0 `unsafe` blocks** |

*(Note: Design B's benchmark measures unwrapped static nodes; when JS touches a node, a lazy wrapper is allocated once in the engine's wrapper map. Real web pages leave the majority of DOM nodes unwrapped, so memory savings compound further once CSS/layout data is attached.)*

## Decision
**Adopt Design B — Rust-owned, engine-independent DOM arena with lazy JS wrappers.**

Keep `crates/dom-gc` as an archived M1 reference/regression crate documenting the SpiderMonkey tracing-GC alternative, and build Sextant's real DOM and `JsEngine` trait on Design B.

## Consequences & Mitigations
- **Positive:** Lower memory per tab (critical on 4 GB devices), faster creation and teardown, zero `unsafe` in DOM/Stylo/layout traversal, clean dual-engine fit (`mozjs` + `rquickjs`), and natural `Sync` parallel Stylo traversal.
- **Detached-node lifetime mitigation:** Detached subtrees still referenced by JS wrappers must remain live in the arena until their wrapper is finalized (tracked via a per-wrapper pin count or generation-checked detached root table); after whole-page teardown, stale `NodeId` handles fail safely (`Option::None`) instead of producing use-after-free.
- **Custom properties & listener cycles:** Stored on the JS wrapper/engine side; wrappers are kept alive via the engine's wrapper table when a node is attached or has JS listeners, and released on whole-page teardown or detachment + unreachability.
