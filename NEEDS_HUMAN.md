# NEEDS_HUMAN — Decisions & Permissions Waiting on You

Last updated: 2026-12-30

## 1. Push Local `main` for Cross-Platform Desktop CI (`M0-01`)
- **Why needed:** `origin` is configured (`origin/main` at `5c78b5a`), and local `main` is **74 commits ahead** (`76f3976`). I have **not** pushed without your permission.
- **Options:**
  - **Recommended:** Approve pushing local `main` to `origin/main` so `.github/workflows/ci.yml` runs on `ubuntu-latest`, `windows-latest`, and `macos-latest`.
  - Or review locally first and push manually.
- **Impact while waiting:** Windows and macOS CI jobs remain **untested**.

## 2. Optional Feedback on M2 Desktop Chrome Screenshots (`UI_DESIGN.md`)
- Real X11 screenshots exist in `docs/screenshots/`: `chrome-article.png`, `chrome-article-dark.png`, `chrome-article-high-contrast.png`, and `chrome-multitab.png` (plus 4 viewport-only captures). Feedback welcome before M3/UI expansion.

## 3. Retire Legacy `sextant-layout`?
- `Browser::navigate_url_scene` now uses `sextant-render` (Stylo + Parley + custom layout + PNG/JPEG/WebP/SVG). `sextant-layout` only backs legacy `Browser::navigate_url`. Recommend keeping it until M2 exits audit or removing it once you approve dropping the legacy API.

*(Resolved: concurrent uncommitted edits in `crates/render/src/` — reverted duplicate `style.rs` hunk covered by `232ef08`; `layout.rs` was already clean at commit time. Verified `layout_features` 28/28 and `wpt_upstream` 33 pass / 0 fail / 5 skip.)*

*(Resolved: `M1-03` `debugmozjs` + GC zeal is now **done** and **tested** after installing `llvm` and `libclang-dev`.)*
