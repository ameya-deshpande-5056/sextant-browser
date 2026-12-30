# ADR-0002: Dual JavaScript Engine Abstraction

## Status
Proposed

## Context
Requirement 1 specifies a user-selectable JS engine applied per new content process: SpiderMonkey (`mozjs`) first, QuickJS (`rquickjs`) second. JIT is on by default on desktop and Android, and off on iOS and in low-memory mode.

## Decision
Introduce a `JsEngine` trait in M1 before wiring DOM bindings:
- Engine choice is stored in `sextant_core::RuntimeConfig`.
- SpiderMonkey (`mozjs`) handles its own built-in WebAssembly.
- QuickJS (`rquickjs`) pairs with WAMR for WebAssembly (spiked in M1, implemented in M8).
- WebIDL definitions serve as the single source of truth for bindings across both backends.

## Consequences
- Slightly more upfront trait design in M1.
- Prevents SpiderMonkey-specific types from leaking across the DOM and Web APIs.
