# `do_truncate` unification (fs-do-truncate)

Unit id `fs-do-truncate`. Image `b1e4994b…`
(`dist/build-record-fs-do-truncate.json`).

## What changed

The model-half `do_truncate_setsize` (which set
`i_size` and dropped suid/sgid directly) is
replaced by the pinned `do_truncate`
(fs/open.c:39): negative length `-EINVAL`, the
privilege-drop mask from
`dentry_needs_remove_privs`, then
`notify_change` with `ATTR_SIZE | ATTR_CTIME`.
`vfs_truncate`, `do_ftruncate` and
`handle_truncate` all go through it now.

## Verification

- Host cells: `truncate` 4/4, `dentry_open` 6/6,
  `notify` 3/3, `chmod`/`chown` still pass.
- Matrix: `fs-do-truncate pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`truncate_inode_pages` page-cache half,
`mnt_want_write` / `fsnotify_truncate_perm` /
`security_path_truncate` / `break_lease` (0
seams), delegation retry.
