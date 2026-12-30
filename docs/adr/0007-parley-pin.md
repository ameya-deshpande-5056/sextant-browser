# ADR-0007: Pin `parley` to `0.7.0` Due to `icu_normalizer` Conflict With `mozjs_sys`

- **Status:** Accepted (temporary pin; revisit on every `mozjs` upgrade)
- **Date:** 2026-12-30
- **Related crates:** `sextant-render`, `sextant-js-engine`

## Context
`sextant-render` initially targeted `parley 0.14.0` (latest on crates.io on 2026-12-30, `Apache-2.0 OR MIT`).
Cargo resolution failed against the workspace:
- `mozjs v0.29.2` → `mozjs_sys v153.9.0-1` pins `icu_capi = "=2.1.2"`, which requires `icu_normalizer = "~2.1.1"`.
- `parley v0.14.0` → `parley_engine v0.14.0` requires `icu_normalizer = "^2.4.0"`.

Because both share the same semver major (`2.x`), Cargo cannot select both `2.1.1` and `2.4.0` simultaneously in a single workspace dependency graph.

## Decision
Pin `parley = "0.7.0"` (`Apache-2.0 OR MIT`, MSRV `1.83`) in `crates/render/Cargo.toml`.

This version:
- Resolves cleanly with `mozjs_sys v153.9.0-1` (`icu_normalizer v2.1.1`).
- Shares `peniko 0.6.1`, `kurbo 0.13.2`, and `color 0.3.3` with `vello_cpu 0.5.0`.
- Provides `FontContext`, `LayoutContext`, `PositionedLayoutItem::GlyphRun`, and system font discovery via `fontique 0.7.0`.

## Alternatives Considered
1. **Separate workspace / exclude `sextant-render` from root `Cargo.toml`:** Rejected — splits `Cargo.lock`, complicates CI (`cargo test --workspace`), and prevents unified builds of the browser binary that links both `sextant-render` and `sextant-js-engine`.
2. **Fork or patch `mozjs_sys` to upgrade `icu_capi`:** Rejected for now — high maintenance cost and risk of breaking SpiderMonkey's bundled ICU4C/ICU4X FFI invariants.
3. **Disable SpiderMonkey in the workspace:** Rejected — violates the mission requirement that SpiderMonkey (`mozjs`) is the primary JS engine.

## Consequences
- `sextant-render` misses text-layout improvements and bug fixes shipped in `parley 0.8.0`–`0.14.0`.
- M2–M4 rendering code should isolate `parley` behind `crates/render/src/text.rs` (`TextEngine`) so upgrading later touches a single module.

## Plan to Return to a Current Release
1. **Trigger:** Whenever `mozjs` / `mozjs_sys` releases a version with `icu_capi >= 2.4.0` (or allows `icu_normalizer ^2.4.0`), OR if a `parley` bug blocks M2/M4 conformance.
2. **Test upgrade in isolation:** Bump `parley` in `crates/render/Cargo.toml` on a feature branch; verify `cargo check -j 2 --workspace` resolves a single `icu_normalizer`.
3. **Check `vello_cpu` compatibility:** Confirm `peniko`/`kurbo` versions remain compatible with `vello_cpu` (upgrade `vello_cpu` together if needed).
4. **Verify:** Run `screenshot_refs`, `wpt_selected`, upstream WPT subset, and `sextant-js-engine` contract tests with `-j 2`.
5. **Close ADR:** Mark this ADR `Superseded` once `parley` tracks the current release line.
