# `vfs_truncate` / `do_ftruncate` (fs-truncate)

Unit id `fs-truncate`. Image `2c4fa0f5…`
(`dist/build-record-fs-truncate.json`).

## What landed

`fs-core::truncate` (fs/open.c:72, 170):

- `vfs_truncate`: dir `-EISDIR`, non-regular
  `-EINVAL`, `MAY_WRITE` via the real
  `inode_permission`, append-only `-EPERM`, write
  access, `do_truncate` setsize.
- `do_ftruncate`: regular + `FMODE_WRITE` gates,
  `MAX_NON_LFS` / `O_LARGEFILE` / `FTRUNCATE_LFS`
  rule, append-only rule.
- `do_truncate_setsize` generalized to a length
  (negative → `-EINVAL`).

## Verification

- Host cells (`fs/core/tests/truncate.rs`, 2/2):
  gates, setsize, access release, large-file rules.
- Matrix: `fs-truncate pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`mnt_want_write` / `mnt_drop_write` refcounting,
`fsnotify_truncate_perm`, `break_lease`,
`security_path_truncate` / `security_file_truncate`
(0 seams), `truncate_inode_pages` page-cache half,
`ksys_truncate` / `ksys_ftruncate` retry ladder.
