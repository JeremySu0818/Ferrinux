# devtmpfs_init / devtmpfs_mount on fs-core

Unit id `devtmpfs-mount`. Image `24530e69…`
(`dist/build-record-devtmpfs-mount.json`).

## What landed

`drivers/base/src/devtmpfs_mount.rs` (drivers/base/devtmpfs.c:411-540)
on the fs-core tables:

- `vfs_kern_mount` (fs/super.c): `sget` the superblock,
  create the root directory inode + dentry, build a
  `mount_nodev` mount carrying `DEVTMPFS_MFLAGS`.
- `devtmpfs_init`: kern-mount the internal type,
  `register_filesystem` (duplicate → `-EBUSY`), kthread
  gate (`-ENOMEM` on failure).
- `devtmpfs_mount`: `mount_dev` + thread gates return a
  `NIL` path without mounting; otherwise kern-mount and
  `mount_bind` onto the mountpoint.

`DEVTMPFS_MFLAGS` = `MS_SILENT | MS_NOEXEC | MS_NOSUID`
(the pinned config has `CONFIG_DEVTMPFS_MOUNT`).

## Verification

- Host cells (`drivers/base/tests/devtmpfs_mount.rs`, 4/4):
  root/mount construction, superblock reuse, init
  registration + thread gate, mount gates + bind.
- Matrix: `devtmpfs-mount pass=20 fail=0 (of 20)`;
  workspace tests green; `drivers-base` clippy-clean.

## Recorded absences

`init_mount` / `mount_dev` caller integration into the
boot path (the payload still runs the announcement path),
`devtmpfs` `mount`/`kill_sb` callbacks, the request
kthread loop (`devtmpfs_work_loop`), and `handle_create`
/ `handle_remove` node materialization.
