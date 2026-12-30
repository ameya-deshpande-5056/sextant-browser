# Third-Party Notices & License Obligations

Last updated: 2026-12-30

## Workspace License
This project is licensed under the **Mozilla Public License 2.0 (MPL-2.0)** (approved 2026-12-30). MPL-2.0 is compatible with `stylo` and `mozjs` and permits combining with MIT, Apache-2.0, ISC, BSD, and dynamically linked LGPL components.

## Design Reference
- **qtIDM** (`/home/ameya/qtIDM`): **MIT License**, Copyright (c) 2026 qtIDM contributors. Used as an architectural/behavioral reference for the M7 download manager; no C++/Qt source code is copied into this repository.

## Planned Third-Party Libraries (Not Yet Linked in M0)
| Library | License | Notes / Obligations |
|---|---|---|
| `winit` | Apache-2.0 | Include LICENSE/NOTICE in distributions |
| `egui` | MIT OR Apache-2.0 | Include copyright/license notices |
| `html5ever` | MIT OR Apache-2.0 | Include copyright/license notices |
| `stylo` / `style` | MPL-2.0 | Make source available for any modified MPL-2.0 files |
| `taffy` | MIT | Include copyright/license notice |
| `parley` | Apache-2.0 OR MIT | Include copyright/license notices |
| `vello` | Apache-2.0 OR MIT | Include copyright/license notices |
| `wgpu` | MIT OR Apache-2.0 | Include copyright/license notices |
| `accesskit` | MIT OR Apache-2.0 | Include copyright/license notices |
| `mozjs` (SpiderMonkey) | MPL-2.0 | Make source available for any modified MPL-2.0 files |
| `rquickjs` (QuickJS) | MIT | Include copyright/license notice |
| WAMR (`wasm-micro-runtime`) | Apache-2.0 WITH LLVM-exception | Include NOTICE and license |
| `hyper` | MIT | Include copyright/license notice |
| `rustls` | Apache-2.0 OR ISC OR MIT | Include copyright/license notices |
| `quinn` | MIT OR Apache-2.0 | Include copyright/license notices |
| `rusqlite` | MIT | Include copyright/license notice; avoid GPL/restrictive bundled features |
| `dav1d` | BSD-2-Clause (lib) / MIT (bindings) | Include copyright/license notice |
| **FFmpeg** (M9) | **LGPL-2.1+ ONLY** | **Strict obligations below** |

## LGPL-Only FFmpeg Obligations (Approved 2026-12-30)
When FFmpeg is introduced in M9:
1. **Build flags:** Configure **without** `--enable-gpl` and **without** `--enable-nonfree` (LGPL-2.1+ only). Verify the built binary/libraries report LGPL-only via `ffmpeg -buildconf` / license check in CI.
2. **Dynamic linking / relinking:** Dynamically link FFmpeg shared libraries (or provide object files/build instructions on platforms requiring static linking, e.g. iOS) so users can replace/relink the LGPL library.
3. **Source & notices:** Bundle the LGPL-2.1+ license text, clearly attribute FFmpeg in the app's About/Licenses view, and publish the exact FFmpeg source tarball/version and build scripts used for each release (plus any patches made to FFmpeg).
4. **Reverse engineering permission:** For LGPL-2.1+ compliance, do not restrict users from modifying/debugging the LGPL library portion of the build.
