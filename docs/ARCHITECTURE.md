# Architecture — `sextant-browser`

## Goals
- Own DOM, Web APIs, integration, and process model in Rust.
- Reuse mature libraries for solved problems; do not fork Chromium, Gecko, or WebKit.
- Target Linux, Windows, macOS, Android, and iOS (sideloaded, JIT-less).
- Run smoothly with multiple tabs on 4 GB devices.
- Treat all web content, extensions, and downloaded files as hostile.

## Process Model

```mermaid
flowchart LR
    UI["Browser Main Process\n(winit + egui, tab manager,\nnetwork stack, storage, download manager)"]
    C1["Content Process (Site A)\n(DOM + JS engine + layout + paint)"]
    C2["Content Process (Site B)\n(DOM + JS engine + layout + paint)"]
    EXT["Extension Process (MV2)\n(background pages, browser.* APIs)"]

    UI <-->|"Bounded IPC (SXPC)\nOS sandboxed"| C1
    UI <-->|"Bounded IPC (SXPC)\nOS sandboxed"| C2
    UI <-->|"Bounded IPC (SXPC)\nOS sandboxed"| EXT
```

- **Browser Main Process:** Owns the window (`winit`/`egui`), tab lifecycle and unloading, SQLite storage, cookie jar, certificate validation (`rustls`), shared network stack (`hyper`/`rustls`/`quinn`), and the built-in download manager.
- **Content Processes:** Sandboxed per site/origin (site isolation goal). Run HTML/CSS parsing, DOM, selected JS engine (`mozjs` or `rquickjs`), layout, and display-list generation.
- **Extension Process:** Sandboxed MV2 extension host providing `browser.*` APIs, isolated background pages, permission checks, and mediated `webRequest` hooks via IPC.
- **iOS Single-Process Fallback:** Because iOS restricts spawning arbitrary child processes and forbids writable+executable JIT pages, iOS runs in single-process mode with JIT disabled (`RuntimeConfig::default_for(Platform::Ios, _)`).

## Rendering & Layout Pipeline
1. **HTML parsing:** `html5ever` streams bytes into our own DOM tree.
2. **CSS styling:** `stylo` computes cascaded and computed styles.
3. **Layout:** `taffy` handles Flexbox, Grid, and Block; `parley` handles text shaping and line layout; our own layout code fills gaps (inline formatting contexts, tables, floats, stacking contexts).
4. **Painting:** `vello` (GPU 2D via `wgpu`), with Skia evaluated as a fallback if platform/driver gaps or memory pressure require it.
5. **Accessibility:** `accesskit` exposes the semantic accessibility tree generated from DOM + layout.

See [ADR-0001](adr/0001-blitz-and-rendering-stack.md) for the Blitz evaluation.

## JavaScript Engine Abstraction & WebIDL
- A dedicated `JsEngine` trait decouples the DOM and Web APIs from the JS VM.
- **Primary backend:** SpiderMonkey (`mozjs`), chosen for web compatibility, Test262 coverage, and built-in WebAssembly.
- **Secondary backend:** QuickJS (`rquickjs`), chosen for small footprint, fast startup, and clean JIT-less execution; paired with WAMR (`wasm-micro-runtime`) for WebAssembly.
- **User setting:** JS engine choice is applied per new content process.
- **JIT policy:** Enabled by default on desktop and Android; disabled on iOS and in low-memory mode.
- **WebIDL:** Bindings generated from standard WebIDL definitions to keep the DOM/API surface consistent across both JS engines and support fuzzing.

## Built-in Download Manager (modelled on qtIDM)
Runs in the **main browser process**, sharing the browser's `hyper`/`rustls`/`quinn` network stack:
- Segmented downloads with dynamic splitting.
- Resume with `ETag` / `Last-Modified` validation.
- Single-connection fallback and exponential backoff.
- `.part` temporary files with integrity verification before atomic rename.
- Download queues, scheduling, and parallel HLS segment fetching.
- **Strict safety invariants:**
  - Never replay `POST` or one-time requests (`sextant-net-policy::check_replay_safe`).
  - Block private/local network addresses on every resolved IP including after redirects (`sextant-net-policy::check_download_target`).

## Security Model
Security is never traded for speed:
- Same-origin policy, CORS, CSP, cookie rules, certificate validation, and mixed-content blocking are implemented alongside the features they protect.
- Hostile-input framing: all IPC frames are magic/version/size-validated (`sextant-ipc`).
- Fuzzing targets for parsers, IPC, and WebIDL bindings.
- `unsafe` blocks are warned workspace-wide and `clippy::undocumented_unsafe_blocks` is denied.

## 4 GB Memory Strategy
- Track per-tab RSS from M0 using `sextant_core::current_rss_bytes()` (and platform equivalents later).
- Aggressive background tab unloading: persist URL, navigation history, and scroll position; destroy DOM/JS heap/GPU buffers; restore transparently on tab activation.
- Shared read-only caches (fonts, TLS roots) in the main process where safe.
- Low-memory mode automatically disables JIT and caps per-process caches and concurrent download/decoder budgets.
