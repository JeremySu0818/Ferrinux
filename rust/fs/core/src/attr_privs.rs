//! Privilege-bit drop decisions for truncate /
//! chown: `setattr_should_drop_sgid()` (fs/attr.c:33),
//! `setattr_should_drop_suidgid()` (fs/attr.c:63),
//! `dentry_needs_remove_privs()` (fs/inode.c:2361).
//! The nop idmap uses raw uid/gid; the
//! `security_inode_need_killpriv` check is a caller
//! seam (0 = no extra drop).

use super::inode::Inode;
use super::permission::Cred;
use super::{CAP_FSETID, S_IFMT, S_IFREG, S_ISGID, S_ISUID, S_IXGRP};

/// `ATTR_KILL_SUID` / `ATTR_KILL_SGID` /
/// `ATTR_KILL_PRIV` (include/linux/fs.h).
pub const ATTR_KILL_SUID: u32 = 1 << 11;
pub const ATTR_KILL_SGID: u32 = 1 << 12;
pub const ATTR_KILL_PRIV: u32 = 1 << 14;
/// `S_NOSEC` (include/linux/fs.h).
pub const S_NOSEC: u32 = 1 << 12;

/// `setattr_should_drop_sgid()` (fs/attr.c:33): no
/// sgid bit → 0; group-executable → drop; caller
/// not in the file's group and without
/// `CAP_FSETID` → drop.
pub fn setattr_should_drop_sgid(cred: &Cred, inode: &Inode) -> u32 {
    if inode.i_mode & S_ISGID == 0 {
        return 0;
    }
    if inode.i_mode & S_IXGRP != 0 {
        return ATTR_KILL_SGID;
    }
    if !cred.in_group(inode.i_gid) && !cred.has_cap(CAP_FSETID) {
        return ATTR_KILL_SGID;
    }
    0
}

/// `setattr_should_drop_suidgid()` (fs/attr.c:63):
/// suid is always a candidate; the drop applies
/// only to regular files when the caller lacks
/// `CAP_FSETID`.
pub fn setattr_should_drop_suidgid(cred: &Cred, inode: &Inode) -> u32 {
    let mut kill = 0;
    if inode.i_mode & S_ISUID != 0 {
        kill |= ATTR_KILL_SUID;
    }
    kill |= setattr_should_drop_sgid(cred, inode);
    if kill != 0 && !cred.has_cap(CAP_FSETID) && inode.i_mode & S_IFMT == S_IFREG {
        kill
    } else {
        0
    }
}

/// `dentry_needs_remove_privs()` (fs/inode.c:2361):
/// `IS_NOSEC` inodes never drop; otherwise the
/// suidgid mask plus `ATTR_KILL_PRIV` when the
/// security seam says so. A negative seam result
/// propagates as the error.
pub fn dentry_needs_remove_privs(
    cred: &Cred,
    inode: &Inode,
    need_killpriv: &mut dyn FnMut() -> i32,
) -> i32 {
    if inode.i_flags & S_NOSEC != 0 {
        return 0;
    }
    let mut mask = setattr_should_drop_suidgid(cred, inode) as i32;
    let ret = need_killpriv();
    if ret < 0 {
        return ret;
    }
    if ret != 0 {
        mask |= ATTR_KILL_PRIV as i32;
    }
    mask
}
