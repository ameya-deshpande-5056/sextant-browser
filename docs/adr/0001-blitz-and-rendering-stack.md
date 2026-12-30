# ADR-0001: Blitz Evaluation and Rendering Stack

## Status
Proposed

## Context
The mission requires reusing mature Rust libraries for HTML/CSS parsing, layout, text, and painting (`html5ever`, `stylo`, `taffy`, `parley`, `vello`, `accesskit`), and evaluating `DioxusLabs/blitz` before wiring them together manually.

## Decision
We will NOT blindly embed `blitz-dom` as our final DOM because our DOM must support:
- Dual JS engines (`mozjs` SpiderMonkey with tracing GC, and `rquickjs` QuickJS).
- Isolated worlds for MV2 content scripts (uBlock Origin target).
- Full WebIDL bindings and site-isolated process boundaries.

We will reuse Blitz's individual underlying libraries and evaluate borrowing or adapting Blitz's `stylo`-to-`taffy` / `parley` / `vello` integration glue during M2 once our M1 GC-traceable DOM prototype is proven.

## Consequences
- Avoids an expensive rewrite if `blitz-dom`'s ownership model conflicts with SpiderMonkey GC.
- Adds some initial integration work in M2, offset by cleaner long-term Web API compliance.
