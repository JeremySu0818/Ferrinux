//! `vfs_getattr()` / `vfs_fstat()` /
//! `generic_fillattr()` (fs/stat.c:82, 181, 280).
//! The `i_op->getattr` hook and `bdev_statx` are
//! caller seams; timestamps are whole seconds
//! (nanosecond parts modeled as 0); the nop idmap
//! uses raw uid/gid.

use super::dentry::DentryTable;
use super::inode::{Inode, InodeTable};
use super::mount::Path;
use super::open::FileTable;
use super::superblock::FileSystemRegistry;
use super::{EBADF, ENOENT, S_IFBLK, S_IFMT};

/// `SB_NOATIME` (include/linux/fs/super_types.h).
pub const SB_NOATIME: u32 = 1 << 10;

/// `STATX_*` request masks (uapi/linux/stat.h).
pub const STATX_TYPE: u32 = 0x0000_0001;
pub const STATX_MODE: u32 = 0x0000_0002;
pub const STATX_NLINK: u32 = 0x0000_0004;
pub const STATX_UID: u32 = 0x0000_0008;
pub const STATX_GID: u32 = 0x0000_0010;
pub const STATX_ATIME: u32 = 0x0000_0020;
pub const STATX_MTIME: u32 = 0x0000_0040;
pub const STATX_CTIME: u32 = 0x0000_0080;
pub const STATX_INO: u32 = 0x0000_0100;
pub const STATX_SIZE: u32 = 0x0000_0200;
pub const STATX_BLOCKS: u32 = 0x0000_0400;
pub const STATX_BASIC_STATS: u32 = 0x0000_07ff;
pub const STATX_BTIME: u32 = 0x0000_0800;
pub const STATX_MNT_ID: u32 = 0x0000_1000;
pub const STATX_DIOALIGN: u32 = 0x0000_2000;
pub const STATX_MNT_ID_UNIQUE: u32 = 0x0000_4000;
/// `STATX_CHANGE_COOKIE` (include/linux/stat.h).
pub const STATX_CHANGE_COOKIE: u32 = 0x4000_0000;

/// `STATX_ATTR_*` (uapi/linux/stat.h).
pub const STATX_ATTR_AUTOMOUNT: u32 = 0x0000_1000;
pub const STATX_ATTR_MOUNT_ROOT: u32 = 0x0000_2000;
pub const STATX_ATTR_VERITY: u32 = 0x0010_0000;
pub const STATX_ATTR_DAX: u32 = 0x0020_0000;

/// `struct kstat` (include/linux/stat.h) value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kstat {
    pub dev: u64,
    pub ino: u64,
    pub mode: u32,
    pub nlink: u32,
    pub uid: u32,
    pub gid: u32,
    pub rdev: u64,
    pub size: i64,
    pub atime: i64,
    pub mtime: i64,
    pub ctime: i64,
    pub blksize: u32,
    pub blocks: u64,
    pub result_mask: u32,
    pub attributes: u32,
    pub attributes_mask: u32,
    pub change_cookie: u64,
    /// `mnt_id` / `mnt_id_unique` (include/linux/stat.h).
    pub mnt_id: u64,
}

/// `generic_fillattr()` (fs/stat.c:82): map the inode
/// fields onto the kstat. `s_blocksize` / `s_dev`
/// come from the owning superblock.
pub fn generic_fillattr(
    inode: &Inode,
    s_dev: u64,
    s_blocksize: u32,
    request_mask: u32,
) -> Kstat {
    let mut stat = Kstat {
        dev: s_dev,
        ino: inode.i_ino,
        mode: inode.i_mode,
        nlink: inode.i_nlink,
        uid: inode.i_uid,
        gid: inode.i_gid,
        rdev: inode.i_rdev,
        size: inode.i_size,
        atime: inode.i_atime,
        mtime: inode.i_mtime,
        ctime: inode.i_ctime,
        blksize: s_blocksize,
        blocks: inode.i_blocks,
        ..Default::default()
    };
    if request_mask & STATX_CHANGE_COOKIE != 0 {
        // `IS_I_VERSION` model: generation present.
        stat.result_mask |= STATX_CHANGE_COOKIE;
        stat.change_cookie = u64::from(inode.i_generation);
    }
    stat
}

/// The `i_op->getattr` hook signature.
pub type GetattrHook<'a> = &'a mut dyn FnMut(&Inode) -> Result<Kstat, i32>;

/// `vfs_getattr_nosec()` (fs/stat.c:181): the basic
/// stats mask, `SB_NOATIME` atime suppression, the
/// `i_op->getattr` hook seam, and the block-device
/// override seam.
pub fn vfs_getattr_nosec(
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    inodes: &InodeTable,
    path: Path,
    request_mask: u32,
    getattr: Option<GetattrHook<'_>>,
) -> Result<Kstat, i32> {
    let Some(dentry) = dentries.get(path.dentry) else {
        return Err(-ENOENT);
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return Err(-ENOENT);
    };
    let inode = *inode;
    let sb = reg.get(inode.i_sb);
    if let Some(getattr) = getattr {
        // The `i_op->getattr` hook may override the
        // pre-set masks (upstream comment).
        return getattr(&inode);
    }
    let mut stat = generic_fillattr(
        &inode,
        sb.map(|s| s.s_dev).unwrap_or(0),
        sb.map(|s| s.s_blocksize).unwrap_or(4096),
        request_mask,
    );
    stat.result_mask |= STATX_BASIC_STATS;
    if sb.is_some_and(|sb| sb.s_flags & SB_NOATIME != 0) {
        stat.result_mask &= !STATX_ATIME;
    }
    stat.attributes_mask = STATX_ATTR_AUTOMOUNT | STATX_ATTR_DAX | STATX_ATTR_VERITY;
    if inode.i_mode & S_IFMT == S_IFBLK {
        // `bdev_statx` override seam: no-op model.
    }
    Ok(stat)
}

/// `vfs_getattr()` (fs/stat.c:258): the security seam
/// (0) then `vfs_getattr_nosec`.
pub fn vfs_getattr(
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    inodes: &InodeTable,
    path: Path,
    request_mask: u32,
    getattr: Option<GetattrHook<'_>>,
) -> Result<Kstat, i32> {
    vfs_getattr_nosec(reg, dentries, inodes, path, request_mask, getattr)
}

/// `vfs_fstat()` (fs/stat.c:280): stat through the
/// file's path.
pub fn vfs_fstat(
    files: &FileTable,
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    inodes: &InodeTable,
    file: usize,
) -> Result<Kstat, i32> {
    let Some(f) = files.get(file) else {
        return Err(-EBADF);
    };
    vfs_getattr(reg, dentries, inodes, f.f_path, STATX_BASIC_STATS, None)
}
