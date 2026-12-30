# AGENTS.md — Entry Point for Sextant Browser

**Sextant** (`sextant-browser`, directory `/home/ameya/blitz-browser`) is a Rust web browser with its own DOM, Web APIs, integration, and process model, targeting Linux, Windows, macOS, Android, and iOS (sideloaded, JIT-less) with smooth multi-tab performance on 4 GB devices. It reuses mature libraries (`html5ever`, `stylo`, `parley`, `taffy`, `vello`/`vello_cpu`, `winit`, `mozjs`, `rquickjs`, etc.) and does not fork Chromium, Gecko, or WebKit.

## Reading Order (fresh session)
1. `AGENTS.md` (this file)
2. [STATUS.md](STATUS.md) — current state, branch, next 3 actions, known gaps
3. [BACKLOG.md](BACKLOG.md) — every task, milestone, status, dependencies, acceptance tests
4. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/adr/](docs/adr/) — design & rejected options (especially [ADR-0006](docs/adr/0006-dom-ownership-model.md))
5. [AUTONOMY.md](AUTONOMY.md) — autonomous loop, quality gates, permissions
6. [UI_DESIGN.md](UI_DESIGN.md) — UI/UX brief, tokens, themes, accessibility
7. [docs/MISSION.md](docs/MISSION.md) — full mission, requirements, security, milestones
8. [NEEDS_HUMAN.md](NEEDS_HUMAN.md) — open items waiting on the human
9. [docs/HISTORY.md](docs/HISTORY.md) — failed approaches & lessons learned
10. [HANDOFF.md](HANDOFF.md) — documentation and handoff rules (tracked in git)

Before trusting any document, check `git status`, `git log -n 10 --oneline`, `git branch -a`, and run the tests. Where documents disagree with the code, fix the documents. **Never discard uncommitted work you did not create.**

## Repository Map
| Path | Role | Milestone / Status |
|---|---|---|
| `crates/core` | `JsEngineKind`, `Platform`, `ProcessRole`, `RuntimeConfig`, `current_rss_bytes()` | M0 (`done`) |
| `crates/net-policy` | IPv4/IPv6/mapped private-IP blocking, DNS fail-closed, `RedirectHopGuard`, replay safety | M0 (`done`) |
| `crates/ipc` | `SXPC` v1 framing, bounded chunked `recv_frame`, Unix socket pair, 150k fuzz | M0/M1 (`done`) |
| `crates/dom-gc` | Design A archived reference (`mozjs 0.29.2`, wrapper-owned DOM) | M1 (`done`, archived) |
| `crates/dom-arena` | Design B (**ADR-0006 Accepted**): Rust-owned arena, lazy wrappers, 0 `unsafe` | M1 (`done`) |
| `crates/js-engine` | `JsEngine` trait + `QuickJsEngine` + `SpiderMonkeyEngine` + isolated worlds | M1 (`done`) |
| `crates/wasm-bridge` | M8 spike: JIT-less fuel-metered `wasmi 2.0.6` | M1 (`done`) |
| `crates/html` | `html5ever 0.40.1` → `sextant-dom-arena` (`<template>`, foster parenting) | M2 (`partial`) |
| `crates/layout` | Legacy `taffy 0.17.0` inline-style layout → flat `DisplayList` | M2 (`partial`) |
| `crates/render` | Stylo `TNode`/`Stylist` cascade + `parley 0.7.0` + custom inline/grid/position/float/table layout + PNG/JPEG/WebP/SVG `<img>` (`image` + `resvg`) + `ui_tokens`/`chrome` + `vello_cpu 0.5.0` + `winit 0.30.13` (`sextant-view`), golden PNGs, selected + pinned upstream WPT, 8 X11 screenshots | M2 (`partial`; see `docs/audits/M2-AUDIT.md`) |
| `crates/browser` | Headless pipeline (MV2 → pinned-IP HTTP → HTML → `taffy` → tab unload) | M2 (`partial`) |
| `crates/net` | Sync pinned-IP `TcpStream` HTTP, `UserTyped` vs `PublicPage`, redirect re-check | M3 (`partial`) |
| `crates/security` | Pure SOP, mixed-content, CORS, cookies, CSP policy functions | M4 (`partial`) |
| `crates/tabs` | In-memory `TabManager` unload/restore & per-tab `RuntimeConfig` | M5 (`partial`) |
| `crates/extensions` | MV2 manifest validation, match patterns, permission-gated `onBeforeRequest` | M6 (`partial`) |
| `crates/downloads` | `SegmentPlanner`, `ResumeValidator`, backoff, `DownloadQueue`, HLS, `PartFile`, sniff | M7 (`partial`) |
| `.github/workflows/ci.yml` | Desktop CI matrix (`ubuntu-latest`, `windows-latest`, `macos-latest`) | M0 (remote CI `untested`) |
| `docs/audits/` | Milestone audit reports (`M1-AUDIT.md`, `M2-AUDIT.md`) | M1, M2 |

