# `vfs_statfs` family (fs-statfs)

Unit id `fs-statfs`. Image `0815506f…`
(`dist/build-record-fs-statfs.json`).

## What landed

`fs-core::statfs` (fs/statfs.c:14, 37, 49, 55, 72,
86, 97, 116):

- `flags_by_mnt` / `flags_by_sb` /
  `calculate_f_flags`: the `MNT_*` → `ST_*` and
  `SB_*` → `ST_*` translations (pinned values
  verified; `SB_SYNCHRONOUS`/`SB_MANDLOCK` and
  `ENOSYS` added to fs-core constants).
- `statfs_by_dentry`: no `s_op->statfs` hook is
  `-ENOSYS`; zero `f_frsize` defaults to
  `f_bsize`.
- `vfs_statfs`: fill + `f_flags` stamp from the
  mount's `mnt_flags` and superblock `s_flags`.
- `vfs_get_fsid`, `user_statfs` (lookup seam),
  `fd_statfs`.

## Verification

- Host cells (`fs/core/tests/statfs.rs`, 3/3):
  `-ENOSYS` / `f_frsize` default / error
  propagation, flag stamping, fsid, user/fd legs.
- Matrix: `fs-statfs pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`s_op->statfs` hook and `filename_lookup` (caller
seams), `security_sb_statfs` modeled as
always-allow, ESTALE retry loop (single attempt).
