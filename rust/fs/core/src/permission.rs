//! Permission checking (fs/namei.c): `may_open`,
//! `inode_permission`, `generic_permission`,
//! `acl_permission_check`. The idmap is modeled as
//! the nop idmap (uid/gid are used directly); the
//! POSIX ACL evaluation is modeled as `-EAGAIN`
//! fall-through to the classic ugo bits.
//! `devcgroup_inode_permission` is a 0 seam; the
//! `security_inode_permission` LSM hook is consulted
//! last by the `_lsm` variants (`None` = no LSM, 0).

use super::dentry::DentryTable;
use super::inode::{Inode, InodeTable};
use super::mount::{MountTable, Path};
use super::open::{O_ACCMODE, O_APPEND, O_NOATIME, O_RDONLY, O_TRUNC};
use super::superblock::FileSystemRegistry;
use super::{
    CAP_DAC_OVERRIDE, CAP_DAC_READ_SEARCH, CAP_FOWNER, EACCES, EINVAL, EISDIR, ELOOP, ENOENT,
    EPERM, EROFS, MAY_EXEC, MAY_OPEN, MAY_READ, MAY_WRITE, MNT_NODEV, MS_NOEXEC, SB_I_NODEV,
    SB_RDONLY, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFMT, S_IFREG, S_IFSOCK,
};

/// `struct cred` value model (include/linux/cred.h):
/// uids/gids, filesystem ids, capability bitmask and
/// supplementary groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cred {
    pub uid: u32,
    pub gid: u32,
    pub fsuid: u32,
    pub fsgid: u32,
    /// Capability bitmask (`CAP_*` numbers as bits).
    pub caps: u64,
    pub groups: [u32; 16],
    pub ngroups: usize,
}

impl Cred {
    pub fn new(uid: u32, gid: u32) -> Self {
        Cred {
            uid,
            gid,
            fsuid: uid,
            fsgid: gid,
            caps: 0,
            groups: [0; 16],
            ngroups: 0,
        }
    }

    pub fn with_cap(mut self, cap: u32) -> Self {
        self.caps |= 1u64 << cap;
        self
    }

    pub fn has_cap(&self, cap: u32) -> bool {
        self.caps & (1u64 << cap) != 0
    }

    /// `vfsgid_in_group_p()` (nop idmap): fsgid or a
    /// supplementary group.
    pub fn in_group(&self, gid: u32) -> bool {
        self.fsgid == gid || self.groups[..self.ngroups].contains(&gid)
    }
}

/// `capable_wrt_inode_uidgid()` (kernel/capability.c):
/// the credential holds the capability (uid/gid mapping
/// into the user namespace is modeled as always mapped
/// under the nop idmap).
pub fn capable_wrt_inode_uidgid(cred: &Cred, _inode: &Inode, cap: u32) -> bool {
    cred.has_cap(cap)
}

/// `inode_owner_or_capable()` (fs/inode.c): the fsuid
/// owns the inode or `CAP_FOWNER` is held.
pub fn inode_owner_or_capable(cred: &Cred, inode: &Inode) -> bool {
    cred.fsuid == inode.i_uid || cred.has_cap(CAP_FOWNER)
}

/// `may_open_dev()` (fs/namei.c:4231): device nodes are
/// openable unless the mount or superblock is `NODEV`.
pub fn may_open_dev(mnt_flags: u32, sb_iflags: u32) -> bool {
    mnt_flags & MNT_NODEV == 0 && sb_iflags & SB_I_NODEV == 0
}

/// `path_noexec()` (fs/namei.c): the mount has `MS_NOEXEC`.
pub fn path_noexec(mnt_flags: u32) -> bool {
    mnt_flags & MS_NOEXEC != 0
}

/// `acl_permission_check()` (fs/namei.c:430): the classic
/// owner/group/other walk. `check_acl` is modeled as
/// `-EAGAIN`, falling through to the ugo bits.
pub fn acl_permission_check(cred: &Cred, inode: &Inode, mask: u32) -> i32 {
    let mut mode = inode.i_mode;
    let mut mask = mask;
    // Everybody has the requested rights and there are
    // no ACLs to check.
    let missing = ((mask & 7) * 0o111) & !mode;
    if missing == 0 && !inode.has_posix_acl {
        return 0;
    }
    // The owner: ACLs don't matter.
    if cred.fsuid == inode.i_uid {
        mask &= 7;
        mode >>= 6;
        return if mask & !mode != 0 { -EACCES } else { 0 };
    }
    // POSIX ACLs fall through to the classic bits.
    mask &= 7;
    if mask & (mode ^ (mode >> 3)) != 0 && cred.in_group(inode.i_gid) {
        mode >>= 3;
    }
    if mask & !mode != 0 {
        -EACCES
    } else {
        0
    }
}

/// `generic_permission()` (fs/namei.c:521): DAC walk
/// with capability overrides for directories and
/// non-execute masks.
pub fn generic_permission(cred: &Cred, inode: &Inode, mask: u32) -> i32 {
    let ret = acl_permission_check(cred, inode, mask);
    if ret != -EACCES {
        return ret;
    }
    if inode.is_dir() {
        // DACs are overridable for directories.
        if mask & MAY_WRITE == 0 && capable_wrt_inode_uidgid(cred, inode, CAP_DAC_READ_SEARCH) {
            return 0;
        }
        if capable_wrt_inode_uidgid(cred, inode, CAP_DAC_OVERRIDE) {
            return 0;
        }
        return -EACCES;
    }
    let mask = mask & (MAY_READ | MAY_WRITE | MAY_EXEC);
    if mask == MAY_READ && capable_wrt_inode_uidgid(cred, inode, CAP_DAC_READ_SEARCH) {
        return 0;
    }
    if (mask & MAY_EXEC == 0 || inode.i_mode & 0o111 != 0)
        && capable_wrt_inode_uidgid(cred, inode, CAP_DAC_OVERRIDE)
    {
        return 0;
    }
    -EACCES
}

