//! `vfs_lookup()` + single-component path walk
//! (fs/namei.c): cached child lookup, negative
//! dentries, directory checks.

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::{ENOENT, ENOTDIR, LOOKUP_FOLLOW, LOOKUP_PARENT, NIL};

/// Outcome of `vfs_lookup()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookupResult {
    /// A positive dentry was found.
    Found(usize),
    /// A negative dentry was found (name absent).
    Negative(usize),
    /// No dentry at all.
    Absent,
}

/// `vfs_lookup()` (fs/namei.c): look up `name` under
/// `parent` (which must be a directory). Returns the
/// cached dentry if present (negative or positive);
/// otherwise `Absent` (the caller allocates and
/// populates via `lookup`).
pub fn vfs_lookup(
    dentries: &DentryTable,
    inodes: &InodeTable,
    parent: usize,
    name: &[u8],
) -> Result<LookupResult, i32> {
    let Some(parent_d) = dentries.get(parent) else {
        return Err(-ENOENT);
    };
    let Some(parent_inode) = inodes.get(parent_d.d_inode) else {
        return Err(-ENOTDIR);
    };
    if !parent_inode.is_dir() {
        return Err(-ENOTDIR);
    }
    match dentries.d_lookup(parent, name) {
        Some(handle) => {
            let d = dentries.get(handle).unwrap();
            if d.is_negative() {
                Ok(LookupResult::Negative(handle))
            } else {
                Ok(LookupResult::Found(handle))
            }
        }
        None => Ok(LookupResult::Absent),
    }
}

/// Walk one path component from `path`: resolve the
/// child under the current dentry, following a mount
/// boundary if the child is a mountpoint. `flags`
/// honors `LOOKUP_PARENT` (return the parent instead).
/// Returns the child dentry handle or an error.
pub fn walk_component(
    dentries: &DentryTable,
    inodes: &InodeTable,
    mounts: &super::mount::MountTable,
    current_mnt: usize,
    current: usize,
    component: &[u8],
    flags: u32,
) -> Result<(usize, usize), i32> {
    if component.is_empty() || component == b"." {
        return Ok((current_mnt, current));
    }
    if component == b".." {
        // Parent dentry (NIL parent = the mount root).
        let d = dentries.get(current).ok_or(ENOENT)?;
        if d.parent == NIL {
            return Ok((current_mnt, current));
        }
        return Ok((current_mnt, d.parent));
    }
    match vfs_lookup(dentries, inodes, current, component)? {
        LookupResult::Found(handle) => {
            if flags & LOOKUP_PARENT != 0 {
                return Ok((current_mnt, current));
            }
            // Mount boundary: if a mount is bound at
            // this dentry, descend into its root.
            for (i, slot) in mounts.mounts.iter().enumerate() {
                if let Some(m) = slot {
                    if m.allocated && m.mnt_mountpoint == handle && m.mnt_parent != NIL {
                        return Ok((i, m.mnt_root));
                    }
                }
            }
            let _ = LOOKUP_FOLLOW;
            Ok((current_mnt, handle))
        }
        LookupResult::Negative(_) => Err(-ENOENT),
        LookupResult::Absent => Err(-ENOENT),
    }
}

/// `do_lookup()` cached-path helper: given a parent
/// and component, return the child dentry if cached
/// (positive or negative), else `None`.
pub fn lookup_cached(
    dentries: &DentryTable,
    parent: usize,
    component: &[u8],
) -> Option<usize> {
    dentries.d_lookup(parent, component)
}
