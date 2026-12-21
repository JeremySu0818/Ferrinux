//! `vfs_statfs()` / `statfs_by_dentry()` /
//! `user_statfs()` / `fd_statfs()` /
//! `vfs_get_fsid()` (fs/statfs.c:55, 72, 86, 97,
//! 116) on the fs-core tables. The `s_op->statfs`
//! hook is a caller seam; `filename_lookup` is a
//! caller seam; `security_sb_statfs` is recorded
//! as always-allow (0). The ESTALE retry loop is a
//! recorded absence (single attempt).

use super::dentry::DentryTable;
use super::mount::{MountTable, Path};
use super::open::FileTable;
use super::superblock::FileSystemRegistry;
use super::{
    ENOSYS, ENOENT, LOOKUP_AUTOMOUNT, LOOKUP_FOLLOW, MNT_NODEV, NIL, SB_MANDLOCK,
    SB_RDONLY, SB_SYNCHRONOUS,
};

/// `ST_*` result flags (include/linux/statfs.h).
pub const ST_RDONLY: u32 = 0x0001;
pub const ST_NOSUID: u32 = 0x0002;
pub const ST_NODEV: u32 = 0x0004;
pub const ST_NOEXEC: u32 = 0x0008;
pub const ST_SYNCHRONOUS: u32 = 0x0010;
pub const ST_VALID: u32 = 0x0020;
pub const ST_MANDLOCK: u32 = 0x0040;
pub const ST_NOATIME: u32 = 0x0400;
pub const ST_NODIRATIME: u32 = 0x0800;
pub const ST_RELATIME: u32 = 0x1000;
pub const ST_NOSYMFOLLOW: u32 = 0x2000;

/// `enum mount_flags` (include/linux/mount.h).
pub const MNT_NOSUID: u32 = 0x01;
pub const MNT_NOEXEC: u32 = 0x04;
pub const MNT_NOATIME: u32 = 0x08;
pub const MNT_NODIRATIME: u32 = 0x10;
pub const MNT_RELATIME: u32 = 0x20;
pub const MNT_READONLY: u32 = 0x40;
pub const MNT_NOSYMFOLLOW: u32 = 0x80;

/// `__kernel_fsid_t` (uapi/linux/fs.h): two ints.
pub type Fsid = [i32; 2];

/// `struct kstatfs` (include/linux/statfs.h) value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kstatfs {
    pub f_type: i64,
    pub f_bsize: i64,
    pub f_blocks: u64,
    pub f_bfree: u64,
    pub f_bavail: u64,
    pub f_files: u64,
    pub f_ffree: u64,
    pub f_fsid: Fsid,
    pub f_namelen: i64,
    pub f_frsize: i64,
    pub f_flags: i64,
}

/// The `s_op->statfs` hook signature.
pub type StatfsHook<'a> = &'a mut dyn FnMut(&mut Kstatfs) -> i32;

/// `flags_by_mnt()` (fs/statfs.c:14).
pub fn flags_by_mnt(mnt_flags: u32) -> u32 {
    let mut flags = 0;
    if mnt_flags & MNT_READONLY != 0 {
        flags |= ST_RDONLY;
    }
    if mnt_flags & MNT_NOSUID != 0 {
        flags |= ST_NOSUID;
    }
    if mnt_flags & MNT_NODEV != 0 {
        flags |= ST_NODEV;
    }
    if mnt_flags & MNT_NOEXEC != 0 {
        flags |= ST_NOEXEC;
    }
    if mnt_flags & MNT_NOATIME != 0 {
        flags |= ST_NOATIME;
    }
    if mnt_flags & MNT_NODIRATIME != 0 {
        flags |= ST_NODIRATIME;
    }
    if mnt_flags & MNT_RELATIME != 0 {
        flags |= ST_RELATIME;
    }
    if mnt_flags & MNT_NOSYMFOLLOW != 0 {
        flags |= ST_NOSYMFOLLOW;
    }
    flags
}

