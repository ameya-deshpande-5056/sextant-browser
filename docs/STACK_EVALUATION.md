# Stack Evaluation & Blitz Review (M0)

Last verified: 2026-12-30 (via crates.io / upstream docs).

> Note: Versions below reflect crates.io availability at evaluation time. Before adopting each crate in its milestone, pin and lock it in `Cargo.lock` and re-verify license/security advisories (`cargo audit` / `cargo deny`).

| Area | Crate / Library | Verified Version | License | Platform Support | Status / Decision |
|---|---|---|---|---|---|
| HTML/CSS engine eval | `DioxusLabs/blitz` (`blitz-dom`, `blitz-html`, `blitz-traits`) | `0.3.0-beta.x` | MIT OR Apache-2.0 | Desktop, mobile (via `wgpu`/`winit`) | **Partially adopt / learn from.** Excellent reference for wiring `html5ever` + `stylo` + `taffy` + `parley` + `vello` + `accesskit`. Do **not** blindly lock our DOM to `blitz-dom` before verifying SpiderMonkey GC tracing and dual-engine ownership in M1. |
| Windowing | `winit` | `0.30.13` | Apache-2.0 | Linux, Windows, macOS, Android, iOS | **Adopt** |
| Browser UI | `egui` | `0.38.1` | MIT OR Apache-2.0 | Cross-platform | **Adopt** |
| HTML parser | `html5ever` | `0.39.0` | MIT OR Apache-2.0 | Pure Rust, all targets | **Adopt** |
| CSS engine | `stylo` / `style` | `0.25.0` / `0.26.0` | MPL-2.0 | Cross-platform | **Adopt** (matches project MPL-2.0) |
| Layout | `taffy` | `0.17.0` | MIT | Pure Rust, all targets | **Adopt** (add own code for inline/tables/floats) |
| Text layout | `parley` | `0.14.0` | Apache-2.0 OR MIT | Cross-platform | **Adopt** |
| 2D Drawing | `vello` | `0.12.0` | Apache-2.0 OR MIT | Desktop/mobile via `wgpu` | **Adopt** (keep Skia as fallback option; evaluate GPU memory on 4 GB devices) |
| GPU API (WebGPU) | `wgpu` | `31.0.1` | MIT OR Apache-2.0 | Linux, Windows, macOS, Android, iOS | **Adopt** (M9) |
| Accessibility | `accesskit` | `0.24.1` | MIT OR Apache-2.0 | Desktop, mobile | **Adopt** (M9) |
| JS engine (primary) | `mozjs` | `0.29.x` | MPL-2.0 | Desktop strong; Android/iOS require custom cross-compile & JIT-less verification | **Adopt with M1 spike** (highest cross-compile & GC-lifetime risk) |
| JS engine (secondary) | `rquickjs` | `0.15.0` | MIT | Cross-platform, lightweight | **Adopt** (M1 spike, M8 full backend) |
| Wasm (QuickJS / JIT-less) | WAMR (`wamr-rust-sdk`) | upstream | Apache-2.0 WITH LLVM-exception | Cross-platform, interpreter & AOT | **Adopt with M1/M8 spike**; evaluate `wasmi` as pure-Rust fallback if C toolchain friction on iOS is high |
| HTTP | `hyper` | `1.13.1` | MIT | Pure Rust | **Adopt** (M3) |
| TLS | `rustls` | `0.23.49` | Apache-2.0 OR ISC OR MIT | Pure Rust | **Adopt** (M3) |
| QUIC / HTTP/3 | `quinn` | `0.11.12` | MIT OR Apache-2.0 | Pure Rust | **Adopt** (M3) |
| Storage | `rusqlite` | `0.44.0` | MIT | Cross-platform (watch bundled features) | **Adopt** (M4) |
| AV1 | `dav1d` | `0.12.1` | MIT (bindings) | Cross-platform C lib | **Adopt** (M9; verify native lib license: BSD-2-Clause) |
| Media | `ffmpeg-next` | `9.1.0` | WTFPL (bindings) / **LGPL or GPL (FFmpeg lib)** | Cross-platform | **FLAGGED:** Must lock LGPL-only FFmpeg build configuration or ask user before enabling any GPL components. |

## Blitz Evaluation Summary
Blitz proves that `html5ever` + `stylo` + `taffy` + `parley` + `vello` + `accesskit` is a viable, actively maintained Rust stack. However, Blitz is designed as a lightweight native UI renderer without a full browser DOM, tracing JS GC, or multi-process site isolation.

**Decision:**
- In M1, spike DOM object lifetimes with SpiderMonkey GC and the `JsEngine` trait independently.
- In M2, evaluate reusing Blitz's styling/layout glue crates directly vs. adapting its patterns onto our own GC-traceable DOM arena.
