# `may_open` / `inode_permission` (fs-permission)

Unit id `fs-permission`. Image `3caba0b2…`
(`dist/build-record-fs-permission.json`).

## What landed

`fs-core::permission` (fs/namei.c):

- `Cred` value model (uid/gid, fsuid/fsgid, capability
  bitmask, supplementary groups).
- `acl_permission_check`: cheap ugo case, owner
  short-circuit, group/other walk with the upstream
  `mode ^ (mode >> 3)` group test.
- `generic_permission`: DAC walk with
  `CAP_DAC_READ_SEARCH` / `CAP_DAC_OVERRIDE` legs.
- `inode_permission`: `sb_permission` (read-only fs →
  `-EROFS`), immutable gate, then
  `generic_permission`.
- `may_open`: symlink `-ELOOP`, directory write/exec
  gates, device `NODEV` gate, noexec regular gate,
  `inode_permission`, append-only rule, `O_NOATIME`
  owner rule. Wired as the concrete `do_open`
  `may_open` callback in the integration cell.

## Verification

- Host cells (`fs/core/tests/permission.rs`, 6/6):
  owner/group/other, DAC overrides, immutable/EROFS,
  type gates, append/O_NOATIME, do_open integration.
- Matrix: `fs-permission pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Idmapped mounts (nop idmap: raw uid/gid), POSIX ACL
evaluation (`check_acl` modeled as `-EAGAIN`
fall-through to ugo bits), custom `i_op->permission`
hooks (`IOP_FASTPERM` fast path only),
`devcgroup_inode_permission` / `security_inode_permission`
(0 seams), `HAS_UNMAPPED_ID`.