/// `flags_by_sb()` (fs/statfs.c:37).
pub fn flags_by_sb(s_flags: u32) -> u32 {
    let mut flags = 0;
    if s_flags & SB_SYNCHRONOUS != 0 {
        flags |= ST_SYNCHRONOUS;
    }
    if s_flags & SB_MANDLOCK != 0 {
        flags |= ST_MANDLOCK;
    }
    if s_flags & SB_RDONLY != 0 {
        flags |= ST_RDONLY;
    }
    flags
}

/// `calculate_f_flags()` (fs/statfs.c:49).
pub fn calculate_f_flags(mount: &super::mount::Vfsmount, s_flags: u32) -> u32 {
    ST_VALID | flags_by_mnt(mount.mnt_flags) | flags_by_sb(s_flags)
}

/// `statfs_by_dentry()` (fs/statfs.c:55): no
/// `s_op->statfs` hook is `-ENOSYS`; a zero
/// `f_frsize` defaults to `f_bsize`.
pub fn statfs_by_dentry(
    dentries: &DentryTable,
    dentry: usize,
    statfs: Option<StatfsHook<'_>>,
) -> Result<Kstatfs, i32> {
    if dentries.get(dentry).is_none() {
        return Err(-ENOENT);
    }
    let Some(hook) = statfs else {
        return Err(-ENOSYS);
    };
    let mut buf = Kstatfs::default();
    let ret = hook(&mut buf);
    if ret == 0 && buf.f_frsize == 0 {
        buf.f_frsize = buf.f_bsize;
    }
    if ret != 0 {
        return Err(ret);
    }
    Ok(buf)
}

/// `vfs_statfs()` (fs/statfs.c:86): fill the buffer
/// then stamp `f_flags` from the mount.
#[allow(clippy::too_many_arguments)] // the pinned vfs_statfs context
pub fn vfs_statfs(
    mounts: &MountTable,
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    path: Path,
    statfs: Option<StatfsHook<'_>>,
) -> Result<Kstatfs, i32> {
    let mut buf = statfs_by_dentry(dentries, path.dentry, statfs)?;
    if let Some(m) = mounts.get(path.mnt) {
        let s_flags = reg.get(m.mnt_sb).map(|sb| sb.s_flags).unwrap_or(0);
        buf.f_flags = i64::from(calculate_f_flags(m, s_flags));
    }
    Ok(buf)
}

/// `vfs_get_fsid()` (fs/statfs.c:72): run statfs and
/// return only the filesystem id.
pub fn vfs_get_fsid(
    dentries: &DentryTable,
    dentry: usize,
    statfs: Option<StatfsHook<'_>>,
) -> Result<Fsid, i32> {
    let buf = statfs_by_dentry(dentries, dentry, statfs)?;
    Ok(buf.f_fsid)
}

/// `user_statfs()` (fs/statfs.c:97): lookup with
/// `LOOKUP_FOLLOW | LOOKUP_AUTOMOUNT`, then
/// `vfs_statfs`.
#[allow(clippy::too_many_arguments)] // the pinned user_statfs context
pub fn user_statfs(
    mounts: &MountTable,
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    lookup: &mut dyn FnMut(u32) -> Result<Path, i32>,
    statfs: Option<StatfsHook<'_>>,
) -> Result<Kstatfs, i32> {
    let path = lookup(LOOKUP_FOLLOW | LOOKUP_AUTOMOUNT)?;
    vfs_statfs(mounts, reg, dentries, path, statfs)
}

/// `fd_statfs()` (fs/statfs.c:116): `-EBADF` for an
/// unknown fd, else `vfs_statfs` on the file path.
#[allow(clippy::too_many_arguments)] // the pinned fd_statfs context
pub fn fd_statfs(
    files: &FileTable,
    mounts: &MountTable,
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    file: usize,
    statfs: Option<StatfsHook<'_>>,
) -> Result<Kstatfs, i32> {
    let Some(f) = files.get(file) else {
        return Err(-9); // -EBADF
    };
    let path = f.f_path;
    if path.mnt == NIL {
        return Err(-9); // -EBADF: empty file
    }
    vfs_statfs(mounts, reg, dentries, path, statfs)
}
