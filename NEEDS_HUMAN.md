# NEEDS_HUMAN — Decisions & Permissions Waiting on You

Last updated: 2026-12-30

## 1. Install `libclang-dev` to Finish `debugmozjs` + GC Zeal (`M1-03`)
- **Progress:** SpiderMonkey C++ (`debugmozjs`, `mozjs_sys v153.9.0-1`) **finished compiling cleanly** with `-j2` and is cached in `target/debug/build/mozjs_sys-44477afe4a3bf0d4/out/build/`.
- **Why needed:** At the final binding-generation step, `bindgen 0.72.1` could not find `libclang.so` (verified no `libclang*.so*` under `/usr/lib`, `~/.local`, or `~/.rustup`).
- **Command:**
  ```bash
  sudo apt-get install -y --no-install-recommends libclang-dev
  ```
- **Next command once installed:**
  ```bash
  CARGO_BUILD_JOBS=2 MAKEFLAGS="-j2" SEXTANT_GC_ZEAL=2 SEXTANT_GC_ZEAL_FREQ=10 cargo test -j 2 -p sextant-dom-arena --features debugmozjs --test design_b_spidermonkey
  ```
- **Impact while waiting:** `M1-03` remains `blocked_human` / **untested**, and ADR-0006 remains **Provisional**.

## 2. Add a GitHub Remote for Cross-Platform Desktop CI (`M0-01`)
- **Why needed:** `.github/workflows/ci.yml` targets `ubuntu-latest`, `windows-latest`, and `macos-latest`, but no git remote is configured yet.
- **Note:** Once you add a remote, I will **ask before pushing** and then verify CI is green on all three desktop platforms.
- **Impact while waiting:** Windows and macOS CI jobs are **untested**.
