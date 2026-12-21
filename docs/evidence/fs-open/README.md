# `struct file` + open path

Unit id `fs-open`. Image `26ba95cf…`
(`dist/build-record-fs-open.json`).

## What landed

`fs-core::open` (fs/open.c, fs/namei.c): `struct file`
table with `alloc_empty_file` (O_ACCMODE → FMODE),
`fget`/`fput`, `do_open` last-step decision (walk,
O_CREAT/O_EXCL/__O_REGULAR, truncate, may_open,
vfs_open), `vfs_open` / `dentry_open`.

## Verification

- Host cells (`fs/core/tests/open.rs`, 4/4): modes,
  truncate, EXCL/regular gates, FMODE_OPENED, failed
  open frees.
- Matrix: `fs-open pass=20 fail=0 (of 20)`; workspace
  tests green; `fs-core` clippy-clean.

## Recorded absences

`do_dentry_open` body (file_operations->open dispatch),
`may_open` permission checks, `handle_truncate`,
`path_openat` RCU/revalidation retries.
