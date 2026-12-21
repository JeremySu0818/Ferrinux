//! `do_fchmodat()` (fs/open.c:716) and the
//! `fchmod` syscall leg (fs/open.c:706) over the
//! landed `chmod_common` / `vfs_fchmod`.
//! `filename_lookup` is a caller seam; the ESTALE
//! retry loop is a recorded absence (single
//! attempt).

use super::chmod::{chmod_common, vfs_fchmod};
use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::FileTable;
use super::permission::Cred;
use super::superblock::FileSystemRegistry;
use super::{EBADF, EINVAL};

/// `do_fchmodat()` (fs/open.c:716): flag
/// validation, lookup, then `chmod_common`.
pub fn do_fchmodat(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    mode: u32,
    flag: u32,
    lookup: &mut dyn FnMut(u32) -> Result<Path, i32>,
) -> i32 {
    if flag & !(super::access::AT_SYMLINK_NOFOLLOW | super::link::AT_EMPTY_PATH) != 0 {
        return -EINVAL;
    }
    let lookup_flags = if flag & super::access::AT_SYMLINK_NOFOLLOW != 0 {
        0
    } else {
        super::LOOKUP_FOLLOW
    };
    let path = match lookup(lookup_flags) {
        Ok(p) => p,
        Err(e) => return e,
    };
    chmod_common(reg, cred, dentries, inodes, path, mode)
}

/// The `fchmod` syscall leg (fs/open.c:706):
/// `-EBADF` for an unknown fd, else `vfs_fchmod`.
pub fn sys_fchmod(
    reg: &FileSystemRegistry,
    cred: &Cred,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    file: usize,
    mode: u32,
) -> i32 {
    if files.get(file).is_none() {
        return -EBADF;
    }
    vfs_fchmod(reg, cred, files, dentries, inodes, file, mode)
}
