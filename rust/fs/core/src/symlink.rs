//! `filename_symlinkat()` (fs/namei.c:5806),
//! `vfs_symlink()` (fs/namei.c:5778),
//! `filename_unlinkat()` (fs/namei.c:5682) and
//! `filename_rmdir()` (fs/namei.c:5560) on the
//! fs-core tables. The parent resolution
//! (`filename_parentat`) and write gate are caller
//! callbacks; delegation and ESTALE retry loops are
//! recorded absences (single attempt).

use super::create::{may_create_dentry, vfs_rmdir, vfs_unlink};
use super::dentry::DentryTable;
use super::filename_create::start_creating_path;
use super::inode::InodeTable;
use super::mount::Path;
use super::permission::Cred;
use super::superblock::FileSystemRegistry;
use super::{ENAMETOOLONG, ENOENT, NIL, S_IFDIR, S_IFLNK, S_IFMT};

/// `vfs_symlink()` (fs/namei.c:5778): `may_create_dentry`,
/// then the `i_op->symlink` callback creates the
/// symlink inode (mode `S_IFLNK | 0o777`, size = target
/// length, target stored on the inode).
pub fn vfs_symlink(
    reg: &FileSystemRegistry,
    cred: &Cred,
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    dentry: usize,
    target: &[u8],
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
    if target.len() > 256 {
        return -ENAMETOOLONG; // model capacity (upstream: page cache)
    }
    if let Some(inode_obj) = inodes.get_mut(inode) {
        inode_obj.i_mode = S_IFLNK | 0o777;
        inode_obj.i_size = target.len() as i64;
        inode_obj.i_nlink = 1;
        inode_obj.link_target[..target.len()].copy_from_slice(target);
        inode_obj.link_target_len = target.len();
    }
    dentries.d_add(dentry, inode);
    0
}

/// `filename_symlinkat()` (fs/namei.c:5806):
/// `filename_create` for the new name, then
/// `vfs_symlink` with the target.
#[allow(clippy::too_many_arguments)] // the pinned filename_symlinkat context
pub fn filename_symlinkat(
    reg: &FileSystemRegistry,
    cred: &Cred,
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    from: &[u8],
    to: &[u8],
    parentat: &mut dyn FnMut() -> Result<Path, i32>,
    want_write: &mut dyn FnMut() -> i32,
) -> i32 {
    let path = match start_creating_path(dentries, to, 0, parentat, want_write) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let parent = dentries.get(path.dentry).map(|d| d.parent).unwrap_or(NIL);
    let parent_sb = inodes
        .get(dentries.get(parent).map(|d| d.d_inode).unwrap_or(NIL))
        .map(|i| i.i_sb)
        .unwrap_or(0);
    vfs_symlink(
        reg,
        cred,
        inodes,
        dentries,
        path.dentry,
        from,
        |inodes, _p| inodes.new_inode(parent_sb),
    )
}

/// Split `name` into (parent_path via `parentat`,
/// last component, trailing-slash flag).
fn last_component(name: &[u8]) -> Option<(&[u8], bool)> {
    let trailing = name.last() == Some(&b'/');
    let trimmed = if trailing {
        &name[..name.len() - 1]
    } else {
        name
    };
    let last = match trimmed.iter().rposition(|b| *b == b'/') {
        Some(pos) => &trimmed[pos + 1..],
        None => trimmed,
    };
    if last.is_empty() {
        None
    } else {
        Some((last, trailing))
    }
}

/// `filename_unlinkat()` (fs/namei.c:5682): resolve
/// the parent, take the write gate, and `vfs_unlink`
/// the resolved entry.
pub fn filename_unlinkat(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    name: &[u8],
    parentat: &mut dyn FnMut() -> Result<Path, i32>,
    want_write: &mut dyn FnMut() -> i32,
) -> i32 {
    let Some((last, trailing)) = last_component(name) else {
        return -ENOENT;
    };
    let parent = match parentat() {
        Ok(p) => p,
        Err(e) => return e,
    };
    let err = want_write();
    if err != 0 {
        return err;
    }
    let Some(d) = dentries.d_lookup(parent.dentry, last) else {
        return -ENOENT;
    };
    if trailing {
        // A trailing slash requires a directory.
        let is_dir = inodes
            .get(dentries.get(d).map(|dd| dd.d_inode).unwrap_or(NIL))
            .is_some_and(|i| i.i_mode & S_IFMT == S_IFDIR);
        return if is_dir { -21 } else { -20 }; // -EISDIR / -ENOTDIR
    }
    vfs_unlink(inodes, dentries, parent.dentry, d)
}

/// `filename_rmdir()` (fs/namei.c:5560): the
/// `AT_REMOVEDIR` counterpart via `vfs_rmdir`.
pub fn filename_rmdir(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    name: &[u8],
    parentat: &mut dyn FnMut() -> Result<Path, i32>,
    want_write: &mut dyn FnMut() -> i32,
) -> i32 {
    let Some((last, _trailing)) = last_component(name) else {
        return -ENOENT;
    };
    let parent = match parentat() {
        Ok(p) => p,
        Err(e) => return e,
    };
    let err = want_write();
    if err != 0 {
        return err;
    }
    let Some(d) = dentries.d_lookup(parent.dentry, last) else {
        return -ENOENT;
    };
    vfs_rmdir(inodes, dentries, parent.dentry, d)
}
