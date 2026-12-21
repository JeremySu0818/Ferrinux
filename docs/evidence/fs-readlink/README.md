# `do_readlinkat` / `vfs_readlink` (fs-readlink)

Unit id `fs-readlink`. Image `57188917…`
(`dist/build-record-fs-readlink.json`).

## What landed

`fs-core::readlink` (fs/stat.c:572, fs/namei.c:6378,
6400):

- `readlink_copy`: `min(linklen, buflen)` copy.
- `vfs_readlink`: `->readlink` seam, else the
  cached link target; non-symlink `-EINVAL`.
- `do_readlinkat`: `bufsiz <= 0` `-EINVAL`,
  non-symlink `-ENOENT` (empty name) / `-EINVAL`.

## Verification

- Host cells (`fs/core/tests/readlink.rs`, 3/3).
- Matrix: `fs-readlink pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`filename_lookup` seam, `touch_atime`,
`security_inode_readlink`, `->get_link` for
uncached targets, ESTALE retry.
