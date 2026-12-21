# `may_create_dentry` / `may_create_in_sticky` (fs-may-create)

Unit id `fs-may-create`. Image `f0ebea13…`
(`dist/build-record-fs-may-create.json`).

## What landed

`fs-core::create` (fs/namei.c:3737, 1416):

- `may_create_dentry`: child-existence `-EEXIST`,
  dead-dir `-ENOENT`, parent `MAY_WRITE | MAY_EXEC`
  via the real `inode_permission`.
- `may_create_in_sticky`: sticky-bit gate,
  `protected_fifos` / `protected_regular` sysctl
  thresholds (0 / 1 / ≥2), owner-of-file /
  owner-of-dir allowances, world-writable and
  group-writable denial arms.

## Verification

- Host cells (`fs/core/tests/may_create.rs`, 2/2):
  dentry gates, sticky rules incl. ≥2 group arms.
- Matrix: `fs-may-create pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`audit_inode_child` / `audit_log_path_denied` hooks,
`fsuidgid_has_mapping` (nop idmap: always mapped),
`do_open`'s `may_create_in_sticky` call site (the
function lands here; wiring into `do_open` follows
with the `may_open` callback consolidation).
