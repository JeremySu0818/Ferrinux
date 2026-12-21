//! `vfs_fallocate()` (fs/open.c:256) and
//! `ksys_fallocate()` (fs/open.c:351) on the
//! fs-core tables. The `f_op->fallocate` handler
//! is a caller seam (absent → `-EOPNOTSUPP`);
//! `security_file_permission`, `fsnotify_file_area_perm`
//! and `fsnotify_modify` are recorded as 0 / no-op
//! seams.

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::open::FileTable;
use super::superblock::FileSystemRegistry;
use super::{
    EBADF, EFBIG, EINVAL, EISDIR, ENODEV, EOPNOTSUPP, EPERM, ESPIPE, ETXTBSY, FMODE_WRITE, S_IFBLK,
    S_IFDIR, S_IFIFO, S_IFMT, S_IFREG, S_SWAPFILE,
};

/// `FALLOC_FL_*` (uapi/linux/falloc.h).
pub const FALLOC_FL_KEEP_SIZE: u32 = 0x01;
pub const FALLOC_FL_PUNCH_HOLE: u32 = 0x02;
pub const FALLOC_FL_COLLAPSE_RANGE: u32 = 0x08;
pub const FALLOC_FL_ZERO_RANGE: u32 = 0x10;
pub const FALLOC_FL_INSERT_RANGE: u32 = 0x20;
pub const FALLOC_FL_UNSHARE_RANGE: u32 = 0x40;
pub const FALLOC_FL_WRITE_ZEROES: u32 = 0x80;
/// `FALLOC_FL_MODE_MASK` (include/linux/falloc.h).
pub const FALLOC_FL_MODE_MASK: u32 = 0xFE;

/// The `f_op->fallocate` hook signature:
/// `(mode, offset, len) -> error`.
pub type FallocateHook<'a> = &'a mut dyn FnMut(u32, i64, i64) -> i32;

/// `vfs_fallocate()` (fs/open.c:256).
#[allow(clippy::too_many_arguments)] // the pinned vfs_fallocate context
pub fn vfs_fallocate(
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    inodes: &InodeTable,
    files: &FileTable,
    file: usize,
    mode: u32,
    offset: i64,
    len: i64,
    fallocate: Option<FallocateHook<'_>>,
) -> i32 {
    let Some(f) = files.get(file) else {
        return -EBADF;
    };
    let Some(dentry) = dentries.get(f.f_path.dentry) else {
        return -EBADF;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -EBADF;
    };
    let inode = *inode;
    if offset < 0 || len <= 0 {
        return -EINVAL;
    }
    if mode & !(FALLOC_FL_MODE_MASK | FALLOC_FL_KEEP_SIZE) != 0 {
        return -EOPNOTSUPP;
    }
    match mode & FALLOC_FL_MODE_MASK {
        0 | FALLOC_FL_UNSHARE_RANGE | FALLOC_FL_ZERO_RANGE => {}
        FALLOC_FL_PUNCH_HOLE => {
            if mode & FALLOC_FL_KEEP_SIZE == 0 {
                return -EOPNOTSUPP;
            }
        }
        FALLOC_FL_COLLAPSE_RANGE | FALLOC_FL_INSERT_RANGE | FALLOC_FL_WRITE_ZEROES => {
            if mode & FALLOC_FL_KEEP_SIZE != 0 {
                return -EOPNOTSUPP;
            }
        }
        _ => return -EOPNOTSUPP,
    }
    if f.f_mode & FMODE_WRITE == 0 {
        return -EBADF;
    }
    if (mode & !FALLOC_FL_KEEP_SIZE) != 0 && inode.is_append() {
        return -EPERM;
    }
    if inode.is_immutable() {
        return -EPERM;
    }
    if inode.i_flags & S_SWAPFILE != 0 {
        return -ETXTBSY;
    }
    if inode.i_mode & S_IFMT == S_IFIFO {
        return -ESPIPE;
    }
    if inode.i_mode & S_IFMT == S_IFDIR {
        return -EISDIR;
    }
    if inode.i_mode & S_IFMT != S_IFREG && inode.i_mode & S_IFMT != S_IFBLK {
        return -ENODEV;
    }
    // `check_add_overflow(offset, len, &sum)`.
    let Some(sum) = offset.checked_add(len) else {
        return -EFBIG;
    };
    if let Some(sb) = reg.get(inode.i_sb) {
        if sum as u64 > sb.s_maxbytes {
            return -EFBIG;
        }
    }
    let Some(fallocate) = fallocate else {
        return -EOPNOTSUPP;
    };
    fallocate(mode, offset, len)
}

/// `ksys_fallocate()` (fs/open.c:351): `-EBADF`
/// for an unknown fd, else `vfs_fallocate`.
#[allow(clippy::too_many_arguments)] // the pinned ksys_fallocate context
pub fn ksys_fallocate(
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    inodes: &InodeTable,
    files: &FileTable,
    file: usize,
    mode: u32,
    offset: i64,
    len: i64,
    fallocate: Option<FallocateHook<'_>>,
) -> i32 {
    if files.get(file).is_none() {
        return -EBADF;
    }
    vfs_fallocate(
        reg, dentries, inodes, files, file, mode, offset, len, fallocate,
    )
}
