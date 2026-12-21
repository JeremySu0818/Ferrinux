# `vfs_fsync_range` / `vfs_fsync` / `do_fsync` (fs-fsync)

Unit id `fs-fsync`. Image `db488c13…`
(`dist/build-record-fs-fsync.json`).

## What landed

`fs-core::fsync` (fs/sync.c:178, 198, 204):

- `vfs_fsync_range`: no `f_op->fsync` is `-EINVAL`;
  `sync_lazytime` runs only for non-datasync;
  the hook receives `(start, end, datasync)`.
- `vfs_fsync`: whole file (`0..LLONG_MAX`).
- `do_fsync`: `-EBADF` gate, then `vfs_fsync`.

## Verification

- Host cells (`fs/core/tests/fsync.rs`, 2/2):
  lazitime gating, range pass-through, hook
  errors, no-handler and bad-fd legs.
- Matrix: `fs-fsync pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`f_op->fsync` and `sync_lazytime` are caller seams.
