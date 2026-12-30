# sextant-browser — STATUS

Last updated: 2026-12-30

## Current Phase
- **M0 (local baseline complete; pending remote CI run).**
- **M1 (DOM architecture decision complete — ADR-0006 accepted):** Mutation-tested Design A (`sextant-dom-gc`), ran shrinking/compacting GC, prototyped Design B (`sextant-dom-arena`), verified QuickJS + Stylo-style traversal + 10k/100k benchmarks, and documented the decision in [ADR-0006](docs/adr/0006-dom-ownership-model.md).

## Toolchains
- **Default toolchain (builds & normal tests):** `stable-x86_64-unknown-linux-gnu` (`rustc 1.97.1`).
- **Pinned nightly (ASan + LSan tests only):** `nightly-2026-12-01-x86_64-unknown-linux-gnu` (`rustc 1.102.0-nightly (75a3786af 2026-11-30)`).

## Approved Decisions
- **Project & crate rename:** Renamed to **Sextant** (`sextant-core`, `sextant-ipc`, `sextant-net-policy`, `sextant-dom-gc`, IPC magic `SXPC`). Checked crates.io (no `sextant*` conflicts) and GitHub (only unrelated Kubernetes desktop client `FriendsOfKubernetes/sextant`; no browser/web-engine conflict). Workspace folder path remains `/home/ameya/blitz-browser`.
- **Workspace license:** **MPL-2.0** (approved 2026-12-30).
- **FFmpeg (M9):** **LGPL-only** build (no `--enable-gpl`, no `--enable-nonfree`). Obligations documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [ADR-0004](docs/adr/0004-licensing-and-security-policy.md).
- **GitHub remote rule:** Once the user adds a GitHub remote, **ask before pushing**, then verify CI is green on Linux, Windows, and macOS.

## Completed
- **M0:** Cargo workspace, docs ([docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/STACK_EVALUATION.md](docs/STACK_EVALUATION.md), ADRs `0001`–`0005`), [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), desktop CI workflow (`.github/workflows/ci.yml`), `sextant-core`, `sextant-ipc`, `sextant-net-policy` (including `check_resolved_addrs` & `RedirectHopGuard` unit tests), and M0 acceptance tests.
- **M1 — SpiderMonkey DOM lifetime prototype (`crates/dom-gc` / `sextant-dom-gc`, `mozjs 0.29.2` / `mozjs_sys v153.9.0-1`):**
  - Ownership model: each `DomNode` is a `Box<DomNode>` owned by its SpiderMonkey wrapper `JSObject` via reserved slot 0 (`PrivateValue`), freed exclusively in `JSClassOps::finalize`.
  - All Rust-to-JS edges (`parent`, `children`, `listeners`) are stored as `Box<Heap<*mut JSObject>>` and traced in `JSClassOps::trace`.
  - Custom test harness (`harness = false`) initializes `JSEngine` once and calls `JS_ShutDown()` cleanly before exit (zero `mem::forget` leaks).
  - Verified **5/5 passing** on `stable` (`rustc 1.97.1`) **and** under `nightly-2026-12-01` AddressSanitizer + LeakSanitizer (`RUSTFLAGS="-Z sanitizer=address" ASAN_OPTIONS="detect_leaks=1:halt_on_error=1"`, exit code 0, zero ASan errors, zero LSan leaks, `live_dom_nodes() == 0` after teardown):
    1. `reference_cycles_between_js_and_dom_are_collected`
    2. `detached_nodes_still_held_by_js_survive_gc`
    3. `event_listeners_survive_gc_and_cycles_are_collected`
    4. `custom_properties_on_attached_and_detached_nodes_survive_gc`
    5. `whole_page_teardown_reclaims_all_dom_nodes`
  - **What ASan/LSan covered:** All Rust allocations (`Box<DomNode>`, `HashMap`, `Vec`, `String`, `CString`), FFI boundary calls from Rust, `trace`/`finalize` ownership accounting, and process-exit leak detection across the test binary.
  - **What ASan/LSan did NOT cover:** SpiderMonkey's own C++ internals inside the prebuilt `mozjs_sys v153.9.0-1` archive (it is not compiled from source with `-fsanitize=address`). Also does not yet run SpiderMonkey's `debugmozjs` / GC zeal assertions or multi-realm/iframe cross-compartment wrappers.

  - **Mutation testing (Design A):** Breaking `children` failed `whole_page_teardown_reclaims_all_dom_nodes` (`left: 3, right: 28`); breaking `listeners` crashed `event_listeners_survive_gc_and_cycles_are_collected` (`SIGSEGV`); breaking `parent` was initially missed, so `child_keeps_parent_alive_via_parent_trace` was added and confirmed to catch it (`SIGSEGV`). Added `compacting_shrinking_gc_preserves_live_graph` (`NonIncrementalGC(..., GCOptions::Shrink, GCReason::API)`). **7/7 passing.**
  - **GC zeal / `debugmozjs` limitation:** Could not run `JS_SetGCZeal` because it is not exported in the prebuilt non-debug `mozjs_sys v153.9.0-1` archive and `autoconf2.13` is not installed.
