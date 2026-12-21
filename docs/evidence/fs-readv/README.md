# `do_loop_readv_writev` (fs-readv)

Unit id `fs-readv`. Image `50883544…`
(`dist/build-record-fs-readv.json`).

## What landed

`fs-core::readv` (fs/read_write.c:840), the
per-`iovec` fallback loop behind `readv` /
`writev`:

- `RWF_HIPRI`-only gate (`-EOPNOTSUPP`).
- Each segment goes through the landed
  `vfs_read` / `vfs_write` gates; first error is
  kept only when nothing was transferred, a short
  transfer stops the walk.

## Verification

- Host cells (`fs/core/tests/readv.rs`, 4/4):
  full walk, short-transfer stop, error semantics
  (partial vs first), flag/mode gates, empty list.
- Matrix: `fs-readv pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`do_iter_readv_writev` (kiocb `->*_iter` path),
`iov_iter` machinery, user-pointer copying (segment
addresses are carried but not dereferenced by the
hook model).
