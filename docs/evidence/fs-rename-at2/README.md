# `filename_renameat2` (fs-rename-at2)

Unit id `fs-rename-at2`. Image `3bf42084…`
(`dist/build-record-fs-rename-at2.json`).

## What landed

`fs-core::rename_at2` (fs/namei.c:6252), the
`renameat2` / `renameat` / `rename` driver above
the landed `vfs_rename()` decision legs:

- Flag mask and `RENAME_NOREPLACE`/`RENAME_WHITEOUT`
  vs `RENAME_EXCHANGE` conflict validation.
- `filename_parentat` lookup seams (old, then new),
  cross-mount `-EXDEV`, `last_type != LAST_NORM`
  `-EBUSY` / `RENAME_NOREPLACE` `-EEXIST` gates.
- `__start_renaming` resolution seam, then the
  `RENAME_EXCHANGE` non-dir and trailing-slash
  `-ENOTDIR` rules, then the landed `vfs_rename`.

## Verification

- Host cells (`fs/core/tests/rename_at2.rs`, 5/5):
  flag validation, mount/type gates, trailing
  slash, lookup-error propagation, exchange
  fall-through, callback error propagation.
- Matrix: `fs-rename-at2 pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`filename_parentat` / `__start_renaming` lookup
engine (caller seams), `mnt_want_write`, LSM
`security_path_rename`, delegation and ESTALE
retry loops (single attempt).
