# Pinned upstream Web Platform Tests subset

These files are copied unmodified from
https://github.com/web-platform-tests/wpt at commit
`542a238f92a317d1c6bb0e4a172f8d75904b3435` (see `PINNED_COMMIT`).
WPT is distributed under the BSD 3-Clause License
(https://github.com/web-platform-tests/wpt/blob/master/LICENSE.md).

`manifest.tsv` lists the subset: `run` entries are HTML reftests compared
pixel-for-pixel against their `rel="match"` reference; `skip` entries are real
upstream WPT files that require features this experimental M2 harness does not
support yet (JavaScript test harness, SVG images, or collapsed table borders).
