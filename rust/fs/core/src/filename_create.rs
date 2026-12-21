//! `filename_create` / `start_creating_path`
//! (fs/namei.c:5075-5130) and `may_o_create`
//! (fs/namei.c:4321): the create-path driver above
//! `may_create_dentry`. The parent resolution
//! (`filename_parentat`) and the write gate
//! (`mnt_want_write`) are caller callbacks;
//! `start_dirop` dentry locking is modeled as
//! `d_alloc` on the parent. LSM hooks
//! (`security_path_mknod`, `security_inode_create`)
//! are 0 seams.

use super::dentry::DentryTable;
use super::mount::Path;
use super::permission::{inode_permission, Cred};
use super::superblock::FileSystemRegistry;
use super::{ENOENT, LOOKUP_CREATE, LOOKUP_DIRECTORY, LOOKUP_EXCL, MAY_EXEC, MAY_WRITE};

/// `may_o_create()` (fs/namei.c:4321): the parent
/// directory needs `MAY_WRITE | MAY_EXEC` (the
/// `fsuidgid_has_mapping` check is the nop-idmap
/// always-mapped case).
pub fn may_o_create(reg: &FileSystemRegistry, cred: &Cred, dir_inode: &super::inode::Inode) -> i32 {
    inode_permission(reg, cred, dir_inode, MAY_WRITE | MAY_EXEC)
}

/// `filename_create()` (fs/namei.c:5075): resolve the
/// parent, take the write gate, and allocate the
/// final dentry. A trailing `/` without
/// `LOOKUP_DIRECTORY` suppresses creation.
pub fn filename_create(
    dentries: &mut DentryTable,
    parentat: &mut dyn FnMut() -> Result<Path, i32>,
    last: &[u8],
    lookup_flags: u32,
    trailing_slash: bool,
    want_write: &mut dyn FnMut() -> i32,
) -> Result<Path, i32> {
    let parent = parentat()?;
    let err = want_write();
    if err != 0 {
        return Err(err);
    }
    // `filename_create` always sets LOOKUP_CREATE |
    // LOOKUP_EXCL internally; only a trailing slash
    // without LOOKUP_DIRECTORY suppresses creation.
    let mut create_flags = LOOKUP_CREATE | LOOKUP_EXCL;
    if trailing_slash && lookup_flags & LOOKUP_DIRECTORY == 0 {
        create_flags &= !LOOKUP_CREATE;
    }
    if create_flags & LOOKUP_CREATE == 0 {
        // Creation suppressed: only an existing entry
        // satisfies the lookup.
        return dentries
            .d_lookup(parent.dentry, last)
            .map(|d| Path {
                mnt: parent.mnt,
                dentry: d,
            })
            .ok_or(-ENOENT);
    }
    let d = dentries.d_alloc(parent.dentry, last)?;
    Ok(Path {
        mnt: parent.mnt,
        dentry: d,
    })
}

/// `start_creating_path()` (fs/namei.c:5115): split
/// `name` into parent + last component and run
/// `filename_create`. Returns the parent path and
/// the new dentry path.
pub fn start_creating_path(
    dentries: &mut DentryTable,
    name: &[u8],
    lookup_flags: u32,
    parentat: &mut dyn FnMut() -> Result<Path, i32>,
    want_write: &mut dyn FnMut() -> i32,
) -> Result<Path, i32> {
    let trailing_slash = name.last() == Some(&b'/');
    let trimmed = if trailing_slash {
        &name[..name.len() - 1]
    } else {
        name
    };
    let last = match trimmed.iter().rposition(|b| *b == b'/') {
        Some(pos) => &trimmed[pos + 1..],
        None => trimmed,
    };
    if last.is_empty() {
        return Err(-ENOENT);
    }
    filename_create(
        dentries,
        parentat,
        last,
        lookup_flags,
        trailing_slash,
        want_write,
    )
}