/// `sb_permission()` (fs/namei.c:600): nobody gets write
/// access to a read-only filesystem.
fn sb_permission(sb: &super::superblock::SuperBlock, inode: &Inode, mask: u32) -> i32 {
    if mask & MAY_WRITE != 0 {
        let mode = inode.i_mode & S_IFMT;
        if sb.s_flags & SB_RDONLY != 0 && matches!(mode, S_IFREG | S_IFDIR | S_IFLNK) {
            return -EROFS;
        }
    }
    0
}

/// `inode_permission()` (fs/namei.c:628): superblock
/// gate, immutable gate, then `generic_permission`
/// (the `IOP_FASTPERM` fast path; custom `->permission`
/// hooks are a recorded absence). No LSM hooks: the
/// `security_inode_permission` hook defaults to 0.
pub fn inode_permission(reg: &FileSystemRegistry, cred: &Cred, inode: &Inode, mask: u32) -> i32 {
    inode_permission_lsm(reg, cred, inode, mask, None)
}

/// `inode_permission()` with the LSM hook: the upstream
/// order is `sb_permission` → immutable gate →
/// `do_inode_permission` (here `generic_permission`) →
/// `devcgroup_inode_permission` (0 seam) →
/// `security_inode_permission` last. A DAC denial is
/// therefore reported before any LSM denial, and the
/// hook runs only when every earlier gate passed.
pub fn inode_permission_lsm(
    reg: &FileSystemRegistry,
    cred: &Cred,
    inode: &Inode,
    mask: u32,
    lsm: Option<&mut super::lsm::LsmHooks<'_>>,
) -> i32 {
    if let Some(sb) = reg.get(inode.i_sb) {
        let ret = sb_permission(sb, inode, mask);
        if ret != 0 {
            return ret;
        }
    }
    if mask & MAY_WRITE != 0 && inode.is_immutable() {
        return -EPERM;
    }
    let ret = generic_permission(cred, inode, mask);
    if ret != 0 {
        return ret;
    }
    super::lsm::security_inode_permission(lsm, cred, inode, mask)
}

/// `may_open()` (fs/namei.c:4237): the type-specific
/// open gates, then `inode_permission`, the
/// append-only rule, and the `O_NOATIME` owner rule.
/// `flag` is the `open_flag` (O_* bits); `acc_mode`
/// carries MAY_* bits. No LSM hooks (`None`).
#[allow(clippy::too_many_arguments)] // the pinned may_open context
pub fn may_open(
    reg: &FileSystemRegistry,
    mounts: &MountTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    cred: &Cred,
    path: Path,
    acc_mode: u32,
    flag: u32,
) -> i32 {
    may_open_lsm(
        reg, mounts, dentries, inodes, cred, path, acc_mode, flag, None,
    )
}

/// `may_open()` with LSM hooks: identical to `may_open`,
/// but the `inode_permission` step consults
/// `security_inode_permission` last (see
/// `inode_permission_lsm`).
#[allow(clippy::too_many_arguments)] // the pinned may_open context
pub fn may_open_lsm(
    reg: &FileSystemRegistry,
    mounts: &MountTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    cred: &Cred,
    path: Path,
    acc_mode: u32,
    flag: u32,
    lsm: Option<&mut super::lsm::LsmHooks<'_>>,
) -> i32 {
    let Some(dentry) = dentries.get(path.dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -ENOENT;
    };
    let mnt_flags = mounts.get(path.mnt).map(|m| m.mnt_flags).unwrap_or(0);
    let sb_iflags = reg.get(inode.i_sb).map(|sb| sb.s_iflags).unwrap_or(0);
    let mut flag = flag;
    match inode.i_mode & S_IFMT {
        S_IFLNK => return -ELOOP,
        S_IFDIR => {
            if acc_mode & MAY_WRITE != 0 {
                return -EISDIR;
            }
            if acc_mode & MAY_EXEC != 0 {
                return -EACCES;
            }
        }
        S_IFBLK | S_IFCHR => {
            if !may_open_dev(mnt_flags, sb_iflags) {
                return -EACCES;
            }
            // fallthrough
            if acc_mode & MAY_EXEC != 0 {
                return -EACCES;
            }
            flag &= !O_TRUNC;
        }
        S_IFIFO | S_IFSOCK => {
            if acc_mode & MAY_EXEC != 0 {
                return -EACCES;
            }
            flag &= !O_TRUNC;
        }
        S_IFREG => {
            if acc_mode & MAY_EXEC != 0 && path_noexec(mnt_flags) {
                return -EACCES;
            }
        }
        _ => return -EINVAL, // VFS_BUG_ON_INODE model
    }
    let error = inode_permission_lsm(reg, cred, inode, MAY_OPEN | acc_mode, lsm);
    if error != 0 {
        return error;
    }
    // An append-only file must be opened in append mode
    // for writing.
    if inode.is_append() {
        if (flag & O_ACCMODE) != O_RDONLY && flag & O_APPEND == 0 {
            return -EPERM;
        }
        if flag & O_TRUNC != 0 {
            return -EPERM;
        }
    }
    // O_NOATIME can only be set by the owner or superuser.
    if flag & O_NOATIME != 0 && !inode_owner_or_capable(cred, inode) {
        return -EPERM;
    }
    0
}
