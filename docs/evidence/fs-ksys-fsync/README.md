# `ksys_fsync` / `ksys_fdatasync` (fs-ksys-fsync)

Unit id `fs-ksys-fsync`. Image `5fe2b725…`
(`dist/build-record-fs-ksys-fsync.json`).

## What landed

`ksys_fsync()` / `ksys_fdatasync()` in
`fs-core::fsync` (fs/sync.c): fd lookup
through the `FdTable`, empty fd → `-EBADF`,
then `do_fsync` (`datasync` flag for
fdatasync).

## Verification

- Host cells (`fs/core/tests/fsync.rs`, 3/3).
- Matrix: `fs-ksys-fsync pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

None for these wrappers.
