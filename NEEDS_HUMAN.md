# NEEDS_HUMAN — Decisions & Permissions Waiting on You

Last updated: 2026-12-30

## 1. Add a GitHub Remote for Cross-Platform Desktop CI (`M0-01`)
- **Why needed:** `.github/workflows/ci.yml` targets `ubuntu-latest`, `windows-latest`, and `macos-latest`, but no git remote is configured yet.
- **Note:** Once you add a remote, I will **ask before pushing** and then verify CI is green on all three desktop platforms.
- **Impact while waiting:** Windows and macOS CI jobs are **untested**.

## 2. Concurrent Uncommitted Edits in `crates/render/src/` (`M2`)
- **What appeared:** Uncommitted edits I did not create in:
  - `crates/render/src/style.rs` (+19 lines): duplicate `BackgroundClipMode` definition/field/match (already implemented & committed in `232ef08`), causing `E0428` / `E0119` compile failure.
  - `crates/render/src/layout.rs` (+8/-1 lines): shrink-to-fit intrinsic width for auto-width tables.
- **Options:**
  1. **(Recommended)** Revert the duplicate `style.rs` hunk (already covered by `232ef08` with tests) and test/keep the `layout.rs` shrink-to-fit table hunk if `wpt_upstream` + `layout_features` stay green.
  2. Revert both uncommitted files back to `eddb0a3`.
- **Impact while waiting:** `crates/render` does not compile until the duplicate `style.rs` hunk is resolved; I have left both files untouched per `AGENTS.md` ("Never discard uncommitted work you did not create").

*(Resolved: `M1-03` `debugmozjs` + GC zeal is now **done** and **tested** after installing `llvm` and `libclang-dev`.)*
