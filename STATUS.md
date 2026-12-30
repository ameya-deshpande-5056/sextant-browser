# blitz-browser — STATUS

Last updated: 2026-12-30

## Current Phase
- **M0 (complete locally; pending remote CI run):** Repository, CI workflow, architecture document, stack evaluation, ADRs, foundational crates, acceptance tests, and baseline benchmark.
- **Next milestone: M1** — Prototype SpiderMonkey GC + DOM object lifetimes, `JsEngine` trait, process IPC transport, plus small spikes for M6 (MV2 isolated worlds) and M8 (QuickJS + WAMR).

## Completed
- Initialized git repository and Cargo workspace (`blitz-core`, `blitz-ipc`, `blitz-net-policy`) with strict lints (`unsafe_code = "warn"`, `clippy::undocumented_unsafe_blocks = "deny"`, `unwrap_used = "warn"`).
- Evaluated `DioxusLabs/blitz` and verified current crates.io versions/licenses in [docs/STACK_EVALUATION.md](docs/STACK_EVALUATION.md).
- Wrote architecture document ([docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)) and ADRs (`0001`–`0005` under `docs/adr/`).
- Added desktop CI workflow (`.github/workflows/ci.yml`) covering `ubuntu-latest`, `windows-latest`, and `macos-latest`, format/clippy, tests, and baseline benchmark.
- Implemented foundational tested crates:
  - `blitz-core`: `JsEngineKind`, `Platform`, `ProcessRole`, `RuntimeConfig` (desktop/Android JIT on, iOS & low-memory JIT off, iOS single-process), Linux RSS helper (`current_rss_bytes`).
  - `blitz-ipc`: bounded, versioned binary frame encoder/decoder (`BZPC`, v1, 16 MiB cap).
  - `blitz-net-policy`: private/local/link-local/IPv4-mapped IPv6 blocking, `http`/`https` download scheme allowlist, `GET`/`HEAD` replay-safety check (never replays `POST`).
- Verified locally on Linux (`rustc 1.97.1`): `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (14 passed, 0 failed), and release baseline benchmark:
  - IPC framing round-trip (1..=256 B, `black_box`): 100,000 ops in `1.370205ms` (`72,981,780 ops/s`)
  - Baseline process RSS (Linux): `1936 KiB` before, `2008 KiB` after.

## Decisions
- **ADR-0001 (Proposed):** Reuse Blitz's underlying crates (`html5ever`, `stylo`, `taffy`, `parley`, `vello`, `accesskit`) rather than blindly adopting `blitz-dom`, so our DOM stays compatible with SpiderMonkey GC and dual JS engines.
- **ADR-0002 (Proposed):** Dual JS engine trait (`JsEngine`), SpiderMonkey (`mozjs`) first and QuickJS (`rquickjs`) second; per-process JIT policy.
- **ADR-0003 (Proposed):** Multi-process IPC architecture with bounded `BZPC` framing; single-process fallback on iOS.
- **ADR-0004 (Proposed):** Workspace license proposed as **MPL-2.0** (matching `stylo`/`mozjs`). Flagged FFmpeg LGPL/GPL build config for user approval before adopting.
- **ADR-0005 (Proposed):** Main-process download manager modelled on `/home/ameya/qtIDM`, sharing the browser network stack with mandatory SSRF and no-POST-replay guards.

## Open Problems / Questions for User
1. **License confirmation:** Confirm **MPL-2.0** for the workspace, and confirm **LGPL-only** FFmpeg builds (no GPL codecs) when we reach M9.
2. **Remote CI:** No git remote is configured yet; push to GitHub when ready so `windows-latest` and `macos-latest` CI jobs actually execute.
3. **M1 Risks:** Cross-compiling `mozjs` for iOS/Android & JIT-less mode, and Rust/SpiderMonkey GC lifetime integration.
4. **4 GB real-device baseline:** Current RSS (`~2 MiB`) is only the empty M0 harness; real per-tab RSS targets will be set once M2/M4 render pages on a 4 GB device or cgroup constraint.

## Next Steps (M1)
1. Define M1 acceptance tests first (`JsEngine` trait contract, GC-traceable DOM cycle collection, IPC process round-trip, isolated-world spike for M6, WAMR/QuickJS spike for M8).
2. Add `crates/js-engine` trait and mock/QuickJS spike, then SpiderMonkey (`mozjs`) lifetime prototype.
3. Expand `blitz-ipc` with an actual OS pipe/socket transport and fuzz target.
