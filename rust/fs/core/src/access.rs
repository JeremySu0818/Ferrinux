//! `do_faccessat()` (fs/open.c:463): the access(2)
//! permission check. The `filename_lookup` is a
//! caller callback; `access_override_creds` is
//! modeled by the `at_eaccess` flag (real creds
//! replace fs creds).

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::mount::{MountTable, Path};
use super::permission::{inode_permission, Cred};
use super::superblock::FileSystemRegistry;
use super::{
    EACCES, EINVAL, ENOENT, EROFS, MAY_EXEC, MS_NOEXEC, MS_RDONLY, S_IFMT, S_IFREG, S_IRWXO,
    S_IWOTH,
};

/// `MAY_ACCESS` (include/linux/fs.h).
pub const MAY_ACCESS: u32 = 0x0000_0100;
/// `AT_SYMLINK_NOFOLLOW` / `AT_EACCESS` / `AT_EMPTY_PATH`
/// (uapi/linux/fcntl.h).
pub const AT_SYMLINK_NOFOLLOW: u32 = 0x100;
pub const AT_EACCESS: u32 = 0x200;
pub const AT_EMPTY_PATH: u32 = 0x1000;

/// `do_faccessat()` (fs/open.c:463): mode/flags
/// validation, lookup, the noexec regular-file
/// rule, `inode_permission(mode | MAY_ACCESS)`, and
/// the read-only-mount write check.
#[allow(clippy::too_many_arguments)] // the pinned do_faccessat context
pub fn do_faccessat(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &InodeTable,
    mounts: &MountTable,
    mode: u32,
    flags: u32,
    lookup: &mut dyn FnMut() -> Result<Path, i32>,
) -> i32 {
    if mode & !S_IRWXO != 0 {
        return -EINVAL;
    }
    if flags & !(AT_EACCESS | AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH) != 0 {
        return -EINVAL;
    }
    let path = match lookup() {
        Ok(p) => p,
        Err(e) => return e,
    };
    let Some(dentry) = dentries.get(path.dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -ENOENT;
    };
    let mnt_flags = mounts.get(path.mnt).map(|m| m.mnt_flags).unwrap_or(0);
    if mode & MAY_EXEC != 0 && inode.i_mode & S_IFMT == S_IFREG && mnt_flags & MS_NOEXEC != 0 {
        return -EACCES;
    }
    // AT_EACCESS checks against the real (uid, gid)
    // credentials instead of the fs credentials.
    let check_cred = if flags & AT_EACCESS != 0 {
        Cred {
            fsuid: cred.uid,
            fsgid: cred.gid,
            ..*cred
        }
    } else {
        *cred
    };
    let mut res = inode_permission(reg, &check_cred, inode, mode | MAY_ACCESS);
    if res == 0
        && mode & S_IWOTH != 0
        && !super::dentry_open::special_file(inode.i_mode)
        && mnt_flags & MS_RDONLY != 0
    {
        res = -EROFS;
    }
    res
}
