//! `vfs_truncate()` (fs/open.c:72) and
//! `do_ftruncate()` (fs/open.c:170) on the fs-core
//! tables, both through the landed `do_truncate`
//! (`notify_change` with `ATTR_SIZE`). `mnt_want_write`
//! / `fsnotify_truncate_perm` /
//! `security_path_truncate` / `break_lease` are 0
//! seams; the page-cache truncate half is a recorded
//! absence.

use super::dentry::DentryTable;
use super::dentry_open::{do_truncate, get_write_access, put_write_access};
use super::fdtable::FdTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::FileTable;
use super::permission::{inode_permission, Cred};
use super::superblock::FileSystemRegistry;
use super::{
    EBADF, EINVAL, EISDIR, ENOENT, EPERM, ESTALE, FMODE_WRITE, LOOKUP_FOLLOW, LOOKUP_REVAL,
    MAY_WRITE, NIL, S_IFDIR, S_IFMT, S_IFREG,
};

/// `MAX_NON_LFS` (include/linux/fs.h:1318).
pub const MAX_NON_LFS: i64 = (1i64 << 31) - 1;
/// `O_LARGEFILE` (uapi/asm-generic/fcntl.h).
pub const O_LARGEFILE: u32 = 1 << 15;
/// `FTRUNCATE_LFS` (include/linux/syscalls.h).
pub const FTRUNCATE_LFS: u32 = 1;

/// `vfs_truncate()` (fs/open.c:72): directory and
/// non-regular gates, `MAY_WRITE` permission, the
/// append-only rule, write access, then `do_truncate`.
pub fn vfs_truncate(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    path: Path,
    length: i64,
) -> i32 {
    let Some(dentry) = dentries.get(path.dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -ENOENT;
    };
    if inode.i_mode & S_IFMT == S_IFDIR {
        return -EISDIR;
    }
    if inode.i_mode & S_IFMT != S_IFREG {
        return -EINVAL;
    }
    let inode_handle = dentry.d_inode;
    let err = inode_permission(reg, cred, inode, MAY_WRITE);
    if err != 0 {
        return err;
    }
    if inode.is_append() {
        return -EPERM;
    }
    let err = get_write_access(inodes, inode_handle);
    if err != 0 {
        return err;
    }
    let err = do_truncate(reg, cred, dentries, inodes, path.dentry, length);
    put_write_access(inodes, inode_handle);
    err
}

/// `do_ftruncate()` (fs/open.c:170): regular + write
/// gates, the `MAX_NON_LFS` large-file rule, the
/// append-only rule, then `do_truncate`.
#[allow(clippy::too_many_arguments)] // the pinned do_ftruncate context
pub fn do_ftruncate(
    reg: &FileSystemRegistry,
    cred: &Cred,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    file: usize,
    length: i64,
    flags: u32,
) -> i32 {
    let Some(f) = files.get(file) else {
        return -ENOENT;
    };
    let Some(dentry) = dentries.get(f.f_path.dentry) else {
        return -ENOENT;
    };
    if dentry.d_inode == NIL {
        return -ENOENT;
    }
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -ENOENT;
    };
    if inode.i_mode & S_IFMT != S_IFREG || f.f_mode & FMODE_WRITE == 0 {
        return -EINVAL;
    }
    if length > MAX_NON_LFS && f.f_flags & O_LARGEFILE == 0 && flags & FTRUNCATE_LFS == 0 {
        return -EINVAL;
    }
    if inode.is_append() {
        return -EPERM;
    }
    do_truncate(reg, cred, dentries, inodes, f.f_path.dentry, length)
}

/// `ksys_ftruncate()` (fs/open.c:198): negative
/// length → `-EINVAL`, empty fd → `-EBADF`,
/// else `do_ftruncate`.
#[allow(clippy::too_many_arguments)] // the pinned ksys_ftruncate context
pub fn ksys_ftruncate(
    reg: &FileSystemRegistry,
    cred: &Cred,
    fds: &FdTable,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    fd: usize,
    length: i64,
    flags: u32,
) -> i32 {
    if length < 0 {
        return -EINVAL;
    }
    let Some(entry) = fds.get(fd) else {
        return -EBADF;
    };
    if entry.file == NIL || !entry.allocated {
        return -EBADF;
    }
    do_ftruncate(
        reg, cred, files, dentries, inodes, entry.file, length, flags,
    )
}

/// `ksys_truncate()` (fs/open.c:129): negative
/// length → `-EINVAL`, then `filename_lookup`
/// with `LOOKUP_FOLLOW` (a caller hook here —
/// no userspace-string resolver exists yet),
/// `vfs_truncate`, and a single `-ESTALE`
/// retry with `LOOKUP_REVAL`.
#[allow(clippy::too_many_arguments)] // the pinned ksys_truncate context
pub fn ksys_truncate(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    length: i64,
    lookup: &mut dyn FnMut(u32) -> Result<Path, i32>,
) -> i32 {
    if length < 0 {
        return -EINVAL;
    }
    let mut lookup_flags = LOOKUP_FOLLOW;
    loop {
        let path = match lookup(lookup_flags) {
            Ok(path) => path,
            Err(e) => return e,
        };
        let err = vfs_truncate(reg, cred, dentries, inodes, path, length);
        if err == -ESTALE && lookup_flags & LOOKUP_REVAL == 0 {
            lookup_flags |= LOOKUP_REVAL;
            continue;
        }
        return err;
    }
}
