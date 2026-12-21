//! `may_delete_dentry()` (fs/namei.c:3684) and the
//! `vfs_rename()` decision legs (fs/namei.c:6080)
//! on the fs-core tables. The `->rename` callback
//! is a caller seam; inode locking, delegation,
//! whiteout and cross-device legs are recorded
//! absences (single-attempt model).

use super::create::may_create_dentry;
use super::dentry::DentryTable;
use super::inode::{Inode, InodeTable};
use super::permission::{inode_permission, Cred};
use super::superblock::FileSystemRegistry;
use super::{
    CAP_FOWNER, EBUSY, EISDIR, ENOENT, ENOTDIR, EPERM, MAY_EXEC, MAY_WRITE, NIL, S_ISVTX,
    S_SWAPFILE,
};

/// `check_sticky()` (include/linux/fs.h:3586) +
/// `__check_sticky()` (fs/namei.c:3651): in a sticky
/// directory only the file's owner, the directory's
/// owner, or `CAP_FOWNER` may delete.
pub fn check_sticky(cred: &Cred, dir: &Inode, inode: &Inode) -> bool {
    if dir.i_mode & S_ISVTX == 0 {
        return false;
    }
    if inode.i_uid == cred.fsuid || dir.i_uid == cred.fsuid {
        return false;
    }
    !cred.has_cap(CAP_FOWNER)
}

/// `may_delete_dentry()` (fs/namei.c:3684): negative
/// victim, parent write/execute permission, append/
/// immutable/swapfile and sticky gates, type checks.
pub fn may_delete_dentry(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &InodeTable,
    dir: usize,
    victim: usize,
    isdir: bool,
) -> i32 {
    let Some(d) = dentries.get(victim) else {
        return -ENOENT;
    };
    if d.is_negative() {
        return -ENOENT;
    }
    let Some(dir_inode) = inodes.get(dir) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(d.d_inode) else {
        return -ENOENT;
    };
    let err = inode_permission(reg, cred, dir_inode, MAY_WRITE | MAY_EXEC);
    if err != 0 {
        return err;
    }
    if dir_inode.is_append() {
        return -EPERM;
    }
    if check_sticky(cred, dir_inode, inode)
        || inode.is_append()
        || inode.is_immutable()
        || inode.i_flags & S_SWAPFILE != 0
    {
        return -EPERM;
    }
    if isdir {
        if !inode.is_dir() {
            return -ENOTDIR;
        }
        if d.parent == victim {
            return -EBUSY; // IS_ROOT
        }
    } else if inode.is_dir() {
        return -EISDIR;
    }
    if !dir_inode.allocated {
        return -ENOENT; // IS_DEADDIR
    }
    0
}

/// `RENAME_EXCHANGE` (uapi/linux/fs.h).
pub const RENAME_EXCHANGE: u32 = 1 << 1;

/// The `vfs_rename()` decision legs (fs/namei.c:6080):
/// source/target identity, the delete/create gates,
/// cross-directory write permissions, swapfile and
/// mountpoint gates, then the `->rename` callback.
/// `old_dir` / `new_dir` are inode handles;
/// `old_dentry` / `new_dentry` are dentry handles.
#[allow(clippy::too_many_arguments)] // the pinned vfs_rename context
pub fn vfs_rename(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &mut DentryTable,
    inodes: &mut InodeTable,
    old_dir: usize,
    new_dir: usize,
    old_dentry: usize,
    new_dentry: usize,
    flags: u32,
    has_rename_op: bool,
    old_is_mountpoint: bool,
    new_is_mountpoint: bool,
    rename: &mut dyn FnMut() -> i32,
) -> i32 {
    let source = dentries.get(old_dentry).map(|d| d.d_inode).unwrap_or(NIL);
    let target = dentries.get(new_dentry).map(|d| d.d_inode).unwrap_or(NIL);
    if source != NIL && source == target {
        return 0;
    }
    let is_dir = inodes.get(source).is_some_and(|i| i.is_dir());
    let err = may_delete_dentry(reg, cred, dentries, inodes, old_dir, old_dentry, is_dir);
    if err != 0 {
        return err;
    }
    let new_is_dir = inodes.get(target).is_some_and(|i| i.is_dir());
    let err = if target == NIL {
        may_create_dentry(reg, cred, dentries, inodes, new_dir, new_dentry)
    } else if flags & RENAME_EXCHANGE == 0 {
        may_delete_dentry(reg, cred, dentries, inodes, new_dir, new_dentry, is_dir)
    } else {
        may_delete_dentry(reg, cred, dentries, inodes, new_dir, new_dentry, new_is_dir)
    };
    if err != 0 {
        return err;
    }
    if !has_rename_op {
        return -EPERM;
    }
    if new_dir != old_dir {
        if is_dir {
            if let Some(source_inode) = inodes.get(source) {
                let err = inode_permission(reg, cred, source_inode, MAY_WRITE);
                if err != 0 {
                    return err;
                }
            }
        }
        if flags & RENAME_EXCHANGE != 0 && new_is_dir {
            if let Some(target_inode) = inodes.get(target) {
                let err = inode_permission(reg, cred, target_inode, MAY_WRITE);
                if err != 0 {
                    return err;
                }
            }
        }
    }
    let swapfile = inodes
        .get(source)
        .is_some_and(|i| i.i_flags & S_SWAPFILE != 0)
        || inodes
            .get(target)
            .is_some_and(|i| i.i_flags & S_SWAPFILE != 0);
    if swapfile {
        return -EPERM;
    }
    if old_is_mountpoint || new_is_mountpoint {
        return -EBUSY;
    }
    rename()
}
