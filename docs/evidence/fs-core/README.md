# VFS core (fs-core)

Unit id `fs-core`. Image `4d2bc86b…`
(`dist/build-record-fs-core.json`).

## What landed

New `fs-core` crate (fs/inode.c, fs/dcache.c,
fs/super.c, fs/mount.c, fs/namei.c): fixed-capacity
inode/dentry/superblock/mount tables with `alloc_inode`
/ `iget_locked` / `iput`, `d_alloc` / `d_add` /
`dput` / `d_lookup`, `sget` / `register_filesystem`,
`mount_nodev` / `mount_bind`, `vfs_lookup` + path walk,
and `vfs_mkdir` / `vfs_mknod` / `vfs_unlink` /
`vfs_rmdir` with the `d_lookup` existence gate.

## Verification

- Host cells (`fs/core/tests/vfs_core.rs`, 6/6):
  inode refcounts, dentry lifecycle, sget reuse,
  mounts, lookup/walk, mkdir/mknod/unlink/rmdir.
- Matrix: `fs-core pass=20 fail=0 (of 20)`; workspace
  tests green; `fs-core` clippy-clean.

## Recorded absences

Address-space/page cache, writeback, dcache hash/lru,
mount propagation, namespace locks, `i_op`/`d_op`
dispatch (op indices + caller callbacks), `do_last`
open path, `file` allocation (`struct file` is not yet
modeled — the next unit).
