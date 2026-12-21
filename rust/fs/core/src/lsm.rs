// SPDX-License-Identifier: GPL-2.0-only
//! LSM hook dispatch for the open path (security/security.c,
//! include/linux/lsm_hook.h). The upstream hooks are
//! `call_int_hook`s: with no LSM module loaded every hook
//! returns 0. This module models that dispatch as optional
//! callbacks keyed by the current `Cred`:
//!
//! - `security_inode_permission` — last in `inode_permission`
//!   (after `sb_permission`, the immutable gate and
//!   `generic_permission`).
//! - `security_file_open` — in `do_dentry_open`, after `f_op`
//!   installation and before `->open`.
//! - `security_file_post_open` — in `do_open`, after `vfs_open`
//!   and before `handle_truncate`.
//! - `security_file_truncate` — in `handle_truncate`, after
//!   `get_write_access` and before `do_truncate`.
//!
//! Denial ordering is the upstream one: a DAC denial is
//! reported before any LSM denial, and a `file_open` denial
//! runs the `do_dentry_open` cleanup (write access dropped).

use super::inode::Inode;
use super::permission::Cred;

pub type InodePermissionHook<'a> = Option<&'a mut dyn FnMut(&Cred, &Inode, u32) -> i32>;
pub type FileOpenHook<'a> = Option<&'a mut dyn FnMut(&Cred, u32, &Inode) -> i32>;
pub type FilePostOpenHook<'a> = Option<&'a mut dyn FnMut(&Cred, u32) -> i32>;
pub type FileTruncateHook<'a> = Option<&'a mut dyn FnMut(&Cred) -> i32>;

/// The LSM hooks consulted by the open path. `None` = no
/// module provides the hook (the `call_int_hook` 0 default).
pub struct LsmHooks<'a> {
    pub inode_permission: InodePermissionHook<'a>,
    pub file_open: FileOpenHook<'a>,
    pub file_post_open: FilePostOpenHook<'a>,
    pub file_truncate: FileTruncateHook<'a>,
}

impl<'a> LsmHooks<'a> {
    /// No LSM loaded: every hook allows.
    pub fn none() -> Self {
        Self {
            inode_permission: None,
            file_open: None,
            file_post_open: None,
            file_truncate: None,
        }
    }
}

/// `security_inode_permission()` (security/security.c:2687):
/// the LSM's last-word check on an inode mask.
pub fn security_inode_permission(
    hooks: Option<&mut LsmHooks<'_>>,
    cred: &Cred,
    inode: &Inode,
    mask: u32,
) -> i32 {
    match hooks {
        Some(hooks) => match &mut hooks.inode_permission {
            Some(f) => f(cred, inode, mask),
            None => 0,
        },
        None => 0,
    }
}

/// `security_file_open()` (security/security.c:2744): save
/// open-time state / deny the open.
pub fn security_file_open(
    hooks: Option<&mut LsmHooks<'_>>,
    cred: &Cred,
    f_flags: u32,
    inode: &Inode,
) -> i32 {
    match hooks {
        Some(hooks) => match &mut hooks.file_open {
            Some(f) => f(cred, f_flags, inode),
            None => 0,
        },
        None => 0,
    }
}

/// `security_file_post_open()` (security/security.c:2760):
/// evaluate the file after a successful `vfs_open`.
pub fn security_file_post_open(
    hooks: Option<&mut LsmHooks<'_>>,
    cred: &Cred,
    acc_mode: u32,
) -> i32 {
    match hooks {
        Some(hooks) => match &mut hooks.file_post_open {
            Some(f) => f(cred, acc_mode),
            None => 0,
        },
        None => 0,
    }
}

/// `security_file_truncate()` (security/security.c:2776).
pub fn security_file_truncate(hooks: Option<&mut LsmHooks<'_>>, cred: &Cred) -> i32 {
    match hooks {
        Some(hooks) => match &mut hooks.file_truncate {
            Some(f) => f(cred),
            None => 0,
        },
        None => 0,
    }
}
