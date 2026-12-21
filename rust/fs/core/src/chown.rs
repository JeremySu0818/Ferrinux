//! `chown_common()` (fs/open.c:788) and
//! `do_fchownat()` (fs/open.c:836) on the fs-core
//! tables. The `filename_lookup` is a caller
//! callback; delegation and ESTALE retry loops are
//! recorded absences (single attempt).

use super::chmod::{may_setattr, setattr_prepare, Iattr, ATTR_CTIME, ATTR_GID, ATTR_UID};
use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::permission::Cred;
use super::superblock::FileSystemRegistry;
use super::access::AT_SYMLINK_NOFOLLOW;
use super::link::AT_EMPTY_PATH;
use super::{EINVAL, ENOENT, S_IFDIR, S_IFMT, S_ISGID, S_ISUID};

/// `chown_common()` (fs/open.c:788): build the
/// uid/gid attribute set (skipping the `-1` "keep"
/// sentinels), run `may_setattr` + `setattr_prepare`,
/// clear setuid/setgid on non-directories, and
/// apply the new ids.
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
    let err = may_setattr(reg, cred, &inode, attr.ia_valid);
    if err != 0 {
        return err;
    }
    let err = setattr_prepare(cred, &inode, &mut attr);
    if err != 0 {
        return err;
    }
    if let Some(inode_obj) = inodes.get_mut(dentry.d_inode) {
        if attr.ia_valid & ATTR_UID != 0 {
            inode_obj.i_uid = attr.ia_uid;
        }
        if attr.ia_valid & ATTR_GID != 0 {
            inode_obj.i_gid = attr.ia_gid;
        }
        // `ATTR_KILL_SUID | ATTR_KILL_PRIV` always
        // for non-directories; the sgid drop follows
        // `setattr_should_drop_sgid()`.
        if inode.i_mode & S_IFMT != S_IFDIR {
            inode_obj.i_mode &= !S_ISUID;
            if super::attr_privs::setattr_should_drop_sgid(cred, &inode) != 0 {
                inode_obj.i_mode &= !S_ISGID;
            }
        }
    }
    0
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
