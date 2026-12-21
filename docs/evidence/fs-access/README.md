# `do_faccessat` (fs-access)

Unit id `fs-access`. Image `38428022…`
(`dist/build-record-fs-access.json`).

## What landed

`fs-core::access` (fs/open.c:463):

- Mode / flags validation (`-EINVAL`).
- Noexec regular-file `MAY_EXEC` denial.
- `inode_permission(mode | MAY_ACCESS)` with the
  `AT_EACCESS` real-cred override.
- Read-only-mount `-EROFS` for world-writable
  write checks on non-special files.

## Verification

- Host cells (`fs/core/tests/access.rs`, 2/2):
  permission gates, noexec, read-only, EACCESS.
- Matrix: `fs-access pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`filename_lookup` walk (callback),
`access_need_override_creds` uid/gid comparison
(model: `AT_EACCESS` flag selects real creds),
`put_cred` teardown.
