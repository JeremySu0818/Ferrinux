# devtmpfs work loop (devtmpfs-worker)

Unit id `devtmpfs-worker`. Image `b61ffa65…`
(`dist/build-record-devtmpfs-worker.json`).

## What landed

`drivers/base/src/devtmpfs_worker.rs`
(drivers/base/devtmpfs.c:255-430) on fs-core tables:

- `handle_create`: `create_path` parent walk
  (`vfs_mkdir` 0755, `-EEXIST` tolerated, `i_private`
  thread tag), `vfs_mknod` leaf, uid/gid/mode
  application, kernel-created marking.
- `handle_remove`: `dev_mynode` ownership check,
  permission reset, `vfs_unlink`, `delete_path`
  parent pruning only when a node was deleted.
- `devtmpfs_work_loop`: queue drain with
  `devtmpfs_request_mode` type bits.
- Hardened `fs-core::vfs_rmdir` with the upstream
  `->rmdir` emptiness check (hashed children block).

## Verification

- Host cells (`drivers/base/tests/devtmpfs_worker.rs`,
  3/3): nested create + attrs, remove + prune,
  queue drain create→delete.
- Matrix: `devtmpfs-worker pass=20 fail=0 (of 20)`;
  workspace tests green; `drivers-base` + `fs-core`
  clippy-clean.

## Recorded absences

`dev->devt` caller seam (uniform `devt` parameter),
`start_creating_path` / `start_removing_path`
resolution semantics (component walk from the
devtmpfs root), `dev_mkdir`'s `end_creating_path`
refcounting, `notify_change` timestamp/LSM legs.