- **M1 — Design B dual-engine proof (`crates/dom-arena` / `sextant-dom-arena`):**
  - Added `free_list` slot recycling with generation bumps, `connected_component`, and `reclaim_component_if_unreferenced` (still **0 `unsafe` blocks** in the arena crate). Fixed an `O(N²)` duplicate scan in `append_child` (`1,221 ms` → `9.81 ms` at 100k nodes).
  - **SpiderMonkey (`design_b_spidermonkey.rs`, `mozjs 0.29.2` + `GCOptions::Shrink`):** **4/4 passed** (wrapper identity + custom props, detached subtree survival/reclaim, listener+custom cycles, bounded create/discard). All 4 mutations (`identity`, `component`, `listeners`, `reclaim`) caught.
  - **QuickJS (`design_b_quickjs.rs`, `rquickjs 0.15.0` + `JsClass`/`Trace` + `neighbors`):** **4/4 passed** (same 4 invariants). All 3 mutations (`identity`, `listeners` [caught by assertion + `JS_FreeRuntime` abort], `reclaim`) caught.
  - **Fresh-process 0%/10%/100% wrapped release benchmark:** Updated in [ADR-0006](docs/adr/0006-dom-ownership-model.md) — 0–10% wrapped uses `~160–174 B/node` (**1.6×–3.1× smaller** than Design A `mozjs` at `283–514 B/node`); 100% wrapped QuickJS is `~298 B/node`.
  - **Awaiting approval for `debugmozjs` system packages:** Missing `autoconf2.13`, `lld`, and `nasm` (everything else already installed: `m4`, `g++`, `clang`/`clang++`, `make`, `cmake`, `ninja`, `pkg-config`, `python3` 3.13, `zlib`, `libffi`).

## Unfinished / Pending
- **Remote CI verification:** No GitHub remote configured yet (ask before pushing once added).
- **Live async DNS/HTTP SSRF enforcement (M3 requirement):** Unit policy guards exist and are tested in `sextant-net-policy`, but wiring them into a live `hyper`/`rustls` resolver and redirect client is **unfinished until M3**. **M3 MUST connect only to the checked IP address (pinning resolved IP to prevent DNS rebinding/TOCTOU), and MUST separate user-typed local addresses from requests made by public pages.**
- **Real memory/speed benchmarks:** Current M0 benchmark is a **placeholder** harness benchmark; real per-tab RSS and rendering benchmarks start in M2/M4 on a 4 GB device or cgroup constraint.
- **Remaining M1 items (paused for review):** `JsEngine` trait, IPC OS pipe/socket transport + fuzzing, M6 isolated-world spike, M8 QuickJS + WAMR spike.

## Next Steps (after review)
1. Define `JsEngine` trait and decouple `sextant-dom-gc` behind it.
2. Add IPC OS transport + initial fuzz target.
3. Run small spikes for M6 (MV2 isolated worlds) and M8 (QuickJS + WAMR).
