# ADR-0008: Rasterizer Backend (`vello_cpu` for M2, GPU `vello`/`wgpu` in M9)

- **Status:** Accepted
- **Date:** 2026-12-30
- **Milestone:** M2 (GPU evaluation deferred to M9)

## Context
The mission stack specifies Vello for 2D drawing. Two backends exist under `linebender/vello`:
1. **`vello_cpu 0.5.0`** (already integrated in `crates/render`, paired with `softbuffer 0.4.8` in `sextant-view`).
2. **GPU `vello`** (`0.5.1` compatible, latest `0.12.1`; `Apache-2.0 OR MIT`, `rust-version: 1.85`), backed by `wgpu` (`26.0.1`, latest `31.0.1`; `MIT OR Apache-2.0`, `dx12`/`metal`/`gles`/`vulkan`/`wgsl`/`naga`), `vello_shaders`, and `futures-intrusive`.

## Decision
Keep **`vello_cpu 0.5.0` + `softbuffer 0.4.8`** as the primary M2 rasterizer and permanent software fallback. Defer wiring the GPU `vello`/`wgpu` backend to **M9** (alongside canvas, WebGL/ANGLE, and WebGPU).

## Rationale
- **Deterministic testing & CI:** `vello_cpu` produces byte-identical RGBA8 pixmaps for golden screenshots (`screenshot_refs`) and WPT pixel comparisons (`wpt_selected`, `wpt_upstream`) on headless Linux/Windows/macOS runners with no GPU driver required.
- **Shared geometry stack:** Both `vello_cpu` and GPU `vello` come from `linebender/vello` and share `peniko` / `kurbo` / `vello_common`. Our flat `SceneItem` representation (`FillRect`, `StrokeBorder`, `BorderSides`, `DrawGlyphRun`, `PushClip`/`PopClip`, `DrawImage`) isolates rasterization cleanly in `crates/render/src/raster.rs`.
- **Low-RAM development constraint:** The current build host has ~9.6 GiB RAM and no swap. Adding `wgpu` + `naga` + `vello_shaders` significantly increases compile/link memory and build time without unblocking M2 HTML/CSS layout, table, or WPT correctness.
- **4 GB device & fallback safety:** A pure-CPU rasterizer is required long-term anyway for devices with broken/unavailable GPU drivers, software-rendered CI, and low-VRAM environments.

## Upgrade Plan (M9)
1. Behind a Cargo feature flag (`gpu-vello`) in `crates/render`, add a `vello` + `wgpu` backend consuming the same `RenderScene` items.
2. Benchmark frame time and RSS memory against `vello_cpu` on desktop (Linux Vulkan, Windows DX12, macOS Metal) and mobile targets.
3. Fall back automatically to `vello_cpu` when no hardware adapter is available or surface creation fails.
4. Keep `cargo test` golden/WPT suites on `vello_cpu` for deterministic CI, and add an opt-in GPU parity test.

## Rejected Options
- **Enable `vello`/`wgpu` unconditionally in M2:** Unnecessarily slows builds and risks OOM on no-swap hosts, complicates headless CI, and pulls `vello_shaders`/`naga` before M2 layout correctness is complete.
- **Replace Vello with Skia now:** Heavy C++ build dependency (`skia-safe`) not justified while `vello_cpu` passes all M2 tests cleanly.
