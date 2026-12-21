//! `filename_renameat2()` (fs/namei.c:6252) — the
//! `renameat2` / `renameat` / `rename` syscall
//! driver above the landed `vfs_rename()` decision
//! legs. `filename_parentat` and `__start_renaming`
//! are caller seams (the lookup engine); flag,
//! cross-mount, `last_type`, `RENAME_NOREPLACE`,
//! trailing-slash and `RENAME_EXCHANGE` gates are
//! implemented here. `mnt_want_write`, LSM
//! `security_path_rename`, delegation and ESTALE
//! retry loops are recorded absences (single
//! attempt).

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::permission::Cred;
use super::rename::{vfs_rename, RENAME_EXCHANGE};
use super::superblock::FileSystemRegistry;
use super::{EBUSY, EEXIST, EINVAL, ENOTDIR, EXDEV, NIL};

/// `RENAME_NOREPLACE` (uapi/linux/fs.h).
pub const RENAME_NOREPLACE: u32 = 1 << 0;
/// `RENAME_WHITEOUT` (uapi/linux/fs.h).
pub const RENAME_WHITEOUT: u32 = 1 << 2;

/// `enum last_type` (fs/namei.c:135).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastType {
    Norm,
    Root,
    Dot,
    DotDot,
}

/// Result of `filename_parentat()` (fs/namei.c):
/// the parent path, the last-component kind, and
/// whether a trailing slash followed the last
/// component (`name[last.len] != '\0'`).
#[derive(Clone, Copy, Debug)]
pub struct ParentLookup {
    pub parent: Path,
    pub last_type: LastType,
    pub trailing_slash: bool,
}

/// Result of `__start_renaming()` (fs/namei.c):
/// resolved parent inodes and last-component
/// dentries, plus the `->rename` availability and
/// mountpoint flags the `vfs_rename` legs need.
#[derive(Clone, Copy, Debug)]
pub struct ResolvedRename {
    pub old_dir: usize,
    pub new_dir: usize,
    pub old_dentry: usize,
    pub new_dentry: usize,
    pub has_rename_op: bool,
    pub old_is_mountpoint: bool,
    pub new_is_mountpoint: bool,
}

/// `d_is_dir()` (include/linux/dcache.h): the dentry
/// has an inode and it is a directory.
fn d_is_dir(dentries: &DentryTable, inodes: &InodeTable, dentry: usize) -> bool {
    dentries
        .get(dentry)
        .is_some_and(|d| d.d_inode != NIL && inodes.get(d.d_inode).is_some_and(|i| i.is_dir()))
}

/// `filename_renameat2()` (fs/namei.c:6252).
#[allow(clippy::too_many_arguments)] // the pinned filename_renameat2 context
pub fn filename_renameat2(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &mut DentryTable,
    inodes: &mut InodeTable,
    flags: u32,
    old_lookup: &mut dyn FnMut() -> Result<ParentLookup, i32>,
    new_lookup: &mut dyn FnMut() -> Result<ParentLookup, i32>,
    resolve_last: &mut dyn FnMut(&ParentLookup, &ParentLookup) -> Result<ResolvedRename, i32>,
    rename: &mut dyn FnMut() -> i32,
) -> i32 {
    if flags & !(RENAME_NOREPLACE | RENAME_EXCHANGE | RENAME_WHITEOUT) != 0 {
        return -EINVAL;
    }
    if (flags & (RENAME_NOREPLACE | RENAME_WHITEOUT)) != 0 && flags & RENAME_EXCHANGE != 0 {
        return -EINVAL;
    }
    let old = match old_lookup() {
        Ok(p) => p,
        Err(e) => return e,
    };
    let new = match new_lookup() {
        Ok(p) => p,
        Err(e) => return e,
    };
    let mut error = -EXDEV;
    if old.parent.mnt != new.parent.mnt {
        return error;
    }
    error = -EBUSY;
    if old.last_type != LastType::Norm {
        return error;
    }
    if flags & RENAME_NOREPLACE != 0 {
        error = -EEXIST;
    }
    if new.last_type != LastType::Norm {
        return error;
    }
    let resolved = match resolve_last(&old, &new) {
        Ok(r) => r,
        Err(e) => return e,
    };
    // `RENAME_EXCHANGE` with a non-directory target
    // is only tolerated without a trailing slash.
    if flags & RENAME_EXCHANGE != 0
        && new.trailing_slash
        && !d_is_dir(dentries, inodes, resolved.new_dentry)
    {
        return -ENOTDIR;
    }
    // A non-directory source with a trailing slash
    // is -ENOTDIR (the exchange target slash is
    // handled by the new-dentry check above).
    if !d_is_dir(dentries, inodes, resolved.old_dentry)
        && (old.trailing_slash || (flags & RENAME_EXCHANGE == 0 && new.trailing_slash))
    {
        return -ENOTDIR;
    }
    vfs_rename(
        reg,
        cred,
        dentries,
        inodes,
        resolved.old_dir,
        resolved.new_dir,
        resolved.old_dentry,
        resolved.new_dentry,
        flags,
        resolved.has_rename_op,
        resolved.old_is_mountpoint,
        resolved.new_is_mountpoint,
        rename,
    )
}
