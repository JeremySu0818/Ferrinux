# `vfs_statx` family (fs-statx)

Unit id `fs-statx`. Image `ce36ca4b…`
(`dist/build-record-fs-statx.json`).

## What landed

`fs-core::statx` (fs/stat.c:300, 321, 350):

- `vfs_statx_path`: landed `vfs_getattr` plus the
  `STATX_MNT_ID` / `STATX_MNT_ID_UNIQUE` selection
  and the `path_mounted` (`mnt_root == dentry`)
  `STATX_ATTR_MOUNT_ROOT` attribute.
- `vfs_statx` / `vfs_statx_fd`: flag validation
  (`AT_SYMLINK_NOFOLLOW` / `AT_NO_AUTOMOUNT` /
  `AT_EMPTY_PATH` / `AT_STATX_SYNC_TYPE`), the
  `statx_lookup_flags` translation, lookup seam.
- Model extension: `Vfsmount.mnt_id_unique` from a
  global monotonic counter (`mnt_alloc_id` /
  `mnt_id_ctr`); `Kstat.mnt_id`; the missing
  `STATX_MNT_ID` / `STATX_DIOALIGN` /
  `STATX_MNT_ID_UNIQUE` / `STATX_ATTR_MOUNT_ROOT`
  constants (all pinned values verified).

## Verification

- Host cells (`fs/core/tests/statx.rs`, 3/3):
  mount-id vs unique-id selection, mount-root
  attribute, flag/lookup legs, fd legs.
- Matrix: `fs-statx pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`filename_lookup` lookup engine (caller seam),
ESTALE retry loop (single attempt), `bdev_statx`
block-device override (landed no-op in
`vfs_getattr_nosec`).
