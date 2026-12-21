# `path_openat` / `do_file_open` (fs-path-openat)

Unit id `fs-path-openat`. Image `fd42e3ab…`
(`dist/build-record-fs-path-openat.json`).

## What landed

`fs-core::path_openat` (fs/namei.c:4985-5090):

- `path_openat`: `alloc_empty_file`, `__O_TMPFILE` /
  `O_PATH` special dispatch, walk + `do_open`,
  `FMODE_OPENED` success check (`-EINVAL`), `fput`
  on error, `-EOPENSTALE` → `-ECHILD` / `-ESTALE`
  remap.
- `do_file_open`: RCU → `-ECHILD` plain → `-ESTALE`
  `LOOKUP_REVAL` retry ladder.
- `do_o_path`, `do_tmpfile` with lookup / write-gate
  seams.
- Corrected the fs-core `LOOKUP_*` table to the
  pinned `include/linux/namei.h` (BIT(8) `LOOKUP_RCU`,
  BIT(7) `LOOKUP_REVAL`, ...); `do_open` now binds
  `f_path` and sets `FMODE_OPENED` on the open seam,
  matching `vfs_open` / `do_dentry_open`.

## Verification

- Host cells (`fs/core/tests/path_openat.rs`, 5/5):
  happy path, walk error, stale remap, special
  dispatch, retry ladder, `do_o_path` / `do_tmpfile`.
- Matrix: `fs-path-openat pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`link_path_walk` / `open_last_lookups` component
walk (callback returns the resolved path),
`path_lookupat` internals, `set_nameidata` /
`restore_nameidata`, `fput_close` LSM hook.
