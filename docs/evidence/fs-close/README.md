# `close` / `close_fd` (fs-close)

Unit id `fs-close`. Image `de6b29ed…`
(`dist/build-record-fs-close.json`).

## What landed

`fs-core::close` (fs/file.c:733, fs/open.c:1546):

- `close_fd`: missing or merely reserved fd is
  `-EBADF`; otherwise clear the slot, flush, and
  map `ERESTARTSYS` / `ERESTARTNOINTR` /
  `ERESTART_RESTARTBLOCK` to `-EINTR`.
- `sys_close` is `close_fd` on the current table.

## Verification

- Host cells (`fs/core/tests/close.rs`, 2/2).
- Matrix: `fs-close pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`f_op->flush` handler (caller seam); `fput`
refcounting and the delayed-fput path.
