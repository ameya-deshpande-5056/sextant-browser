# ADR-0005: Built-in Download Manager Design

## Status
Proposed

## Context
Requirement 3 specifies a built-in download manager modelled on `/home/ameya/qtIDM`, sharing the browser's network stack and running in the main process.

## Decision
- Run the download manager inside the Browser Main process, reusing `hyper`/`rustls`/`quinn` and cookie/cert policies.
- Implement segmented downloads, dynamic splitting, `ETag`/`Last-Modified` resume validation, single-connection fallback, exponential backoff, `.part` files with verification, queues, scheduling, and parallel HLS (M7).
- Enforce `sextant_net_policy::check_download_target` on every resolved IP including after redirects.
- Enforce `sextant_net_policy::check_replay_safe` so `POST` and one-time requests are never replayed.

## Consequences
- Download manager inherits browser TLS, proxy, and SSRF guarantees automatically.
- No separate C++/Qt dependency or duplicate network stack.
