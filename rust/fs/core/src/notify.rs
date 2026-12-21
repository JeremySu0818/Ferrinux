//! `notify_change()` (fs/attr.c:427),
//! `simple_setattr()` (fs/libfs.c:887) and
//! `setattr_copy()` (fs/attr.c) — the canonical
//! setattr apply path. `chmod_common` and
//! `chown_common` build an `Iattr` and call
//! `notify_change`; the `i_op->setattr` handler
//! and `security_inode_need_killpriv` are caller
//! seams. `now` is the caller-supplied
//! `current_time()` (the model has no clock).

use super::attr_privs::{ATTR_KILL_PRIV, ATTR_KILL_SGID, ATTR_KILL_SUID};
use super::chmod::{
    may_setattr, setattr_prepare, Iattr, ATTR_ATIME, ATTR_ATIME_SET, ATTR_CTIME,
    ATTR_CTIME_SET, ATTR_GID, ATTR_MTIME, ATTR_MTIME_SET, ATTR_MODE, ATTR_UID,
};
use super::dentry::DentryTable;
use super::inode::{Inode, InodeTable};
use super::permission::Cred;
use super::superblock::FileSystemRegistry;
use super::{ENOENT, EOPNOTSUPP, S_IFLNK, S_IFMT, S_ISGID, S_ISUID};

/// `setattr_copy()` (fs/attr.c): apply the
/// `ia_valid` fields of `attr` to the inode.
pub fn setattr_copy(inode: &mut Inode, attr: &Iattr) {
    if attr.ia_valid & ATTR_MODE != 0 {
        inode.i_mode = attr.ia_mode;
    }
    if attr.ia_valid & ATTR_UID != 0 {
        inode.i_uid = attr.ia_uid;
    }
    if attr.ia_valid & ATTR_GID != 0 {
        inode.i_gid = attr.ia_gid;
    }
    if attr.ia_valid & super::chmod::ATTR_SIZE != 0 {
        inode.i_size = attr.ia_size;
    }
    if attr.ia_valid & ATTR_ATIME != 0 {
        inode.i_atime = attr.ia_atime;
    }
    if attr.ia_valid & ATTR_MTIME != 0 {
        inode.i_mtime = attr.ia_mtime;
    }
    if attr.ia_valid & ATTR_CTIME != 0 {
        inode.i_ctime = attr.ia_ctime;
    }
}

/// `simple_setattr()` (fs/libfs.c:887):
/// `setattr_prepare` then `setattr_copy` (the
/// page-cache `truncate_setsize` half is a
/// recorded absence).
pub fn simple_setattr(
    cred: &Cred,
    inodes: &mut InodeTable,
    inode_handle: usize,
    attr: &mut Iattr,
) -> i32 {
    let Some(inode) = inodes.get(inode_handle) else {
        return -ENOENT;
    };
    let inode = *inode;
    let err = setattr_prepare(cred, &inode, attr);
    if err != 0 {
        return err;
    }
    let Some(inode) = inodes.get_mut(inode_handle) else {
        return -ENOENT;
    };
    setattr_copy(inode, attr);
    0
}

/// `notify_change()` (fs/attr.c:427): the
/// permission gates, timestamp defaulting, the
/// `ATTR_KILL_*` mode translation, and the
/// `i_op->setattr` / `simple_setattr` apply.
#[allow(clippy::too_many_arguments)] // the pinned notify_change context
pub fn notify_change(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    dentry: usize,
    attr: &mut Iattr,
    now: i64,
    setattr: Option<&mut dyn FnMut(&mut Iattr) -> i32>,
    need_killpriv: &mut dyn FnMut() -> i32,
) -> i32 {
    let Some(d) = dentries.get(dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(d.d_inode) else {
        return -ENOENT;
    };
    let inode = *inode;
    let err = may_setattr(reg, cred, &inode, attr.ia_valid);
    if err != 0 {
        return err;
    }
    if attr.ia_valid & ATTR_MODE != 0 && inode.i_mode & S_IFMT == S_IFLNK {
        return -EOPNOTSUPP;
    }
    // Fields without a `_SET` bit take `now`, but
    // only when the base bit is still set (a caller
    // may have cleared it, e.g. `UTIME_OMIT`).
    if attr.ia_valid & ATTR_ATIME_SET == 0 && attr.ia_valid & ATTR_ATIME != 0 {
        attr.ia_atime = now;
    }
    if attr.ia_valid & ATTR_CTIME_SET == 0 && attr.ia_valid & ATTR_CTIME != 0 {
        attr.ia_ctime = now;
    }
    if attr.ia_valid & ATTR_MTIME_SET == 0 && attr.ia_valid & ATTR_MTIME != 0 {
        attr.ia_mtime = now;
    }
    if attr.ia_valid & ATTR_KILL_PRIV != 0 {
        let ret = need_killpriv();
        if ret < 0 {
            return ret;
        }
        if ret == 0 {
            attr.ia_valid &= !ATTR_KILL_PRIV;
        }
    }
    if attr.ia_valid & ATTR_KILL_SUID != 0 && inode.i_mode & S_ISUID != 0 {
        attr.ia_valid |= ATTR_MODE;
        attr.ia_mode = inode.i_mode & !S_ISUID;
    }
    if attr.ia_valid & ATTR_KILL_SGID != 0 && inode.i_mode & S_ISGID != 0 {
        if attr.ia_valid & ATTR_MODE == 0 {
            attr.ia_valid |= ATTR_MODE;
            attr.ia_mode = inode.i_mode;
        }
        attr.ia_mode &= !S_ISGID;
    }
    if attr.ia_valid & !(ATTR_KILL_SUID | ATTR_KILL_SGID) == 0 {
        return 0;
    }
    match setattr {
        Some(f) => f(attr),
        None => simple_setattr(cred, inodes, d.d_inode, attr),
    }
}
