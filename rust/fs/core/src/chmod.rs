//! `chmod_common()` (fs/open.c:667), `vfs_fchmod()`
//! (fs/open.c:700), `may_setattr()` (fs/attr.c:372)
//! and `setattr_prepare()` (fs/attr.c:161) on the
//! fs-core tables. Timestamps are whole seconds;
//! `->setattr` / `notify_change` application is
//! modeled as the direct inode update.

use super::dentry::DentryTable;
use super::inode::{Inode, InodeTable};
use super::mount::Path;
use super::open::FileTable;
use super::permission::{inode_owner_or_capable, inode_permission, Cred};
use super::superblock::FileSystemRegistry;
use super::{
    CAP_CHOWN, CAP_FOWNER, EBADF, EINVAL, ENOENT, EOPNOTSUPP, EPERM, MAY_WRITE, S_IFLNK,
    S_IFMT, S_ISGID,
};

/// `ATTR_*` (include/linux/fs.h:221-238).
pub const ATTR_MODE: u32 = 1 << 0;
pub const ATTR_UID: u32 = 1 << 1;
pub const ATTR_GID: u32 = 1 << 2;
pub const ATTR_SIZE: u32 = 1 << 3;
pub const ATTR_ATIME: u32 = 1 << 4;
pub const ATTR_MTIME: u32 = 1 << 5;
pub const ATTR_CTIME: u32 = 1 << 6;
pub const ATTR_ATIME_SET: u32 = 1 << 7;
pub const ATTR_MTIME_SET: u32 = 1 << 8;
pub const ATTR_FORCE: u32 = 1 << 9;
pub const ATTR_CTIME_SET: u32 = 1 << 10;
pub const ATTR_TIMES_SET: u32 = 1 << 16;
pub const ATTR_TOUCH: u32 = 1 << 17;

/// `S_IALLUGO` (uapi/linux/stat.h).
pub const S_IALLUGO: u32 = 0o7777;

/// `struct iattr` (include/linux/fs.h) value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Iattr {
    pub ia_valid: u32,
    pub ia_mode: u32,
    pub ia_uid: u32,
    pub ia_gid: u32,
    pub ia_size: i64,
    pub ia_atime: i64,
    pub ia_mtime: i64,
}

/// `chown_ok()` (fs/attr.c:94): the caller owns the
/// inode and keeps its uid, or holds `CAP_CHOWN`.
pub fn chown_ok(cred: &Cred, inode: &Inode, ia_uid: u32) -> bool {
    if cred.fsuid == inode.i_uid && ia_uid == inode.i_uid {
        return true;
    }
    cred.has_cap(CAP_CHOWN)
}

/// `chgrp_ok()` (fs/attr.c:121): the owner keeping
/// the gid or in the target group, or `CAP_CHOWN`.
pub fn chgrp_ok(cred: &Cred, inode: &Inode, ia_gid: u32) -> bool {
    if cred.fsuid == inode.i_uid && (ia_gid == inode.i_gid || cred.in_group(ia_gid)) {
        return true;
    }
    cred.has_cap(CAP_CHOWN)
}

/// `may_setattr()` (fs/attr.c:372): immutable/append
/// gates for mode/uid/gid/times, and the `ATTR_TOUCH`
/// write-permission rule.
pub fn may_setattr(reg: &FileSystemRegistry, cred: &Cred, inode: &Inode, ia_valid: u32) -> i32 {
    if ia_valid & (ATTR_MODE | ATTR_UID | ATTR_GID | ATTR_TIMES_SET) != 0
        && (inode.is_immutable() || inode.is_append())
    {
        return -EPERM;
    }
    if ia_valid & ATTR_TOUCH != 0 {
        if inode.is_immutable() {
            return -EPERM;
        }
        if !inode_owner_or_capable(cred, inode) {
            let err = inode_permission(reg, cred, inode, MAY_WRITE);
            if err != 0 {
                return err;
            }
        }
    }
    0
}

/// `setattr_prepare()` (fs/attr.c:161): size sanity,
/// the `chown_ok` / `chgrp_ok` gates, the chmod
/// owner-or-capable rule with the setgid clearing,
/// and the times owner-or-capable rule.
pub fn setattr_prepare(cred: &Cred, inode: &Inode, attr: &mut Iattr) -> i32 {
    if attr.ia_valid & ATTR_SIZE != 0 && attr.ia_size < 0 {
        return -EINVAL;
    }
    if attr.ia_valid & ATTR_FORCE == 0 {
        if attr.ia_valid & ATTR_UID != 0 && !chown_ok(cred, inode, attr.ia_uid) {
            return -EPERM;
        }
        if attr.ia_valid & ATTR_GID != 0 && !chgrp_ok(cred, inode, attr.ia_gid) {
            return -EPERM;
        }
        if attr.ia_valid & ATTR_MODE != 0 {
            if !inode_owner_or_capable(cred, inode) {
                return -EPERM;
            }
            let vfsgid = if attr.ia_valid & ATTR_GID != 0 {
                attr.ia_gid
            } else {
                inode.i_gid
            };
            if !cred.in_group(vfsgid) && !cred.has_cap(CAP_FOWNER) {
                attr.ia_mode &= !S_ISGID;
            }
        }
        if attr.ia_valid & (ATTR_MTIME_SET | ATTR_ATIME_SET | ATTR_TIMES_SET) != 0
            && !inode_owner_or_capable(cred, inode)
        {
            return -EPERM;
        }
    }
    0
}

/// `chmod_common()` (fs/open.c:667): `may_setattr`,
/// the symlink mode gate (`-EOPNOTSUPP`),
/// `setattr_prepare`, then the mode application
/// preserving the type bits.
pub fn chmod_common(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    path: Path,
    mode: u32,
) -> i32 {
    let Some(dentry) = dentries.get(path.dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -2;
    };
    let inode = *inode;
    let mut attr = Iattr {
        ia_valid: ATTR_MODE | ATTR_CTIME,
        ia_mode: (mode & S_IALLUGO) | (inode.i_mode & !S_IALLUGO),
        ..Default::default()
    };
    let err = may_setattr(reg, cred, &inode, attr.ia_valid);
    if err != 0 {
        return err;
    }
    if inode.i_mode & S_IFMT == S_IFLNK {
        return -EOPNOTSUPP;
    }
    let err = setattr_prepare(cred, &inode, &mut attr);
    if err != 0 {
        return err;
    }
    if let Some(inode_obj) = inodes.get_mut(dentry.d_inode) {
        inode_obj.i_mode = attr.ia_mode;
    }
    0
}

/// `vfs_fchmod()` (fs/open.c:700): chmod through the
/// file's path.
pub fn vfs_fchmod(
    reg: &FileSystemRegistry,
    cred: &Cred,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    file: usize,
    mode: u32,
) -> i32 {
    let Some(f) = files.get(file) else {
        return -EBADF;
    };
    chmod_common(reg, cred, dentries, inodes, f.f_path, mode)
}
