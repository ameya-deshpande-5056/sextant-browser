# NEEDS_HUMAN — Decisions & Permissions Waiting on You

Last updated: 2026-12-30

## 1. Install System Packages for Source-Built `debugmozjs` + GC Zeal (`M1-03`)
- **Why needed:** The prebuilt `mozjs_sys v153.9.0-1` archive does not export `JS_SetGCZeal` or debug assertions. Compiling SpiderMonkey from source with `debugmozjs` requires system packages not currently installed.
- **Exact missing packages:** `autoconf2.13`, `lld`, `nasm` (already installed: `m4`, `g++`, `clang`/`clang++`, `make`, `cmake`, `ninja`, `pkg-config`, `python3` 3.13.16, `zlib`, `libffi`).
- **Command (sudo requires a password in non-interactive shell):**
  ```bash
  sudo apt-get update && sudo apt-get install -y --no-install-recommends autoconf2.13 lld nasm
  ```
- **Options:**
  - **(A, Recommended)** Run the install command (or approve me to run it) so we can execute `debugmozjs` GC zeal tests locally and in CI.
  - **(B)** Defer `debugmozjs` GC zeal to a dedicated Linux CI runner image.
- **Impact while waiting:** Non-blocking for other M1 items; `M1-03` is marked `blocked_human` / **untested**.

## 2. Add a GitHub Remote for Cross-Platform Desktop CI (`M0-01`)
- **Why needed:** `.github/workflows/ci.yml` targets `ubuntu-latest`, `windows-latest`, and `macos-latest`, but no git remote is configured yet.
- **Note:** Once you add a remote, I will **ask before pushing** and then verify CI is green on all three desktop platforms.
- **Impact while waiting:** Windows and macOS CI jobs are **untested**.
