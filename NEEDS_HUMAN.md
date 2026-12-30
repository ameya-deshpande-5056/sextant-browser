# NEEDS_HUMAN — Decisions & Permissions Waiting on You

Last updated: 2026-12-30

## 1. Add a GitHub Remote for Cross-Platform Desktop CI (`M0-01`)
- **Why needed:** `.github/workflows/ci.yml` targets `ubuntu-latest`, `windows-latest`, and `macos-latest`, but no git remote is configured yet.
- **Note:** Once you add a remote, I will **ask before pushing** and then verify CI is green on all three desktop platforms.
- **Impact while waiting:** Windows and macOS CI jobs are **untested**.

*(Resolved: `M1-03` `debugmozjs` + GC zeal is now **done** and **tested** after installing `llvm` and `libclang-dev`.)*
