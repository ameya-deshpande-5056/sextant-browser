# ADR-0003: Process Model and Bounded IPC

## Status
Proposed

## Context
Security and reliability require sandboxed content and extension processes, site isolation as a goal, a main-process download manager sharing the browser's network stack, and single-process fallback on iOS where OS restrictions require it.

## Decision
- Use a privileged Browser Main process communicating over a bounded, versioned binary frame protocol (`sextant-ipc`, magic `SXPC`, hard `MAX_FRAME_SIZE` of 16 MiB).
- Run content processes per site/origin and MV2 extensions in a separate sandboxed process.
- Gate multi-process mode via `RuntimeConfig::multi_process` (always `false` on iOS).
- Fuzz all IPC decoders and message schemas.

## Consequences
- Clear privilege boundary for hostile web content and extensions.
- Additional serialization overhead that will be benchmarked starting in M1.
