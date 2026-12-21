//! `vfs_setxattr()` / `vfs_getxattr()` /
//! `vfs_removexattr()` / `vfs_listxattr()` (fs/xattr.c)
//! over a generic `user.*` xattr store. The
//! `security.*` namespace is an LSM seam
//! (`-EOPNOTSUPP` from the generic path);
//! `system.*` / `trusted.*` handlers are
//! filesystem-specific and likewise unmodeled
//! here (permission rules still apply).

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::permission::{inode_owner_or_capable, inode_permission, Cred};
use super::superblock::FileSystemRegistry;
use super::{
    CAP_SYS_ADMIN, EINVAL, ENODATA, ENOENT, ENOMEM, EOPNOTSUPP, EPERM, ERANGE, MAY_READ, MAY_WRITE,
    S_IFDIR, S_IFMT, S_IFREG, S_IFSOCK, S_ISVTX,
};

/// `XATTR_*_PREFIX` (uapi/linux/xattr.h).
pub const XATTR_USER_PREFIX: &[u8] = b"user.";
pub const XATTR_SECURITY_PREFIX: &[u8] = b"security.";
pub const XATTR_SYSTEM_PREFIX: &[u8] = b"system.";
pub const XATTR_TRUSTED_PREFIX: &[u8] = b"trusted.";
/// `XATTR_CREATE` / `XATTR_REPLACE` (uapi/linux/xattr.h).
pub const XATTR_CREATE: u32 = 0x1;
pub const XATTR_REPLACE: u32 = 0x2;

/// One xattr entry.
#[derive(Clone, Debug)]
pub struct XattrEntry {
    pub name: [u8; 256],
    pub name_len: usize,
    pub value: [u8; 256],
    pub value_len: usize,
    pub allocated: bool,
}

impl Default for XattrEntry {
    fn default() -> Self {
        XattrEntry {
            name: [0; 256],
            name_len: 0,
            value: [0; 256],
            value_len: 0,
            allocated: false,
        }
    }
}

/// The generic xattr store: entries per inode
/// handle (the `generic_xattr` model).
#[derive(Clone, Debug)]
pub struct XattrStore {
    pub entries: [Option<XattrEntry>; 32],
    pub inode: usize,
}

impl Default for XattrStore {
    fn default() -> Self {
        XattrStore {
            entries: core::array::from_fn(|_| None),
            inode: usize::MAX,
        }
    }
}

impl XattrStore {
    pub fn new(inode: usize) -> Self {
        XattrStore {
            inode,
            ..Default::default()
        }
    }

    fn find(&self, name: &[u8]) -> Option<usize> {
        self.entries.iter().position(|e| {
            e.as_ref()
                .is_some_and(|e| e.name_len == name.len() && &e.name[..name.len()] == name)
        })
    }
}

/// `may_write_xattr()` (fs/xattr.c:102): immutable
/// and append-only inodes reject writes.
fn may_write_xattr(inode: &super::inode::Inode) -> i32 {
    if inode.is_immutable() || inode.is_append() {
        -EPERM
    } else {
        0
    }
}

/// `xattr_permission_error()` (fs/xattr.c:114).
fn xattr_permission_error(mask: u32) -> i32 {
    if mask & MAY_WRITE != 0 {
        -EPERM
    } else {
        -ENODATA
    }
}

/// `xattr_permission()` (fs/xattr.c:126): the
/// per-namespace rules, then `inode_permission`.
pub fn xattr_permission(
    reg: &FileSystemRegistry,
    cred: &Cred,
    inode: &super::inode::Inode,
    name: &[u8],
    mask: u32,
) -> i32 {
    if mask & MAY_WRITE != 0 {
        let err = may_write_xattr(inode);
        if err != 0 {
            return err;
        }
    }
    if name.starts_with(XATTR_SECURITY_PREFIX) || name.starts_with(XATTR_SYSTEM_PREFIX) {
        return 0;
    }
    if name.starts_with(XATTR_TRUSTED_PREFIX) {
        return if cred.has_cap(CAP_SYS_ADMIN) {
            0
        } else {
            xattr_permission_error(mask)
        };
    }
    if name.starts_with(XATTR_USER_PREFIX) {
        match inode.i_mode & S_IFMT {
            S_IFREG => {}
            S_IFDIR => {
                if inode.i_mode & S_ISVTX == 0 {
                    return inode_permission(reg, cred, inode, mask);
                }
                if mask & MAY_WRITE == 0 {
                    return inode_permission(reg, cred, inode, mask);
                }
                if inode_owner_or_capable(cred, inode) {
                    return inode_permission(reg, cred, inode, mask);
                }
                return -EPERM;
            }
            S_IFSOCK => {
                if mask & MAY_WRITE == 0 {
                    return inode_permission(reg, cred, inode, mask);
                }
                if inode_owner_or_capable(cred, inode) {
                    return inode_permission(reg, cred, inode, mask);
                }
                return -EPERM;
            }
            _ => return xattr_permission_error(mask),
        }
    }
    inode_permission(reg, cred, inode, mask)
}

/// `xattr_resolve_name()` (fs/xattr.c:62) for the
/// generic handler: no `IOP_XATTR` is `-EOPNOTSUPP`;
/// only `user.*` resolves here.
fn resolve_generic(inode: &super::inode::Inode, name: &[u8]) -> Result<(), i32> {
    if !inode.xattr_enabled {
        return Err(-EOPNOTSUPP);
    }
    if !name.starts_with(XATTR_USER_PREFIX) {
        return Err(-EOPNOTSUPP);
    }
    if name.len() == XATTR_USER_PREFIX.len() {
        return Err(-EINVAL);
    }
    Ok(())
}

