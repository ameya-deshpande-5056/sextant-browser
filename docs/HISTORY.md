# History & Failed Approaches — `sextant-browser`

A concise log of decisions, rejected approaches, and bugs resolved so `STATUS.md` stays short (<150 lines).

## Naming & Reference Check
- **Vesper rejected:** Serious GitHub browser conflicts (`Anish94-dev/Vesper`, `True-Utopian/vesper-antidetect-browser`) and `vesper` taken on crates.io.
- **Sextant selected:** No browser/web-engine conflict on crates.io or GitHub (only unrelated `FriendsOfKubernetes/sextant`).
- **`/home/ameya/qtIDM`:** MIT License (Copyright (c) 2026 qtIDM contributors). Architectural reference only for M7; zero C++/Qt code copied.

## Failed Approaches & Resolutions
- **`std::mem::forget(engine)` in SpiderMonkey tests:** Caused `pthread_mutex_destroy failed` + `SIGSEGV` on process exit. Fixed by switching to `harness = false` and explicitly dropping `JSEngine` cleanly.
- **`O(N²)` `Document::append_child`:** `children.contains()` caused `1,221 ms` at 100k nodes. Replaced with `O(1)` `old_parent == Some(parent)` check (`9.81 ms`).
- **QuickJS bare `WeakRef` wrapper cache:** Dropped child wrappers while parent stayed alive. Fixed with traced `neighbors` vector on `DomWrapper`; `removeChild` and reparenting sever old neighbor edges.
- **Missing `objectMovedOp` / drop-order in `debugmozjs` zeal 14:** Compacting GC caught stale `state.wrappers[id]` pointers and `BridgeState` dropped after `Runtime`. Fixed; zeal mode 2 (freq 10) and mode 14 (freq 10 & freq 1) all pass 5/5.
- **`Box<Heap<*mut JSObject>>` in `SpiderMonkeyEngine`:** Not a GC root; caused `SIGSEGV` in `isolated_world_suite`. Replaced with `Box<Value>` rooted via `AddRawValueRoot` and unrooted via `RemoveRawValueRoot` in `Drop`.
- **ASan/LSan `mozjs_sys` build failures:** Missing prebuilt debug archive, `llvm-objdump`, and `libclang.so` (user installed `llvm` and `libclang-dev`). GCC 13 `xmmintrin.h` collision fixed via `BINDGEN_EXTRA_CLANG_ARGS="-isystem /usr/lib/llvm-18/lib/clang/18/include"`. 12 truncated 0-byte `.o` files after restart deleted and rebuilt with `make -j2`.
- **`parley 0.14.0` + `mozjs_sys v153.9.0-1` conflict:** `parley 0.14.0` requires `icu_normalizer ^2.4.0`, conflicting with `mozjs_sys`'s pinned `icu_capi =2.1.2` (`icu_normalizer ~2.1.1`). Resolved by pinning `parley = "0.7.0"`.
- **Stylo `to_css` + `taffy 0.17.0` empty-element measure closure:** `compute_layout_with_measure` called the closure on empty elements (`node_context == None`); returning `LayoutOutput::HIDDEN` zeroed widths/heights. Fixed to return `LayoutOutput::from_outer_size(inputs.known_dimensions.unwrap_or(0.0))`.
- **Stylo shorthand expansion (`border`, `gap`):** Stylo expands `border` into `border-*-width`/`border-*-color` and `gap` into `column-gap`/`row-gap`. Added longhand handlers in `crates/render/src/style.rs`.
- **Non-ASCII hex slicing panic in `parse_color`:** Caught by M2-04 review (`93585cfe`): `<div style="color: #aé"></div>` panicked on byte slice `&hex[1..2]`. Fixed with `if !hex.is_ascii() { return None; }` + regression test (`0adab79`).
- **Unbounded framebuffer size in `window.rs`:** Caught by M2-04 review (`93585cfe`): clamping `Pixmap` to `u16::MAX` while resizing `softbuffer::Surface` to unclamped dimensions risked stride skew and ~17 GB allocation. Fixed with `MAX_FRAMEBUFFER_DIM = 4096` applied to both (`0adab79`).
- **Naive shrink-to-fit in `layout_table_rows` (`feat/m2-table-shrink-to-fit`, discarded):** Shrinking `col_w` inside `layout_table_rows` alone left the outer `<table>` box stretched to containing-block width (`384 px`) in `layout_node`, exposing `table { background: red; }` in `upstream_background_clip_001_has_no_red_pixels` (8,960 red pixels) and failing 3 anonymous-table tests (`bare_table_cell_is_wrapped_in_anonymous_row_and_table`, `adjacent_bare_table_cells_share_anonymous_table_row_with_separate_borders`, `bare_table_row_with_cells_is_wrapped_in_anonymous_table`) that assert the current fill-width geometry. Proper shrink-to-fit requires sizing the outer table box in `layout_node` and updating anonymous-table test expectations together.
