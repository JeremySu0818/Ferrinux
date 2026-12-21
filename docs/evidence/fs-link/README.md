# `filename_linkat` / `vfs_link` (fs-link)

Unit id `fs-link`. Image `ecf38eb5…`
(`dist/build-record-fs-link.json`).

## What landed

`fs-core::link` (fs/namei.c:1323, 1366, 5880, 5954):

- `safe_hardlink_source` + `may_linkat`
  (`sysctl_protected_hardlinks` gate).
- `vfs_link`: create gate, same-superblock
  `-EXDEV`, append/immutable/directory gates,
  link-count `-EMLINK`, `->link` callback,
  `i_nlink` bump.
- `filename_linkat`: flag validation, cross-mount
  check, source permission gate.

## Verification

- Host cells (`fs/core/tests/link.rs`, 3/3):
  protected-hardlink rules, hardlink creation,
  flag / cross-mount errors.
- Matrix: `fs-link pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`filename_lookup` source resolution (callback),
`I_LINKABLE` unlinked-inode state, delegation
(`try_break_deleg`), `security_inode_link`,
`AT_EMPTY_PATH` dfd-cred rule.
