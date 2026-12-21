# `chmod_common` / `vfs_fchmod` (fs-chmod)

Unit id `fs-chmod`. Image `793f7285…`
(`dist/build-record-fs-chmod.json`).

## What landed

`fs-core::chmod` (fs/open.c:667, 700; fs/attr.c:161,
372):

- `may_setattr`: immutable/append and `ATTR_TOUCH`
  write-permission gates.
- `setattr_prepare`: chown/chgrp gates, chmod
  owner-or-capable with the setgid clearing rule,
  times owner-or-capable rule.
- `chmod_common`: mode application preserving the
  type bits; symlink `-EOPNOTSUPP`.
- `vfs_fchmod` through the file's path.

## Verification

- Host cells (`fs/core/tests/chmod.rs`, 4/4):
  owner/type bits, setgid/chown rules, fchmod
  path, touch rule.
- Matrix: `fs-chmod pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`->setattr` / `notify_change` delegation retries,
`inode_newsize_ok` rlimit handling, `ATTR_KILL_PRIV`
capability clearing, `security_path_chmod`.