/// `vfs_setxattr()` (fs/xattr.c:327): permission,
/// handler resolution, then the `XATTR_CREATE` /
/// `XATTR_REPLACE` existence rules.
#[allow(clippy::too_many_arguments)] // the pinned vfs_xattr context
pub fn vfs_setxattr(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &InodeTable,
    stores: &mut [XattrStore],
    dentry: usize,
    name: &[u8],
    value: &[u8],
    flags: u32,
) -> i32 {
    let Some(d) = dentries.get(dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(d.d_inode) else {
        return -ENOENT;
    };
    let inode = *inode;
    let err = xattr_permission(reg, cred, &inode, name, MAY_WRITE);
    if err != 0 {
        return err;
    }
    if let Err(e) = resolve_generic(&inode, name) {
        return e;
    }
    if flags & !(XATTR_CREATE | XATTR_REPLACE) != 0 {
        return -EINVAL;
    }
    let Some(store) = stores.iter_mut().find(|s| s.inode == d.d_inode) else {
        return -ENOMEM;
    };
    let existing = store.find(name);
    if flags & XATTR_CREATE != 0 && existing.is_some() {
        return -super::EEXIST;
    }
    if flags & XATTR_REPLACE != 0 && existing.is_none() {
        return -ENODATA;
    }
    if value.len() > 256 || name.len() > 256 {
        return -ENOMEM;
    }
    if let Some(i) = existing {
        let e = store.entries[i].as_mut().unwrap();
        e.value[..value.len()].copy_from_slice(value);
        e.value_len = value.len();
        return 0;
    }
    for slot in store.entries.iter_mut() {
        if slot.is_none() {
            let mut e = XattrEntry::default();
            e.name[..name.len()].copy_from_slice(name);
            e.name_len = name.len();
            e.value[..value.len()].copy_from_slice(value);
            e.value_len = value.len();
            e.allocated = true;
            *slot = Some(e);
            return 0;
        }
    }
    -ENOMEM
}

/// `vfs_getxattr()` (fs/xattr.c): permission,
/// handler resolution, then size or value copy.
#[allow(clippy::too_many_arguments)] // the pinned vfs_xattr context
pub fn vfs_getxattr(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &InodeTable,
    stores: &[XattrStore],
    dentry: usize,
    name: &[u8],
    buf: Option<&mut [u8]>,
) -> Result<usize, i32> {
    let Some(d) = dentries.get(dentry) else {
        return Err(-ENOENT);
    };
    let Some(inode) = inodes.get(d.d_inode) else {
        return Err(-ENOENT);
    };
    let inode = *inode;
    let err = xattr_permission(reg, cred, &inode, name, MAY_READ);
    if err != 0 {
        return Err(err);
    }
    resolve_generic(&inode, name)?;
    let Some(store) = stores.iter().find(|s| s.inode == d.d_inode) else {
        return Err(-ENODATA);
    };
    let Some(i) = store.find(name) else {
        return Err(-ENODATA);
    };
    let e = store.entries[i].as_ref().unwrap();
    match buf {
        None => Ok(e.value_len),
        Some(b) if b.len() < e.value_len => Err(-ERANGE),
        Some(b) => {
            b[..e.value_len].copy_from_slice(&e.value[..e.value_len]);
            Ok(e.value_len)
        }
    }
}

/// `vfs_removexattr()` (fs/xattr.c): permission,
/// handler resolution, then removal.
#[allow(clippy::too_many_arguments)] // the pinned vfs_xattr context
pub fn vfs_removexattr(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &InodeTable,
    stores: &mut [XattrStore],
    dentry: usize,
    name: &[u8],
) -> i32 {
    let Some(d) = dentries.get(dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(d.d_inode) else {
        return -ENOENT;
    };
    let inode = *inode;
    let err = xattr_permission(reg, cred, &inode, name, MAY_WRITE);
    if err != 0 {
        return err;
    }
    if let Err(e) = resolve_generic(&inode, name) {
        return e;
    }
    let Some(store) = stores.iter_mut().find(|s| s.inode == d.d_inode) else {
        return -ENODATA;
    };
    match store.find(name) {
        Some(i) => {
            store.entries[i] = None;
            0
        }
        None => -ENODATA,
    }
}

/// `vfs_listxattr()` (fs/xattr.c): the NUL
/// terminated names in allocation order.
#[allow(clippy::too_many_arguments)] // the pinned vfs_xattr context
pub fn vfs_listxattr(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &InodeTable,
    stores: &[XattrStore],
    dentry: usize,
    buf: Option<&mut [u8]>,
) -> Result<usize, i32> {
    let Some(d) = dentries.get(dentry) else {
        return Err(-ENOENT);
    };
    let Some(inode) = inodes.get(d.d_inode) else {
        return Err(-ENOENT);
    };
    let inode = *inode;
    let err = xattr_permission(reg, cred, &inode, b"user.", MAY_READ);
    if err != 0 {
        return Err(err);
    }
    if !inode.xattr_enabled {
        return Err(-EOPNOTSUPP);
    }
    let Some(store) = stores.iter().find(|s| s.inode == d.d_inode) else {
        return Ok(0);
    };
    let total: usize = store.entries.iter().flatten().map(|e| e.name_len + 1).sum();
    match buf {
        None => Ok(total),
        Some(b) if b.len() < total => Err(-ERANGE),
        Some(b) => {
            let mut off = 0;
            for e in store.entries.iter().flatten() {
                b[off..off + e.name_len].copy_from_slice(&e.name[..e.name_len]);
                off += e.name_len;
                b[off] = 0;
                off += 1;
            }
            Ok(off)
        }
    }
}
