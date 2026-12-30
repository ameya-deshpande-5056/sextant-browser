# Sextant Browser

Sextant is an experimental Rust web browser engine — its own DOM, layout, painting, and JavaScript pipeline — and it is not safe for everyday browsing. Do not use it with personal data or untrusted websites.

## Status

M0 and M1 are complete and tested. M2 (render local HTML and CSS) is partial. M3 through M10 are planned and not started.

**Works now (tested on `main`):** `sextant-core`, `sextant-net-policy`, `sextant-ipc` (bounded SXPC framing, 150k frame fuzz), `sextant-dom-gc` (archived Design A reference), `sextant-dom-arena` (Design B, Rust-owned arena, lazy wrappers, 0 `unsafe`), `sextant-js-engine` (`JsEngine` trait with SpiderMonkey and QuickJS backends, isolated worlds, 6/6 contract tests), `sextant-wasm-bridge` (JIT-less fuel-metered `wasmi` spike). Full workspace: `cargo test -j 2 --workspace` exits 0.

**Partial:** `sextant-render` (full Stylo `TNode`/`Stylist` cascade, Parley text shaping, custom block/flex/inline/position/float/table layout, `vello_cpu` rasterizer, `winit` window; golden screenshot tests 3/3, selected WPT-style cases 12/12, layout feature tests 15/15, pinned upstream WPT subset 16 pass / 0 fail / 4 skip, four X11 `sextant-view` screenshots; CSS Grid, images, row-group and full collapse conflict table rules, remaining anonymous table fixup edge cases, overflow clipping, and browser chrome missing), `sextant-html` (`html5ever` → arena, foster parenting, `<template>`; streaming parse missing), `sextant-layout` (legacy inline-style → `DisplayList`, superseded by `sextant-render`), `sextant-browser` (headless MV2 → pinned-IP HTTP → HTML → layout → tab unload pipeline; no window or JS yet), `sextant-net` (sync pinned-IP `TcpStream` HTTP), `sextant-security` (pure SOP, CORS, mixed-content, cookies, CSP functions; no live loader enforcement), `sextant-tabs` (in-memory unload/restore), `sextant-extensions` (MV2 manifest validation, match patterns, `onBeforeRequest`), `sextant-downloads` (planner, validator, queue, HLS, `PartFile`, sniff core).

**Experimental (one-time milestone-order exception):** `sextant-view` `https://` preview — cert-validated HTML plus linked CSS fetch with pinned-IP connect, redirect and size limits; no JS, cookies, or forms; live remote TLS fetch untested offline.

**Planned (M3–M10):** async networking (`hyper`/`rustls`/`quinn`), images, links, history; JavaScript, DOM, events, timers, `fetch`, storage, WebAssembly; sandboxing and site isolation; MV2 extensions ending with uBlock Origin; download manager; media, canvas, WebGL, accessibility; Windows, macOS, Android, iOS releases.

See [STATUS.md](STATUS.md) and [BACKLOG.md](BACKLOG.md) for milestone detail; [docs/audits/M2-AUDIT.md](docs/audits/M2-AUDIT.md) for the M2 audit.

## Screenshot

![Flex row rendered by Sextant](crates/render/tests/golden/flex_color_grid.png)

Real output from the current build: a flex row of three colored boxes produced by `sextant-render` (Stylo → Parley → layout → `vello_cpu`) and captured by the golden-screenshot test (`screenshot_refs`, 3/3 passing).

Real `sextant-view` windows captured on X11 (`DISPLAY=:0`) from the compiled desktop binary:

| Article | Dashboard |
|---|---|
| ![Article page](docs/screenshots/article.png) | ![Dashboard page](docs/screenshots/dashboard.png) |
| ![Table page](docs/screenshots/table.png) | ![Layout lab page](docs/screenshots/layout-lab.png) |

Source pages are in `examples/pages/`. Wayland capture is untested.

## Supported platforms

| Platform | Status |
|---|---|
| Linux x86_64 | Tested locally (default toolchain `stable-x86_64-unknown-linux-gnu`, `rustc 1.97.1`); CI job `ubuntu-latest` defined but not yet run remotely |
| Windows | Targeted (CI job in `.github/workflows/ci.yml`, untested — CI has not run remotely yet) |
| macOS | Targeted (CI job defined, untested) |
| Android | Targeted, untested |
| iOS | Targeted (sideloaded, JIT-less single-process fallback), untested |

