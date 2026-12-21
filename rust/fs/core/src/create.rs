//! `vfs_mkdir()` / `vfs_mknod()` (fs/namei.c):
//! inode creation + dentry instantiation through the
//! parent's `i_op` (modeled as caller callbacks).

use super::dentry::DentryTable;
use super::inode::{init_special_inode, Inode, InodeTable};
use super::permission::{inode_permission, Cred};
use super::superblock::FileSystemRegistry;
use super::{
    EACCES, EEXIST, EISDIR, ENOENT, ENOMEM, ENOTDIR, ENOTEMPTY, EPERM, MAY_EXEC, MAY_WRITE, NIL,
    S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFMT, S_IFREG, S_IFSOCK, S_ISVTX,
};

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
    if dentries
        .d_lookup(parent, dentries.get(dentry).unwrap().name_str())
        .is_some()
    {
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
        return -EISDIR;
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
        return -EISDIR;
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
        return -ENOTEMPTY;
    }
    // The `->rmdir` emptiness check: any hashed child
    // entry (file or subdirectory) blocks removal.
    if dentries
        .dentries
        .iter()
        .flatten()
        .any(|c| c.allocated && c.hashed && c.parent == dentry)
    {
        return -ENOTEMPTY;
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

/// `may_create_dentry()` (fs/namei.c:3737): the child
/// must not exist, the parent must be live, and the
/// caller needs `MAY_WRITE | MAY_EXEC` on the parent.
/// `dir` is the parent inode handle; `child` is the
/// new dentry handle (negative in the normal path).
pub fn may_create_dentry(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &InodeTable,
    dir: usize,
    child: usize,
) -> i32 {
    if let Some(child_d) = dentries.get(child) {
        if child_d.d_inode != NIL {
            return -EEXIST;
        }
    }
    let Some(dir_inode) = inodes.get(dir) else {
        return -ENOENT; // IS_DEADDIR model
    };
    if !dir_inode.allocated {
        return -ENOENT;
    }
    inode_permission(reg, cred, dir_inode, MAY_WRITE | MAY_EXEC)
}

/// `may_create_in_sticky()` (fs/namei.c:1416): block
/// an `O_CREAT` open of an existing FIFO / regular
/// file in a sticky directory when the protected_*
/// sysctls say so and the caller owns neither the
/// file nor the directory. `dir_mode` / `dir_uid` are
/// the parent directory's mode and owner.
#[allow(clippy::too_many_arguments)] // the pinned may_create_in_sticky context
pub fn may_create_in_sticky(
    cred: &Cred,
    dir_mode: u32,
    dir_uid: u32,
    inode: &Inode,
    protected_fifos: i32,
    protected_regular: i32,
) -> i32 {
    if dir_mode & S_ISVTX == 0 {
        return 0;
    }
    if inode.i_mode & S_IFMT == S_IFREG && protected_regular == 0 {
        return 0;
    }
    if inode.i_mode & S_IFMT == S_IFIFO && protected_fifos == 0 {
        return 0;
    }
    if inode.i_uid == dir_uid {
        return 0;
    }
    if inode.i_uid == cred.fsuid {
        return 0;
    }
    if dir_mode & 0o002 != 0 {
        return -EACCES;
    }
    if dir_mode & 0o020 != 0 {
        if protected_fifos >= 2 && inode.i_mode & S_IFMT == S_IFIFO {
            return -EACCES;
        }
        if protected_regular >= 2 && inode.i_mode & S_IFMT == S_IFREG {
            return -EACCES;
        }
    }
    0
}
