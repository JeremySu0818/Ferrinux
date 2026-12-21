//! `do_readlinkat()` (fs/stat.c:572),
//! `vfs_readlink()` (fs/namei.c:6400) and
//! `readlink_copy()` (fs/namei.c:6378) on the
//! fs-core tables. `filename_lookup` is a caller
//! seam returning the path plus whether the name
//! was empty; the `i_op->readlink` handler is a
//! caller seam. The ESTALE retry loop is a
//! recorded absence (single attempt).

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::{EINVAL, ENOENT, S_IFLNK, S_IFMT};

/// The copied link body (bounded by `NAME_MAX`).
pub type LinkBody = ([u8; 256], usize);

/// `readlink_copy()` (fs/namei.c:6378): copy
/// `min(linklen, buflen)` bytes.
pub fn readlink_copy(link: &[u8], buflen: usize) -> LinkBody {
    let n = link.len().min(buflen).min(256);
    let mut out = [0u8; 256];
    out[..n].copy_from_slice(&link[..n]);
    (out, n)
}

/// `vfs_readlink()` (fs/namei.c:6400): the
/// `->readlink` seam when present, else the
/// cached link target of a symlink inode;
/// a non-symlink is `-EINVAL`.
pub fn vfs_readlink(
    dentries: &DentryTable,
    inodes: &InodeTable,
    dentry: usize,
    readlink: Option<&mut dyn FnMut() -> Result<LinkBody, i32>>,
) -> Result<LinkBody, i32> {
    let Some(d) = dentries.get(dentry) else {
        return Err(-ENOENT);
    };
    let Some(inode) = inodes.get(d.d_inode) else {
        return Err(-ENOENT);
    };
    if let Some(f) = readlink {
        return f();
    }
    if inode.i_mode & S_IFMT != S_IFLNK {
        return Err(-EINVAL);
    }
    Ok(readlink_copy(
        &inode.link_target[..inode.link_target_len],
        256,
    ))
}

/// `do_readlinkat()` (fs/stat.c:572): `bufsiz <= 0`
/// is `-EINVAL`; a non-symlink without a
/// `->readlink` handler is `-ENOENT` for an empty
/// name and `-EINVAL` otherwise.
pub fn do_readlinkat(
    dentries: &DentryTable,
    inodes: &InodeTable,
    bufsiz: i32,
    lookup: &mut dyn FnMut() -> Result<(Path, bool), i32>,
    readlink: Option<&mut dyn FnMut() -> Result<LinkBody, i32>>,
) -> Result<LinkBody, i32> {
    if bufsiz <= 0 {
        return Err(-EINVAL);
    }
    let (path, empty) = lookup()?;
    let Some(d) = dentries.get(path.dentry) else {
        return Err(-ENOENT);
    };
    let Some(inode) = inodes.get(d.d_inode) else {
        return Err(-ENOENT);
    };
    if inode.i_mode & S_IFMT == S_IFLNK || readlink.is_some() {
        return vfs_readlink(dentries, inodes, path.dentry, readlink);
    }
    if empty {
        Err(-ENOENT)
    } else {
        Err(-EINVAL)
    }
}
