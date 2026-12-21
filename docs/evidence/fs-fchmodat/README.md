# `do_fchmodat` / `fchmod` (fs-fchmodat)

Unit id `fs-fchmodat`. Image `76c79955…`
(`dist/build-record-fs-fchmodat.json`).

## What landed

`fs-core::fchmodat` (fs/open.c:706, 716):

- `do_fchmodat`: flag validation
  (`AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH`), the
  `LOOKUP_FOLLOW` translation, lookup seam, then
  the landed `chmod_common`.
- `sys_fchmod`: `-EBADF` gate, then the landed
  `vfs_fchmod`.

## Verification

- Host cells (`fs/core/tests/fchmodat.rs`, 2/2):
  lookup-flag translation, bad flag, lookup error,
  fd leg + stranger `-EPERM`.
- Matrix: `fs-fchmodat pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`filename_lookup` lookup engine (caller seam),
ESTALE retry loop (single attempt).
