# `vfs_utimes` / `do_utimes_path` (fs-utimes)

Unit id `fs-utimes`. Image `8f977014…`
(`dist/build-record-fs-utimes.json`).

## What landed

`fs-core::utimes` (fs/utimes.c:20, 83):

- `vfs_utimes`: `nsec_valid` validation, `UTIME_NOW`
  (both fields → touch) and `UTIME_OMIT` handling,
  `ATTR_TIMES_SET` / `ATTR_TOUCH` build, landed
  `may_setattr` + `setattr_prepare` gates, direct
  timestamp application.
- `do_utimes_path`: flag validation and lookup seam.
- `ATTR_ATIME` / `ATTR_MTIME` constants and
  `ia_atime` / `ia_mtime` fields added to `Iattr`
  (fs-core::chmod).

## Verification

- Host cells (`fs/core/tests/utimes.rs`, 3/3):
  explicit/omit/nsec validation, touch + permission
  gates, immutable rejection, flag/lookup legs.
- Matrix: `fs-utimes pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Whole-second timestamps only (nanosecond fields are
validated but not stored); `mnt_want_write` and
delegation retry modeled as single-attempt direct
application; user-namespace uid mapping (nop idmap).
