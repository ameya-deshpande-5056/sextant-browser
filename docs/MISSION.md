# Sextant Browser — Mission

Build a new web browser (**Sextant**, workspace `sextant-browser`) with its own engine in Rust for Linux, Windows, macOS, Android, and iOS. Long-term aim: browse the modern web as capably as Chrome and Firefox while running smoothly with multiple tabs on 4 GB devices.

"Our own engine" means our own DOM, Web APIs, integration, and process model. Reuse mature libraries for solved problems. Do not fork Chromium, Gecko, or WebKit.

## Stack
- Window and UI: `winit`, `egui`
- HTML and CSS: `html5ever`, `stylo`
- Layout and text: `taffy`, `parley`, plus our own code for gaps (inline, tables, floats, etc.)
- Drawing: `vello` (GPU; `vello_cpu` for CPU raster/reference tests), with Skia as fallback
- JavaScript: our own `JsEngine` interface, SpiderMonkey (`mozjs`) first and QuickJS (`rquickjs`) second
- WebAssembly: SpiderMonkey's built-in support; WAMR for QuickJS and JIT-less mode
- Web API bindings: generated from WebIDL
- Networking: `hyper`, `rustls`, `quinn`
- Media and images: FFmpeg (**LGPL-only**), `dav1d`, image libraries
- Storage: SQLite
- Later: ANGLE (WebGL), `wgpu` (WebGPU)
- Accessibility: AccessKit

## Requirements
1. JS engine choice is a user setting, applied per new content process. JIT is on by default on desktop and Android, and off on iOS and in low-memory mode.
2. Manifest V2 extensions (`browser.*` first): background pages, content scripts in isolated worlds, blocking `webRequest`, messaging, permissions, `tabs`, `storage`. uBlock Origin is the compatibility target.
3. Built-in download manager, modelled on `/home/ameya/qtIDM` (MIT license, architectural reference only): segmented and dynamically split downloads, resume with `ETag`/`Last-Modified` validation, single-connection fallback, backoff, `.part` files with verification, queues, scheduling, parallel HLS. Shares browser network stack and runs in main process. Never replay `POST` or one-time requests.
4. Sandboxed content and extension processes, with site isolation as the goal. Single-process on iOS where the OS requires it.
5. Background tabs are unloaded to save memory and restored with URL, history, and scroll position.
6. iOS builds are distributed by sideloading from GitHub. They must work without JIT.

## Security (never traded for speed)
- Treat all web content, extensions, and downloaded files as hostile.
- Implement same-origin policy, CORS, CSP, cookie rules, certificate validation, and mixed-content blocking together with the features they protect.
- Block web pages from reaching private or local network addresses through the download manager, including after redirects, connecting only to the checked IP address.
- Fuzz parsers, IPC, and bindings. Justify every `unsafe` block with `// SAFETY:`.

## Milestones (strict order)
- **M0:** repository, CI, architecture doc, decision records, memory and speed benchmarks
- **M1:** prototype riskiest parts: DOM object lifetimes with SpiderMonkey GC, `JsEngine` interface, process IPC (plus M6/M8 spikes)
- **M2:** render local HTML and CSS
- **M3:** networking, images, links, history, tabs, basic downloads
- **M4:** JavaScript, DOM, events, timers, `fetch`, storage, WebAssembly
- **M5:** sandboxing, site isolation, tab unloading
- **M6:** MV2, ending with uBlock Origin working
- **M7:** full download manager
- **M8:** QuickJS backend and WAMR bridge
- **M9:** media, canvas, WebGL, accessibility, web compatibility
- **M10:** Windows, macOS, Android, and iOS releases

## License
- Workspace license: **MPL-2.0** (approved).
- FFmpeg (M9): **LGPL-2.1+ only** (no `--enable-gpl`, no `--enable-nonfree`). Obligations documented in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).
