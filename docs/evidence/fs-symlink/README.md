# `filename_symlinkat` / `filename_unlinkat` (fs-symlink)

Unit id `fs-symlink`. Image `6aa589ea…`
(`dist/build-record-fs-symlink.json`).

## What landed

`fs-core::symlink` (fs/namei.c:5560, 5682, 5778, 5806):

- `vfs_symlink` with the real `may_create_dentry`;
  symlink inode carries its target on the inode.
- `filename_symlinkat` via `filename_create`.
- `filename_unlinkat` / `filename_rmdir` with the
  trailing-slash directory check.

## Verification

- Host cells (`fs/core/tests/symlink.rs`, 3/3):
  symlink creation + target, unlink, rmdir.
- Matrix: `fs-symlink pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Delegation (`break_deleg_wait`) and `retry_estale`
loops, `security_path_*` (0 seams),
`start_removing_path` / `start_dirop` locking,
symlink target > 64 bytes (truncated model).
