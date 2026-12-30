# blitz-browser — STATUS

Last updated: 2026-12-30

## Current Phase
- **M0 (local baseline complete; awaiting rename choice + GitHub remote CI).**
- **Paused before M1:** Waiting for user to pick a new project/crate name (to avoid confusion with `DioxusLabs/blitz`).

## Approved Decisions
- **Workspace license:** **MPL-2.0** (approved 2026-12-30).
- **FFmpeg (M9):** **LGPL-only** build (no `--enable-gpl`, no `--enable-nonfree`). Obligations documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [ADR-0004](docs/adr/0004-licensing-and-security-policy.md).
- **GitHub remote rule:** Once the user adds a GitHub remote, **ask before pushing**, then verify CI is green on Linux, Windows, and macOS.

## Completed
- Initialized git repository and Cargo workspace (`blitz-core`, `blitz-ipc`, `blitz-net-policy`) with strict lints (`unsafe_code = "warn"`, `clippy::undocumented_unsafe_blocks = "deny"`, `unwrap_used = "warn"`).
- Evaluated `DioxusLabs/blitz` and verified current crates.io versions/licenses in [docs/STACK_EVALUATION.md](docs/STACK_EVALUATION.md).
- Documented architecture ([docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)), ADRs (`0001`–`0005`), and third-party/LGPL notices ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)).
- Added desktop CI workflow (`.github/workflows/ci.yml`) for `ubuntu-latest`, `windows-latest`, and `macos-latest`.
- Added unit tests for `blitz-net-policy::check_resolved_addrs` and `RedirectHopGuard` proving private/local/link-local/IPv4-mapped IPv6 addresses are blocked across DNS answers (including mixed public+private records) and redirect hops (plus scheme changes and hop limits).
- Inspected `/home/ameya/qtIDM` (MIT License) for M7 download manager architecture patterns.
- **Placeholder benchmark (harness only — NOT real browser/tab benchmarks):**
  - IPC framing round-trip (1..=256 B, `black_box`): 100,000 ops in `1.370205ms` (`72,981,780 ops/s`)
  - Empty-process RSS (Linux): `1936 KiB` before, `2008 KiB` after.

## Unfinished / Pending
- **Project & crate rename:** Waiting for user selection from 3 suggested names before starting M1.
- **Remote CI verification:** No GitHub remote configured yet (ask before pushing once added).
- **Live async DNS/HTTP SSRF enforcement:** Unit policy guards exist and are tested in `blitz-net-policy`, but wiring them into a live `hyper`/`rustls` resolver and redirect client is **unfinished until M3**.
- **Real memory/speed benchmarks:** Current benchmark is a **placeholder**; real per-tab RSS and rendering benchmarks start in M2/M4 on a 4 GB device or cgroup constraint.

## Next Steps (after user chooses new name)
1. Rename project, directory/docs, and crates across workspace; update CI & `STATUS.md`.
2. Start **M1** with tests written first — prioritizing the **SpiderMonkey (`mozjs`) DOM lifetime prototype** surviving forced GC without leaks or use-after-free, plus `JsEngine` trait, IPC transport, and small M6/M8 spikes.