## Toolchains & System Packages
- **Default toolchain (all normal builds/tests):** `stable-x86_64-unknown-linux-gnu` (`rustc 1.97.1`). Do not change the default toolchain.
- **Pinned nightly (ASan/LSan only):** `nightly-2026-12-01-x86_64-unknown-linux-gnu` (`rustc 1.102.0-nightly (75a3786af 2026-11-30)`).
- **System packages installed (Linux):** `autoconf2.13`, `lld`, `nasm`, `llvm` (`llvm-objdump` 18.1.3), `libclang-dev` (`libclang-18-dev`, intrinsics at `/usr/lib/llvm-18/lib/clang/18/include`).
- **Cached `debugmozjs` build:** `target/debug/build/mozjs_sys-*/out/build/` (multiple build hashes may exist).
- **Expected warnings:** `sextant-dom-gc`, `sextant-js-engine`, and `sextant-dom-arena`'s FFI test targets emit `unsafe_code` warnings (workspace lint is `warn`; `clippy::undocumented_unsafe_blocks = "deny"`).

## Exact Build, Lint & Test Commands (Low-RAM Mandatory)
The host has **no swap** and ~9.6 GiB available RAM. **Always** constrain development builds/tests to 2 jobs:

```bash
# Format check
cargo fmt --all -- --check

# Clippy (example: non-mozjs crates or specific crate)
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo clippy -j 2 -p sextant-render --lib --bins

# Run tests for rendering crate (golden screenshots + selected WPT)
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render

# Update golden PNGs only when intentionally changing rendering output
SEXTANT_UPDATE_GOLDEN=1 CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-render --test screenshot_refs

# Run JS engine contract tests (QuickJS + SpiderMonkey, harness = false)
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 -p sextant-js-engine

# Run entire workspace test suite (low-RAM)
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo test -j 2 --workspace

# Run Design B ASan + LSan tests (Rust side; C/C++ internals uninstrumented)
BINDGEN_EXTRA_CLANG_ARGS="-isystem /usr/lib/llvm-18/lib/clang/18/include" \
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" \
RUSTFLAGS="-Zsanitizer=address" \
cargo +nightly-2026-12-01 test -j 2 -p sextant-dom-arena --test design_b_quickjs --target x86_64-unknown-linux-gnu

# Launch desktop viewer window (interactive; requires Wayland or X11)
CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" cargo run -j 2 -p sextant-render --bin sextant-view -- path/to/file.html
```

## Key Technical Constraints
- **`parley` pinned to `0.7.0`:** `parley 0.14.0` requires `icu_normalizer ^2.4.0`, which conflicts with `mozjs_sys v153.9.0-1` (`icu_capi =2.1.2` → `icu_normalizer ~2.1.1`).
- **SpiderMonkey single-init rule:** `JS_Init()` / `JS_ShutDown()` allows only one init per process. Tests using SpiderMonkey must use `harness = false` and drop `JSEngine` cleanly before exit.
- **ADR-0006 SpiderMonkey rules:** Implement `ClassExtension::objectMovedOp` for weak/side wrapper tables and drop/unroot all `Heap<*mut JSObject>` / `AddRawValueRoot` entries **before** dropping `Runtime`.

## Permissions (from [AUTONOMY.md](AUTONOMY.md))
- **Allowed without asking:** edit this repository, create branches, commit, run builds and tests, add dependencies under MIT, Apache-2.0, BSD, ISC, or MPL-2.0 after checking maintenance and security advisories.
- **Ask first:** `sudo` or system packages, pushing to any remote, merging to a remote `main`, publishing releases, other licenses, spending money, using credentials, or changing anything outside `/home/ameya/blitz-browser`.

## Hard Rules
- Never emit `GOAL_COMPLETE` until **every** milestone's acceptance tests pass, including platform releases.
- Follow strict milestone order (do not add more M3–M10 code before finishing required earlier milestones).
- Never delete, skip, or weaken a test, benchmark, or lint to pass.
- Label every claim as `tested`, `untested`, or `failed`, with the command and commit that prove it.
- Justify every `unsafe` block with `// SAFETY:` (`clippy::undocumented_unsafe_blocks = "deny"`).
- Never write secrets, tokens, or personal data into the repository.
- Before starting a task, record what you are about to do in `STATUS.md`. Update docs in the same commit as the change they describe. Commit small steps on a feature branch; mark unfinished commits `WIP` and never merge them.
- Before merging any branch to `main`, have a separate fresh-context reviewer agent check the diff.
- At each milestone (and after doc updates), run a **handoff check**: have a fresh agent with no context use only the repository to explain the current state, build, run tests, and name the next task. Fix anything it gets wrong.
