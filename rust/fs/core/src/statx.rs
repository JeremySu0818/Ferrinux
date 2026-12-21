//! `vfs_statx_path()` / `vfs_statx()` /
//! `vfs_statx_fd()` (fs/stat.c:300, 350, 321) on
//! the fs-core tables. `filename_lookup` is a
//! caller seam; the ESTALE retry loop is a
//! recorded absence (single attempt).

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::mount::{MountTable, Path};
use super::open::FileTable;
use super::stat::{
    vfs_getattr, GetattrHook, Kstat, STATX_ATTR_MOUNT_ROOT, STATX_MNT_ID, STATX_MNT_ID_UNIQUE,
};
use super::superblock::FileSystemRegistry;
use super::{access::AT_SYMLINK_NOFOLLOW, EINVAL, LOOKUP_AUTOMOUNT, LOOKUP_FOLLOW, NIL};

/// `AT_NO_AUTOMOUNT` (uapi/linux/fcntl.h).
pub const AT_NO_AUTOMOUNT: u32 = 0x800;
/// `AT_STATX_SYNC_TYPE` (uapi/linux/fcntl.h): the
/// sync-kind bitmask (`AT_STATX_FORCE_SYNC` 0x2000,
/// `AT_STATX_DONT_SYNC` 0x4000).
pub const AT_STATX_SYNC_TYPE: u32 = 0x6000;

/// `statx_lookup_flags()` (fs/stat.c:288).
pub fn statx_lookup_flags(flags: u32) -> u32 {
    let mut lookup_flags = 0;
    if flags & AT_SYMLINK_NOFOLLOW == 0 {
        lookup_flags |= LOOKUP_FOLLOW;
    }
    if flags & AT_NO_AUTOMOUNT == 0 {
        lookup_flags |= LOOKUP_AUTOMOUNT;
    }
    lookup_flags
}

/// `vfs_statx_path()` (fs/stat.c:300): `vfs_getattr`
/// then the mount-id selection and the mount-root
/// attribute. `flags` is accepted for the pinned
/// signature but unused by this leg.
#[allow(clippy::too_many_arguments)] // the pinned vfs_statx context
pub fn vfs_statx_path(
    mounts: &MountTable,
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    inodes: &InodeTable,
    path: Path,
    _flags: u32,
    request_mask: u32,
    getattr: Option<GetattrHook<'_>>,
) -> Result<Kstat, i32> {
    let mut stat = vfs_getattr(reg, dentries, inodes, path, request_mask, getattr)?;
    let mount = mounts.get(path.mnt);
    if let Some(m) = mount {
        if request_mask & STATX_MNT_ID_UNIQUE != 0 {
            stat.mnt_id = m.mnt_id_unique;
            stat.result_mask |= STATX_MNT_ID_UNIQUE;
        } else {
            stat.mnt_id = u64::from(m.mnt_id);
            stat.result_mask |= STATX_MNT_ID;
        }
        // `path_mounted()`: the path is the root of
        // its mount.
        if m.mnt_root == path.dentry {
            stat.attributes |= STATX_ATTR_MOUNT_ROOT;
        }
    }
    stat.attributes_mask |= STATX_ATTR_MOUNT_ROOT;
    Ok(stat)
}

/// `vfs_statx()` (fs/stat.c:350): flag validation,
/// lookup, then `vfs_statx_path`.
#[allow(clippy::too_many_arguments)] // the pinned vfs_statx context
pub fn vfs_statx(
    mounts: &MountTable,
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    inodes: &InodeTable,
    flags: u32,
    request_mask: u32,
    lookup: &mut dyn FnMut(u32) -> Result<Path, i32>,
    getattr: Option<GetattrHook<'_>>,
) -> Result<Kstat, i32> {
    if flags
        & !(AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT | super::link::AT_EMPTY_PATH | AT_STATX_SYNC_TYPE)
        != 0
    {
        return Err(-EINVAL);
    }
    let path = lookup(statx_lookup_flags(flags))?;
    vfs_statx_path(
        mounts,
        reg,
        dentries,
        inodes,
        path,
        flags,
        request_mask,
        getattr,
    )
}

/// `vfs_statx_fd()` (fs/stat.c:321): flag
/// validation, then `vfs_statx_path` on the file's
/// path.
#[allow(clippy::too_many_arguments)] // the pinned vfs_statx context
pub fn vfs_statx_fd(
    files: &FileTable,
    mounts: &MountTable,
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    inodes: &InodeTable,
    file: usize,
    flags: u32,
    request_mask: u32,
    getattr: Option<GetattrHook<'_>>,
) -> Result<Kstat, i32> {
    if flags
        & !(AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT | super::link::AT_EMPTY_PATH | AT_STATX_SYNC_TYPE)
        != 0
    {
        return Err(-EINVAL);
    }
    let Some(f) = files.get(file) else {
        return Err(-9); // -EBADF
    };
    let path = f.f_path;
    if path.mnt == NIL {
        return Err(-9); // -EBADF: empty file
    }
    vfs_statx_path(
        mounts,
        reg,
        dentries,
        inodes,
        path,
        flags,
        request_mask,
        getattr,
    )
}