## Prerequisites

- Rust toolchain: `stable` (default; `rustup default stable`).
- Linux system packages (SpiderMonkey source build and sanitizer runs): `autoconf2.13`, `lld`, `nasm`, `llvm`, `libclang-dev`.
- Memory: about 9.6 GiB RAM, no swap. Every build/test below uses `-j 2`.

## Build, run, test

Run these from a clean checkout:

```bash
# Format check
cargo fmt --all -- --check

# Lint one crate (low-RAM)
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo clippy -j 2 -p sextant-render --lib --bins

# Build everything
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo build -j 2 --workspace

# Run the full test suite
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 --workspace

# Render crate only (golden screenshots + selected WPT-style cases)
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render

# JS engine contract tests (QuickJS + SpiderMonkey)
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-js-engine

# Launch the interactive viewer window (X11 tested; Wayland untested)
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo run -j 2 -p sextant-render --bin sextant-view -- path/to/file.html
```

Only regenerate `crates/render/tests/golden/*.png` when intentionally changing rendering output:

```bash
SEXTANT_UPDATE_GOLDEN=1 CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render --test screenshot_refs
```

AddressSanitizer + LeakSanitizer tests (Rust side; pinned nightly; C/C++ internals uninstrumented):

```bash
BINDGEN_EXTRA_CLANG_ARGS="-isystem /usr/lib/llvm-18/lib/clang/18/include" \
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" \
RUSTFLAGS="-Zsanitizer=address" \
cargo +nightly-2026-12-01 test -j 2 -p sextant-dom-arena --test design_b_quickjs --target x86_64-unknown-linux-gnu
```

## Architecture

- HTML: `html5ever` → our DOM (`sextant-dom-arena`, Rust-owned arena, lazy wrappers, 0 `unsafe`; ADR-0006).
- CSS: `stylo` `TNode`/`TElement`/`Stylist` matching, cascade, inline styles, origins and `!important` over our DOM (M2-06 done).
- Layout: custom layout engine (block/flex/inline/position/floats/tables) with `parley` text shaping; `taffy` remains a dependency for style types.
- Paint: `vello_cpu` CPU rasterizer producing pixmap/PNG output; `softbuffer` window via `winit` (`sextant-view`). GPU `vello`/`wgpu` planned.
- JavaScript: `JsEngine` trait; SpiderMonkey (`mozjs`) primary backend, QuickJS (`rquickjs`) secondary; isolated worlds per content process.
- IPC: bounded framed `SXPC` v1 over Unix socket pairs; sandboxed content and extension processes; site isolation goal.
- Network: `sextant-net-policy` pinned-IP connect, private/loopback blocking, redirect re-check, replay safety.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/adr/](docs/adr/), and [docs/MISSION.md](docs/MISSION.md).

## Contributing

See [AGENTS.md](AGENTS.md) (entry point, reading order, toolchain, low-RAM settings, hard rules), [AUTONOMY.md](AUTONOMY.md), and [HANDOFF.md](HANDOFF.md). Work in milestone order from [BACKLOG.md](BACKLOG.md); write tests first; implement on a feature branch; run format, clippy, and the full workspace test suite before committing; keep documents in sync in the same commit; unfinished commits are marked `WIP` and never merged. A fresh-context reviewer agent checks every diff before merge. Never delete, skip, or weaken a test, benchmark, or lint. No secrets, tokens, or personal data in the repository. Keep this file accurate: update `README.md` in the same commit as any change to features, setup, or status, and check it at each milestone.

## Security reporting

There is no published security policy yet. Treat all web content, extensions, and downloads as hostile. Report security concerns through the repository once a remote is configured (see [NEEDS_HUMAN.md](NEEDS_HUMAN.md)); do not post vulnerabilities publicly. Every `unsafe` block must carry a `// SAFETY:` justification (`clippy::undocumented_unsafe_blocks` is `deny`).

## License

Workspace license: **MPL-2.0**. No `LICENSE` file is checked in yet; the crate manifest declares `MPL-2.0`. Third-party notices and license obligations (including the planned LGPL-only FFmpeg in M9) are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).