# `inotify_init` / `inotify_add_watch` / `inotify_rm_watch` (fs-inotify)

Unit id `fs-inotify`. Image `ef4dd1cc…`
(`dist/build-record-fs-inotify.json`).

## What landed

`fs-core::inotify` (fs/notify/inotify/inotify_user.c:685,
717, 781):

- `do_inotify_init`: `IN_CLOEXEC | IN_NONBLOCK`
  mask, `O_RDONLY` file over an anon inode.
- `inotify_add_watch`: `ALL_INOTIFY_BITS` mask
  validation, `IN_MASK_ADD` + `IN_MASK_CREATE`
  conflict, `DONT_FOLLOW` / `ONLYDIR` lookup
  flags, create/update semantics (replace
  unless `IN_MASK_ADD`; `IN_MASK_CREATE` on an
  existing watch is `-EEXIST`), `FS_UNMOUNT` /
  `FS_EVENT_ON_CHILD` mask construction.
- `inotify_rm_watch` by wd.

## Verification

- Host cells (`fs/core/tests/inotify.rs`, 3/3).
- Matrix: `fs-inotify pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`inotify_find_inode` path resolution (caller
seam returning the inode handle), event
generation / queueing, ucount limits.
