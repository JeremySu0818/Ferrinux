# `vfs_getattr` / `vfs_fstat` (fs-stat)

Unit id `fs-stat`. Image `0dccaf34…`
(`dist/build-record-fs-stat.json`).

## What landed

`fs-core::stat` (fs/stat.c:82, 181, 280):

- `generic_fillattr`: inode → `kstat` mapping
  (dev/ino/mode/nlink/uid/gid/rdev/size/times/
  blksize/blocks, `STATX_CHANGE_COOKIE` from the
  generation).
- `vfs_getattr_nosec`: `STATX_BASIC_STATS` mask,
  `SB_NOATIME` atime suppression, `i_op->getattr`
  hook seam, block-device override seam.
- `vfs_fstat` through the file's path.

## Verification

- Host cells (`fs/core/tests/stat.rs`, 3/3):
  field mapping, masks + hook, fstat path.
- Matrix: `fs-stat pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`bdev_statx` block-device attribute source,
`fill_mg_cmtime` granularity, `IS_I_VERSION`
iversion counter (generation model), idmapped
uid/gid mapping (nop idmap), nanosecond timestamp
parts (seconds only).
