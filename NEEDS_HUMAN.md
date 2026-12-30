# NEEDS_HUMAN — Decisions & Permissions Waiting on You

Last updated: 2026-12-30

## 1. Install `llvm` (for `llvm-objdump`) to Finish Source-Built `debugmozjs` + GC Zeal (`M1-03`)
- **Why needed:** `autoconf2.13`, `lld`, and `nasm` are already installed in `/usr/bin/`. SpiderMonkey's `configure` script (`mozjs_sys v153.9.0-1` building from source with `debugmozjs`) failed specifically on missing **`llvm-objdump`**.
- **Command:**
  ```bash
  sudo apt-get install -y --no-install-recommends llvm
  ```
- **What is already wired in-repo:** `sextant-dom-arena` has the `debugmozjs` feature and `JS_SetGCZeal` hook ready (`SEXTANT_GC_ZEAL=2 SEXTANT_GC_ZEAL_FREQ=10`).
- **Options:**
  - **(A, Recommended)** Install `llvm` so `cargo test -p sextant-dom-arena --features debugmozjs --test design_b_spidermonkey` compiles and runs GC zeal.
  - **(B)** Defer `debugmozjs` GC zeal to a dedicated Linux CI runner image.
- **Impact while waiting:** Non-blocking for other milestones; `M1-03` remains `blocked_human` / **untested**, and ADR-0006 remains **Provisional**.

## 2. Add a GitHub Remote for Cross-Platform Desktop CI (`M0-01`)
- **Why needed:** `.github/workflows/ci.yml` targets `ubuntu-latest`, `windows-latest`, and `macos-latest`, but no git remote is configured yet.
- **Note:** Once you add a remote, I will **ask before pushing** and then verify CI is green on all three desktop platforms.
- **Impact while waiting:** Windows and macOS CI jobs are **untested**.
