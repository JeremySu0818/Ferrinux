# `vfs_*xattr` generic store (fs-xattr)

Unit id `fs-xattr`. Image `c3ca5c14…`
(`dist/build-record-fs-xattr.json`).

## What landed

`fs-core::xattr` (fs/xattr.c) with a generic
`user.*` store (`XattrStore`):

- `xattr_permission`: the namespace rules —
  `security.*`/`system.*` passthrough,
  `trusted.*` needs `CAP_SYS_ADMIN`, `user.*`
  type/owner rules (sticky dir / socket write),
  else `inode_permission`.
- `vfs_setxattr` / `vfs_getxattr` /
  `vfs_removexattr` / `vfs_listxattr` with
  `IOP_XATTR` resolution, `XATTR_CREATE` /
  `XATTR_REPLACE` existence rules, size query
  and `-ERANGE` semantics.

## Verification

- Host cells (`fs/core/tests/xattr.rs`, 2/2).
- Matrix: `fs-xattr pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`security.*` (LSM), `system.*` and `trusted.*`
handlers, POSIX ACL xattrs, capability
conversion (`XATTR_NAME_CAPS`).
