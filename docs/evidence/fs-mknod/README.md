# `filename_mknodat` / `filename_mkdirat` (fs-mknod)

Unit id `fs-mknod`. Image `2fbca178…`
(`dist/build-record-fs-mknod.json`).

## What landed

`fs-core::mknod` (fs/namei.c:4183, 5281, 5298, 5432):

- `may_mknod` type gate.
- `new_encode_dev` / `new_decode_dev` (kdev_t).
- `vfs_create` regular-file creation with the real
  `may_create_dentry`.
- `filename_mknodat`: per-type dispatch
  (regular → `vfs_create`; device → `vfs_mknod`
  with decoded dev; fifo/socket → `vfs_mknod`
  with dev 0).
- `filename_mkdirat` via `LOOKUP_DIRECTORY`.
- Corrected `filename_create` to always set
  `LOOKUP_CREATE | LOOKUP_EXCL` internally
  (upstream behavior).

## Verification

- Host cells (`fs/core/tests/mknod.rs`, 3/3):
  type gates, dev codec, per-type creation,
  mkdirat.
- Matrix: `fs-mknod pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Delegation (`break_deleg_wait`) and `retry_estale`
retry loops, `security_path_mknod` /
`security_inode_create` (0 seams),
`mode_strip_umask`, `end_creating_path` refcounting.
