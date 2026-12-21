# `filename_create` / `may_o_create` (fs-filename-create)

Unit id `fs-filename-create`. Image `6989e89d…`
(`dist/build-record-fs-filename-create.json`).

## What landed

`fs-core::filename_create` (fs/namei.c:4321, 5075-5130):

- `may_o_create`: parent `MAY_WRITE | MAY_EXEC` via
  the real `inode_permission` (LSM seams 0).
- `filename_create`: `filename_parentat` + write-gate
  callbacks, trailing-slash creation suppression,
  `d_alloc` on the parent.
- `start_creating_path`: name split into parent +
  last component.

## Verification

- Host cells (`fs/core/tests/filename_create.rs`, 4/4):
  permission, dentry allocation, suppression and
  error propagation, name splitting.
- Matrix: `fs-filename-create pass=20 fail=0 (of 20)`
  on the final retry; workspace tests green;
  `fs-core` clippy-clean.

## Known issue (pre-existing, not from this unit)

An intermittent boot hang at/after the F.14a
`rtc_cmos … RTC can wake from S4` line: the guest
stops making progress with RIP pinned in `.bss`
(observed `RIP=0x10e182e`, `RSP=0x14266b8`, both
outside `.text`/image) — a wild jump from a latent
layout/timing-sensitive bug in the payload's F.14a /
HPET RTC area. It reproduces on the unmodified
`devtmpfs-init` tree's layouts at a lower rate and
is independent of this unit (fs-core is only
exercised by `devtmpfs_init`). First matrix run:
18/20 (two `check_rcu_window` timeouts); second:
19/20; third: 20/20. Fixing the F.14a race is a
separate dependency-ready investigation.

## Recorded absences

`filename_parentat` walk internals (callback),
`start_dirop` dentry locking, `mnt_want_write`
gate body, `security_path_mknod` /
`security_inode_create` (0 seams).
