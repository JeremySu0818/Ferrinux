//! `filename_mknodat()` (fs/namei.c:5298) and
//! `filename_mkdirat()` (fs/namei.c:5432), plus
//! `vfs_create()` (fs/namei.c:4183) and the
//! `new_decode_dev` encoding. The delegation and
//! ESTALE retry loops are recorded absences (single
//! attempt, `LOOKUP_REVAL` retry is the caller's).

use super::create::{may_create_dentry, vfs_mkdir, vfs_mknod};
use super::dentry::DentryTable;
use super::filename_create::start_creating_path;
use super::inode::InodeTable;
use super::mount::Path;
use super::permission::Cred;
use super::superblock::FileSystemRegistry;
use super::{
    EINVAL, ENOENT, EPERM, LOOKUP_DIRECTORY, NIL, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFMT,
    S_IFREG, S_IFSOCK,
};

/// `MINORBITS` / `MKDEV` (include/linux/kdev_t.h).
pub const MINORBITS: u32 = 20;

/// `new_decode_dev()` (include/linux/kdev_t.h:46):
/// unpack the syscalls' encoded dev into `dev_t`.
pub fn new_decode_dev(dev: u32) -> u64 {
    let major = (dev & 0xfff00) >> 8;
    let minor = (dev & 0xff) | ((dev >> 12) & 0xfff00);
    ((major as u64) << MINORBITS) | minor as u64
}

/// `new_encode_dev()` (include/linux/kdev_t.h:39).
pub fn new_encode_dev(dev: u64) -> u32 {
    let major = (dev >> MINORBITS) as u32;
    let minor = (dev & ((1u64 << MINORBITS) - 1)) as u32;
    (minor & 0xff) | (major << 8) | ((minor & !0xff) << 12)
}

/// `may_mknod()` (fs/namei.c:5281): the type gate —
/// regular, device, fifo and socket types are
/// allowed (mode 0 means regular); directories and
/// anything else are rejected.
pub fn may_mknod(mode: u32) -> Result<(), i32> {
    match mode & S_IFMT {
        S_IFREG | S_IFCHR | S_IFBLK | S_IFIFO | S_IFSOCK | 0 => Ok(()),
        S_IFDIR => Err(-EPERM),
        _ => Err(-EINVAL),
    }
}

/// `vfs_create()` (fs/namei.c:4183): regular-file
/// creation under the parent — `may_create_dentry`,
/// then the `i_op->create` callback.
pub fn vfs_create(
    reg: &FileSystemRegistry,
    cred: &Cred,
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    dentry: usize,
    mode: u32,
    create_inode: impl FnOnce(&mut InodeTable, usize) -> Result<usize, i32>,
) -> i32 {
    let Some(d) = dentries.get(dentry) else {
        return -ENOENT;
    };
    let parent = d.parent;
    let Some(parent_d) = dentries.get(parent) else {
        return -ENOENT;
    };
    let err = may_create_dentry(reg, cred, dentries, inodes, parent_d.d_inode, dentry);
    if err != 0 {
        return err;
    }
    let Ok(inode) = create_inode(inodes, parent_d.d_inode) else {
        return -12; // -ENOMEM
    };
    if let Some(inode_obj) = inodes.get_mut(inode) {
        inode_obj.i_mode = S_IFREG | mode;
        inode_obj.i_nlink = 1;
    }
    dentries.d_add(dentry, inode);
    0
}

/// `filename_mknodat()` (fs/namei.c:5298): the type
/// gate, `filename_create`, then the per-type
/// dispatch (`vfs_create` for regular files,
/// `vfs_mknod` with the decoded device for devices,
/// `vfs_mknod` with dev 0 for fifos/sockets).
#[allow(clippy::too_many_arguments)] // the pinned filename_mknodat context
pub fn filename_mknodat(
    reg: &FileSystemRegistry,
    cred: &Cred,
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    name: &[u8],
    mode: u32,
    dev: u32,
    parentat: &mut dyn FnMut() -> Result<Path, i32>,
    want_write: &mut dyn FnMut() -> i32,
) -> i32 {
    if let Err(e) = may_mknod(mode) {
        return e;
    }
    let path = match start_creating_path(dentries, name, 0, parentat, want_write) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let parent = dentries.get(path.dentry).map(|d| d.parent).unwrap_or(NIL);
    let parent_sb = inodes
        .get(dentries.get(parent).map(|d| d.d_inode).unwrap_or(NIL))
        .map(|i| i.i_sb)
        .unwrap_or(0);
    match mode & S_IFMT {
        0 | S_IFREG => vfs_create(
            reg,
            cred,
            inodes,
            dentries,
            path.dentry,
            mode,
            |inodes, _p| inodes.new_inode(parent_sb),
        ),
        S_IFCHR | S_IFBLK => vfs_mknod(
            inodes,
            dentries,
            parent,
            path.dentry,
            mode,
            new_decode_dev(dev),
            |inodes, _p| inodes.new_inode(parent_sb),
        ),
        S_IFIFO | S_IFSOCK => vfs_mknod(
            inodes,
            dentries,
            parent,
            path.dentry,
            mode,
            0,
            |inodes, _p| inodes.new_inode(parent_sb),
        ),
        _ => -EINVAL,
    }
}

/// `filename_mkdirat()` (fs/namei.c:5432):
/// `filename_create` with `LOOKUP_DIRECTORY`, then
/// `vfs_mkdir`.
pub fn filename_mkdirat(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    name: &[u8],
    mode: u32,
    parentat: &mut dyn FnMut() -> Result<Path, i32>,
    want_write: &mut dyn FnMut() -> i32,
) -> i32 {
    let path = match start_creating_path(dentries, name, LOOKUP_DIRECTORY, parentat, want_write) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let parent = dentries.get(path.dentry).map(|d| d.parent).unwrap_or(NIL);
    let parent_sb = inodes
        .get(dentries.get(parent).map(|d| d.d_inode).unwrap_or(NIL))
        .map(|i| i.i_sb)
        .unwrap_or(0);
    vfs_mkdir(inodes, dentries, parent, path.dentry, mode, |inodes, _p| {
        inodes.new_inode(parent_sb)
    })
}
