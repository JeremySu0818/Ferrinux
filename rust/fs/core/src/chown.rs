//! `chown_common()` (fs/open.c:788) and
//! `do_fchownat()` (fs/open.c:836) on the fs-core
//! tables. The `filename_lookup` is a caller
//! callback; delegation and ESTALE retry loops are
//! recorded absences (single attempt).

use super::access::AT_SYMLINK_NOFOLLOW;
use super::attr_privs::{ATTR_KILL_PRIV, ATTR_KILL_SGID, ATTR_KILL_SUID};
use super::chmod::{Iattr, ATTR_CTIME, ATTR_GID, ATTR_UID};
use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::link::AT_EMPTY_PATH;
use super::mount::Path;
use super::permission::Cred;
use super::superblock::FileSystemRegistry;
use super::{EINVAL, ENOENT, S_IFDIR, S_IFMT};

/// `chown_common()` (fs/open.c:788): build the
/// uid/gid attribute set (skipping the `-1` "keep"
/// sentinels), add the `ATTR_KILL_SUID` /
/// `ATTR_KILL_PRIV` bits (plus the sgid drop)
/// for non-directories, and hand it to
/// `notify_change`.
pub fn chown_common(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    path: Path,
    user: i32,
    group: i32,
) -> i32 {
    let Some(dentry) = dentries.get(path.dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -ENOENT;
    };
    let inode = *inode;
    let mut attr = Iattr {
        ia_valid: ATTR_CTIME,
        ..Default::default()
    };
    if user != -1 {
        attr.ia_valid |= ATTR_UID;
        attr.ia_uid = user as u32;
    }
    if group != -1 {
        attr.ia_valid |= ATTR_GID;
        attr.ia_gid = group as u32;
    }
    if inode.i_mode & S_IFMT != S_IFDIR {
        attr.ia_valid |= ATTR_KILL_SUID | ATTR_KILL_PRIV;
        if super::attr_privs::setattr_should_drop_sgid(cred, &inode) != 0 {
            attr.ia_valid |= ATTR_KILL_SGID;
        }
    }
    super::notify::notify_change(
        reg,
        cred,
        dentries,
        inodes,
        path.dentry,
        &mut attr,
        inode.i_ctime, // no model clock: restamp with the current value
        None,
        &mut || 0,
    )
}

/// `do_fchownat()` (fs/open.c:836): flag validation,
/// lookup, then `chown_common`.
#[allow(clippy::too_many_arguments)] // the pinned do_fchownat context
pub fn do_fchownat(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    user: i32,
    group: i32,
    flag: u32,
    lookup: &mut dyn FnMut() -> Result<Path, i32>,
) -> i32 {
    if flag & !(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH) != 0 {
        return -EINVAL;
    }
    let path = match lookup() {
        Ok(p) => p,
        Err(e) => return e,
    };
    chown_common(reg, cred, dentries, inodes, path, user, group)
}
