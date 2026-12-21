//! `vfs_mkdir()` / `vfs_mknod()` (fs/namei.c):
//! inode creation + dentry instantiation through the
//! parent's `i_op` (modeled as caller callbacks).

use super::dentry::DentryTable;
use super::inode::{init_special_inode, InodeTable};
use super::{EEXIST, ENOMEM, ENOENT, ENOTDIR, EPERM, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFREG, S_IFSOCK};

/// `vfs_mkdir()` (fs/namei.c): create a directory
/// inode under `parent` and instantiate `dentry`.
/// `create_inode` models `dir->i_op->mkdir`.
pub fn vfs_mkdir(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    parent: usize,
    dentry: usize,
    mode: u32,
    create_inode: impl FnOnce(&mut InodeTable, usize) -> Result<usize, i32>,
) -> i32 {
    let Some(parent_d) = dentries.get(parent) else {
        return -ENOENT;
    };
    let Some(parent_inode) = inodes.get(parent_d.d_inode) else {
        return -ENOTDIR;
    };
    if !parent_inode.is_dir() {
        return -ENOTDIR;
    }
    let Some(_d) = dentries.get(dentry) else {
        return -ENOENT;
    };
    if dentries.d_lookup(parent, dentries.get(dentry).unwrap().name_str()).is_some() {
        return -EEXIST;
    }
    let Ok(inode) = create_inode(inodes, parent_d.d_inode) else {
        return -ENOMEM;
    };
    if let Some(inode_obj) = inodes.get_mut(inode) {
        inode_obj.i_mode = S_IFDIR | mode;
        inode_obj.i_nlink = 2;
    }
    dentries.d_add(dentry, inode);
    0
}

/// `vfs_mknod()` (fs/namei.c): create a special inode
/// (regular, fifo, socket, symlink, block or char
/// device) under `parent`.
pub fn vfs_mknod(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    parent: usize,
    dentry: usize,
    mode: u32,
    rdev: u64,
    create_inode: impl FnOnce(&mut InodeTable, usize) -> Result<usize, i32>,
) -> i32 {
    let Some(parent_d) = dentries.get(parent) else {
        return -ENOENT;
    };
    let Some(parent_inode) = inodes.get(parent_d.d_inode) else {
        return -ENOTDIR;
    };
    if !parent_inode.is_dir() {
        return -ENOTDIR;
    }
    let Some(_d) = dentries.get(dentry) else {
        return -ENOENT;
    };
    if dentries
        .d_lookup(parent, dentries.get(dentry).unwrap().name_str())
        .is_some()
    {
        return -EEXIST;
    }
    let type_bits = mode & 0o170000;
    if !matches!(
        type_bits,
        S_IFREG | S_IFCHR | S_IFBLK | S_IFIFO | S_IFSOCK | S_IFLNK
    ) {
        return -21; // -EISDIR
    }
    let Ok(inode) = create_inode(inodes, parent_d.d_inode) else {
        return -ENOMEM;
    };
    if let Some(inode_obj) = inodes.get_mut(inode) {
        init_special_inode(inode_obj, mode, rdev);
        if type_bits != S_IFDIR {
            inode_obj.i_nlink = 1;
        }
    }
    dentries.d_add(dentry, inode);
    0
}

/// `vfs_unlink()` (fs/namei.c): remove a non-directory
/// entry; decrement the inode's nlink.
pub fn vfs_unlink(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    parent: usize,
    dentry: usize,
) -> i32 {
    let Some(d) = dentries.get(dentry) else {
        return -ENOENT;
    };
    if d.parent != parent || d.is_negative() {
        return -ENOENT;
    }
    let Some(inode) = inodes.get(d.d_inode) else {
        return -ENOENT;
    };
    if inode.is_dir() {
        return -21; // -EISDIR
    }
    if let Some(inode_obj) = inodes.get_mut(d.d_inode) {
        inode_obj.i_nlink = inode_obj.i_nlink.saturating_sub(1);
        inode_obj.mark_dirty();
    }
    dentries.d_drop(dentry);
    dentries.dput(dentry);
    0
}

/// `vfs_rmdir()` (fs/namei.c): remove an empty
/// directory; decrement nlink by 2.
pub fn vfs_rmdir(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    parent: usize,
    dentry: usize,
) -> i32 {
    let Some(d) = dentries.get(dentry) else {
        return -ENOENT;
    };
    if d.parent != parent || d.is_negative() {
        return -ENOENT;
    }
    let Some(inode) = inodes.get(d.d_inode) else {
        return -ENOENT;
    };
    if !inode.is_dir() {
        return -ENOTDIR;
    }
    if inode.i_nlink != 2 {
        return -95; // -ENOTEMPTY
    }
    if let Some(inode_obj) = inodes.get_mut(d.d_inode) {
        inode_obj.i_nlink = inode_obj.i_nlink.saturating_sub(2);
        inode_obj.mark_dirty();
    }
    dentries.d_drop(dentry);
    dentries.dput(dentry);
    0
}

/// `vfs_mknod` permission guard: creating special
/// files requires `CAP_MKNOD` (upstream `inode_permission`
/// + `capable`). Modeled as a capability flag.
pub fn mknod_capable(cap_mknod: bool) -> i32 {
    if cap_mknod {
        0
    } else {
        -EPERM
    }
}
