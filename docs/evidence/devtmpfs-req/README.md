# devtmpfs request construction

Unit id `devtmpfs-req`. Image `c4cd7352…`
(`dist/build-record-devtmpfs-req.json`).

## What landed

`drivers/base::devtmpfs` (drivers/base/devtmpfs.c:160-320):
create/delete request builders (thread gate, 0600
default, S_IFBLK/S_IFCHR), the `create_path` parent
walk, and the request queue. VFS submission is a
recorded seam.

## Verification

- Host cells (`drivers/base/tests/devtmpfs.rs`, 4/4).
- Matrix: `devtmpfs-req pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-base` clippy-clean.

## Recorded absences

`dev_mkdir`/`vfs_mknod`/`notify_change`, `handle_create`
/ `dev_rmdir`, `devtmpfs_mount`, `device_get_devnode`.
