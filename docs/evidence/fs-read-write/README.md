# `vfs_read` / `vfs_write` (fs-read-write)

Unit id `fs-read-write`. Image `7567faf8…`
(`dist/build-record-fs-read-write.json`).

## What landed

`fs-core::read_write` (fs/read_write.c:455, 556, 669):

- `rw_verify_area`: negative-count / negative-pos /
  overflow rules with the `unsigned_offsets`
  (`no_llseek`) exemption.
- `vfs_read` / `vfs_write`: `FMODE_READ`/`WRITE` and
  `FMODE_CAN_*` gates (`-EBADF` / `-EINVAL`),
  `access_ok` (`-EFAULT`), `MAX_RW_COUNT` clamp,
  `->read` / `->read_iter` and `->write` /
  `->write_iter` dispatch.

## Verification

- Host cells (`fs/core/tests/read_write.rs`, 3/3):
  verify-area rules, read/write gates + dispatch,
  clamp.
- Matrix: `fs-read-write pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`kiocb` / `iov_iter` plumbing (`new_sync_read` /
`new_sync_write` bodies), `file_start_write` /
`file_end_write` locking, `fsnotify_access` /
`fsnotify_modify`, `add_rchar` / `add_wchar`
accounting, `access_ok` user-pointer validation.
