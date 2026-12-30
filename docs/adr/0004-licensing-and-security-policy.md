# ADR-0004: Licensing and Security Policy

## Status
Accepted (approved by user on 2026-12-30)

## Context
The project links MPL-2.0 crates (`stylo`, `mozjs`) and may later link FFmpeg (which has LGPL and GPL build options). Security must never be traded for speed.

## Decision
- Workspace license is **MPL-2.0** (file-level weak copyleft, compatible with `stylo` and `mozjs`).
- FFmpeg must be built in an **LGPL-only** configuration (no `--enable-gpl`, no `--enable-nonfree`) with third-party notices and LGPL relinking/source obligations documented in `THIRD_PARTY_NOTICES.md`.
- Enforce `clippy::undocumented_unsafe_blocks = "deny"` and `unsafe_code = "warn"` workspace-wide.
- Block private/local network addresses on all web-initiated download targets, DNS resolution results, and redirect hops via `sextant-net-policy`.

## Consequences
- Clear audit trail for every `unsafe` block and license decision.
- Zero silent security or license regressions.
