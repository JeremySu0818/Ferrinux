# `do_vfs_ioctl` dispatch (fs-ioctl)

Unit id `fs-ioctl`. Image `344ae262…`
(`dist/build-record-fs-ioctl.json`).

## What landed

`fs-core::ioctl` (fs/ioctl.c:44, 492, 590):

- `do_vfs_ioctl` dispatch with all pinned command
  values (x86-64 `_IO*` encodings verified from
  struct sizes): `FIOCLEX`/`FIONCLEX`, `FIONBIO`,
  `FIOASYNC`, `FIOQSIZE` (type gate +
  `inode_get_bytes`), `FIFREEZE`/`FITHAW`,
  `FS_IOC_FIEMAP`, `FIGETBSZ`, `FICLONE`,
  `FICLONERANGE`, `FIDEDUPERANGE`, `FIONREAD`
  (type gate, `vfs_ioctl` fallback), the
  `FS_IOC_*` flag/xattr/uuid family, and the
  regular-file `file_ioctl` default →
  `-ENOIOCTLCMD`.
- `vfs_ioctl`: absent handler `-ENOTTY`;
  handler `-ENOIOCTLCMD` maps to `-ENOTTY`.
- `sys_ioctl`: `-EBADF`, then `do_vfs_ioctl` with
  the `-ENOIOCTLCMD` fallback. Inline cases return
  0 (pinned `put_user` semantics); the payload
  computations are pure helpers
  (`fioqsize_bytes`, `fionread_remaining`).

## Verification

- Host cells (`fs/core/tests/ioctl.rs`, 3/3):
  inline value cases, helper seams and fallback,
  anon-file gates.
- Matrix: `fs-ioctl pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Per-command helpers and `f_op` `->unlocked_ioctl`
/ `->file_ioctl` are caller seams (missing helper
seam → `-ENOTTY`; missing `file_ioctl` →
`-ENOIOCTLCMD`); `set_close_on_exec` is a seam
(fd-entry state); user-memory `put_user` copying
is the arch layer's; `security_file_ioctl` is 0.
