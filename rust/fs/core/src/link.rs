//! `filename_linkat()` (fs/namei.c:5954),
//! `vfs_link()` (fs/namei.c:5880), `may_linkat()`
//! (fs/namei.c:1366) and `safe_hardlink_source()`
//! (fs/namei.c:1323) on the fs-core tables. The
//! `filename_lookup` and `filename_create` parent
//! resolution are caller callbacks; delegation and
//! ESTALE retry loops are recorded absences.

use super::create::may_create_dentry;
use super::dentry::DentryTable;
use super::filename_create::start_creating_path;
use super::inode::{Inode, InodeTable};
use super::mount::Path;
use super::permission::{inode_owner_or_capable, inode_permission, Cred};
use super::superblock::FileSystemRegistry;
use super::{
    EINVAL, EMLINK, ENOENT, EPERM, EXDEV, MAY_READ, MAY_WRITE, NIL, S_IFDIR, S_IFMT, S_IFREG,
};

/// `AT_SYMLINK_FOLLOW` (uapi/linux/fcntl.h).
pub const AT_SYMLINK_FOLLOW: u32 = 0x400;
/// `AT_EMPTY_PATH` (uapi/linux/fcntl.h).
pub const AT_EMPTY_PATH: u32 = 0x1000;
/// `S_ISUID` / `S_ISGID` / `S_IXGRP` (uapi/linux/stat.h).
pub const S_ISUID: u32 = 0o4000;
pub const S_ISGID: u32 = 0o2000;
pub const S_IXGRP: u32 = 0o010;

/// `safe_hardlink_source()` (fs/namei.c:1323): the
/// source must be a regular file, not setuid, not
/// executable-setgid, and readable + writable.
pub fn safe_hardlink_source(reg: &FileSystemRegistry, cred: &Cred, inode: &Inode) -> bool {
    if inode.i_mode & S_IFMT != S_IFREG {
        return false;
    }
    if inode.i_mode & S_ISUID != 0 {
        return false;
    }
    if inode.i_mode & (S_ISGID | S_IXGRP) == (S_ISGID | S_IXGRP) {
        return false;
    }
    inode_permission(reg, cred, inode, MAY_READ | MAY_WRITE) == 0
}

/// `may_linkat()` (fs/namei.c:1366): with
/// `sysctl_protected_hardlinks` the source owner,
/// `CAP_FOWNER`, or a safe source may link.
pub fn may_linkat(
    reg: &FileSystemRegistry,
    cred: &Cred,
    inode: &Inode,
    protected_hardlinks: bool,
) -> i32 {
    if !protected_hardlinks {
        return 0;
    }
    if safe_hardlink_source(reg, cred, inode) || inode_owner_or_capable(cred, inode) {
        return 0;
    }
    -EPERM
}

/// `vfs_link()` (fs/namei.c:5880): the create gate,
/// same-superblock check, append/immutable and
/// directory gates, link-count limits, then the
/// `->link` callback; success bumps `i_nlink` and
/// hashes the new dentry onto the source inode.
#[allow(clippy::too_many_arguments)] // the pinned vfs_link context
pub fn vfs_link(
    reg: &FileSystemRegistry,
    cred: &Cred,
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    old_dentry: usize,
    new_dentry: usize,
    max_links: u32,
    link: &mut dyn FnMut() -> i32,
) -> i32 {
    let Some(old) = dentries.get(old_dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(old.d_inode) else {
        return -ENOENT;
    };
    let inode = *inode;
    let Some(new) = dentries.get(new_dentry) else {
        return -ENOENT;
    };
    let parent = new.parent;
    let Some(parent_d) = dentries.get(parent) else {
        return -ENOENT;
    };
    let Some(dir_inode) = inodes.get(parent_d.d_inode) else {
        return -ENOENT;
    };
    let err = may_create_dentry(reg, cred, dentries, inodes, parent_d.d_inode, new_dentry);
    if err != 0 {
        return err;
    }
    if dir_inode.i_sb != inode.i_sb {
        return -EXDEV;
    }
    if inode.is_append() || inode.is_immutable() {
        return -EPERM;
    }
    if inode.i_mode & S_IFMT == S_IFDIR {
        return -EPERM;
    }
    if inode.i_nlink == 0 {
        return -ENOENT;
    }
    if max_links != 0 && inode.i_nlink >= max_links {
        return -EMLINK;
    }
    let err = link();
    if err != 0 {
        return err;
    }
    if let Some(inode_obj) = inodes.get_mut(old.d_inode) {
        inode_obj.i_nlink += 1;
    }
    dentries.d_add(new_dentry, old.d_inode);
    0
}

/// `filename_linkat()` (fs/namei.c:5954): flag
/// validation, source lookup, new-name creation,
/// the cross-mount check, `may_linkat`, then
/// `vfs_link`. `old_lookup` resolves the source
/// path; `new_parentat` resolves the new parent.
#[allow(clippy::too_many_arguments)] // the pinned filename_linkat context
pub fn filename_linkat(
    reg: &FileSystemRegistry,
    cred: &Cred,
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    new_name: &[u8],
    flags: u32,
    protected_hardlinks: bool,
    old_lookup: &mut dyn FnMut() -> Result<Path, i32>,
    new_parentat: &mut dyn FnMut() -> Result<Path, i32>,
    want_write: &mut dyn FnMut() -> i32,
    link: &mut dyn FnMut() -> i32,
) -> i32 {
    if flags & !(AT_SYMLINK_FOLLOW | AT_EMPTY_PATH) != 0 {
        return -EINVAL;
    }
    let old_path = match old_lookup() {
        Ok(p) => p,
        Err(e) => return e,
    };
    let new_path = match start_creating_path(dentries, new_name, 0, new_parentat, want_write) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if old_path.mnt != new_path.mnt {
        return -EXDEV;
    }
    let Some(old_inode) = inodes.get(
        dentries
            .get(old_path.dentry)
            .map(|d| d.d_inode)
            .unwrap_or(NIL),
    ) else {
        return -ENOENT;
    };
    let old_inode = *old_inode;
    let err = may_linkat(reg, cred, &old_inode, protected_hardlinks);
    if err != 0 {
        return err;
    }
    vfs_link(
        reg,
        cred,
        inodes,
        dentries,
        old_path.dentry,
        new_path.dentry,
        0,
        link,
    )
}
