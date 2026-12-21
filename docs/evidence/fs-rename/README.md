# `vfs_rename` decision legs (fs-rename)

Unit id `fs-rename`. Image `ebeb68f4…`
(`dist/build-record-fs-rename.json`).

## What landed

`fs-core::rename` (fs/namei.c:3651, 3684, 6080):

- `check_sticky` / `__check_sticky`: sticky-directory
  owner / `CAP_FOWNER` rule.
- `may_delete_dentry`: negative, permission,
  append/immutable/swapfile, sticky, type and
  dead-dir gates.
- `vfs_rename` decision legs: identity no-op,
  delete/create gates, `->rename` presence,
  cross-directory write permissions, swapfile and
  mountpoint gates, then the callback.

## Verification

- Host cells (`fs/core/tests/rename.rs`, 3/3):
  sticky rules, delete gates, decision legs.
- Matrix: `fs-rename pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Inode locking (`lock_two_directories`), delegation,
`try_break_deleg`, whiteout / cross-device legs,
`RENAME_NOREPLACE` / `RENAME_WHITEOUT` flags,
`do_renameat2` driver.
