# ADR-0004: Licensing and Security Policy

## Status
Proposed

## Context
The project links MPL-2.0 crates (`stylo`, `mozjs`) and may later link FFmpeg (which has LGPL and GPL build options). Security must never be traded for speed.

## Decision
- Workspace license is proposed as **MPL-2.0** (file-level weak copyleft, compatible with `stylo` and `mozjs`). User confirmation is requested before locking any GPL or restrictive dependency.
- FFmpeg must be built in an **LGPL-only** configuration unless the user explicitly approves GPL codecs.
- Enforce `clippy::undocumented_unsafe_blocks = "deny"` and `unsafe_code = "warn"` workspace-wide.
- Block private/local network addresses on all web-initiated download targets and redirect hops via `blitz-net-policy`.

## Consequences
- Clear audit trail for every `unsafe` block and license decision.
- Zero silent security or license regressions.
