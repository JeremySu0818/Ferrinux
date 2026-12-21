# `vfs_llseek` / `default_llseek` (fs-llseek)

Unit id `fs-llseek`. Image `4ccc6c83…`
(`dist/build-record-fs-llseek.json`).

## What landed

`fs-core::llseek` (fs/read_write.c:57-245, 332-389):

- `must_set_pos`: SEEK_END/CUR/DATA/HOLE adjustment
  with the `SEEK_CUR, 0` query short-circuit and
  `-ENXIO` past EOF.
- `vfs_setpos`: bounds (`-EINVAL` below 0 without
  `no_llseek`, above `maxsize`) and `f_pos` store.
- `generic_file_llseek_size`: regular-file seek.
- `default_llseek`: whole-file-as-data fallback.
- `vfs_llseek`: `FMODE_LSEEK` gate (`-ESPIPE`).

## Verification

- Host cells (`fs/core/tests/llseek.rs`, 4/4):
  position rules, generic/default seeks, gate and
  hook dispatch.
- Matrix: `fs-llseek pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`generic_llseek_cookie` directory variant,
`f_lock` SEEK_CUR mutual exclusion, `inode_lock`
bracketing (single-CPU era no-op).
