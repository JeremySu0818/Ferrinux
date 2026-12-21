// SPDX-License-Identifier: GPL-2.0-only
//! LSM hook denial ordering (security/security.c,
//! fs/namei.c:628, fs/namei.c:4292, fs/namei.c:4844,
//! fs/open.c:934): DAC denials precede LSM denials,
//! `file_open` runs before `->open`, `file_post_open`
//! runs before truncate, and `file_truncate` runs
//! after `get_write_access` (which is always dropped).

use std::cell::Cell;

use fs_core::dentry::DentryTable;
use fs_core::dentry_open::{do_dentry_open, handle_truncate, Fops};
use fs_core::inode::InodeTable;
use fs_core::lsm::LsmHooks;
use fs_core::mount::{MountTable, Path};
use fs_core::open::{do_open, FileTable, OpenOps, O_RDONLY, O_RDWR, O_TRUNC};
use fs_core::permission::{
    inode_permission, inode_permission_lsm, may_open_lsm, Cred,
};
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

fn world() -> (
    FileSystemRegistry,
    InodeTable,
    DentryTable,
    MountTable,
    usize,
    usize,
) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut mounts = MountTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let root_inode = inodes.new_inode(sb).unwrap();
    inodes.get_mut(root_inode).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, root_inode);
    let mnt = mounts.mount_nodev(sb, root, 0).unwrap();
    let i = inodes.new_inode(sb).unwrap();
    let obj = inodes.get_mut(i).unwrap();
    obj.i_mode = S_IFREG | 0o644;
    obj.i_uid = 1000;
    obj.i_gid = 1000;
    obj.i_size = 4096;
    let d = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(d, i);
    (reg, inodes, dentries, mounts, mnt, d)
}

#[test]
fn lsm_inode_permission_runs_last() {
    let (reg, _inodes, _d, _m, _mnt, _dentry) = world();
    // DAC denial precedes the LSM hook: the hook is not
    // consulted and the DAC errno (-EACCES) wins.
    let hook_calls = Cell::new(0);
    let mut hooks = LsmHooks {
        inode_permission: Some(&mut |_, _, _| {
            hook_calls.set(hook_calls.get() + 1);
            -EPERM
        }),
        file_open: None,
        file_post_open: None,
        file_truncate: None,
    };
    let other = Cred::new(2000, 2000);
    let writable = fs_core::inode::Inode {
        i_mode: S_IFREG | 0o644,
        i_uid: 1000,
        ..Default::default()
    };
    assert_eq!(
        inode_permission_lsm(&reg, &other, &writable, MAY_WRITE, Some(&mut hooks)),
        -EACCES
    );
    assert_eq!(hook_calls.get(), 0);
    // DAC pass: the LSM hook is the last word.
    let owner = Cred::new(1000, 1000);
    assert_eq!(
        inode_permission_lsm(&reg, &owner, &writable, MAY_READ, Some(&mut hooks)),
        -EPERM
    );
    assert_eq!(hook_calls.get(), 1);
    // A hook that allows, and no hooks at all, both allow.
    let mut allow = LsmHooks {
        inode_permission: Some(&mut |_, _, _| 0),
        file_open: None,
        file_post_open: None,
        file_truncate: None,
    };
    assert_eq!(
        inode_permission_lsm(&reg, &owner, &writable, MAY_READ, Some(&mut allow)),
        0
    );
    assert_eq!(inode_permission_lsm(&reg, &owner, &writable, MAY_READ, None), 0);
    // The no-LSM wrapper is unchanged.
    assert_eq!(inode_permission(&reg, &other, &writable, MAY_WRITE), -EACCES);
}

#[test]
fn lsm_may_open_dac_before_lsm() {
    let (reg, mut inodes, mut dentries, mounts, mnt, _d) = world();
    let sb = reg.superblocks.iter().position(|s| s.is_some()).unwrap();
    let i = inodes.new_inode(sb).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFREG | 0o600;
    inodes.get_mut(i).unwrap().i_uid = 1000;
    let d = dentries.d_alloc(NIL, b"g").unwrap();
    dentries.d_instantiate(d, i);
    let path = Path { mnt, dentry: d };
    let hook_calls = Cell::new(0);
    let mut hooks = LsmHooks {
        inode_permission: Some(&mut |_, _, _| {
            hook_calls.set(hook_calls.get() + 1);
            -EPERM
        }),
        file_open: None,
        file_post_open: None,
        file_truncate: None,
    };
    // Non-owner: DAC denies before the LSM hook runs.
    assert_eq!(
        may_open_lsm(
            &reg, &mounts, &dentries, &inodes, &Cred::new(2000, 2000), path, MAY_READ, O_RDONLY,
            Some(&mut hooks)
        ),
        -EACCES
    );
    assert_eq!(hook_calls.get(), 0);
    // Owner: DAC passes, the LSM hook denies.
    assert_eq!(
        may_open_lsm(
            &reg, &mounts, &dentries, &inodes, &Cred::new(1000, 1000), path, MAY_READ, O_RDONLY,
            Some(&mut hooks)
        ),
        -EPERM
    );
    assert_eq!(hook_calls.get(), 1);
}

#[test]
fn do_open_post_open_denial_skips_truncate() {
    let (_reg, inodes, dentries, _m, mnt, d) = world();
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR | O_TRUNC).unwrap();
    let path = Path { mnt, dentry: d };
    let mut seen_acc_mode = None;
    let mut truncated = false;
    let mut opened = false;
    assert_eq!(
        do_open(
            &mut files,
            &dentries,
            &inodes,
            h,
            path,
            O_RDWR | O_TRUNC,
            MAY_READ | MAY_WRITE,
            &mut OpenOps {
                complete_walk: &mut || 0,
                may_open: &mut |_| 0,
                open_file: &mut || {
                    opened = true;
                    0
                },
                post_open: &mut |acc| {
                    seen_acc_mode = Some(acc);
                    -EPERM
                },
                truncate: &mut || {
                    truncated = true;
                    0
                },
            },
        ),
        -EPERM
    );
    assert!(opened, "vfs_open ran before the post_open denial");
    assert_eq!(seen_acc_mode, Some(MAY_READ | MAY_WRITE));
    assert!(!truncated, "a post_open denial skips the truncate");
}

#[test]
fn do_open_may_open_denial_skips_post_open() {
    let (_reg, inodes, dentries, _m, mnt, d) = world();
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR | O_TRUNC).unwrap();
    let path = Path { mnt, dentry: d };
    assert_eq!(
        do_open(
            &mut files,
            &dentries,
            &inodes,
            h,
            path,
            O_RDWR | O_TRUNC,
            MAY_READ | MAY_WRITE,
            &mut OpenOps {
                complete_walk: &mut || 0,
                may_open: &mut |_| -EACCES,
                open_file: &mut || panic!("denied before open"),
                post_open: &mut |_| panic!("no post_open on may_open denial"),
                truncate: &mut || panic!("no truncate on may_open denial"),
            },
        ),
        -EACCES
    );
}

#[test]
fn dentry_open_file_open_denial_precedes_open_hook() {
    let (_reg, mut inodes, dentries, _m, mnt, d) = world();
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDONLY).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    let fops = Fops {
        open: true,
        read: true,
        ..Default::default()
    };
    let mut open_called = false;
    let mut seen_flags = None;
    let mut hooks = LsmHooks {
        inode_permission: None,
        file_open: Some(&mut |_, flags, _| {
            seen_flags = Some(flags);
            -EPERM
        }),
        file_post_open: None,
        file_truncate: None,
    };
    assert_eq!(
        do_dentry_open(
            &mut files,
            &dentries,
            &mut inodes,
            h,
            Some(fops),
            1,
            Some(&mut |_, _| {
                open_called = true;
                0
            }),
            &Cred::new(1000, 1000),
            Some(&mut hooks),
        ),
        -EPERM
    );
    assert!(!open_called, "security_file_open precedes ->open");
    assert_eq!(seen_flags, Some(O_RDONLY));
    // Cleanup: readcount dropped, path and inode unbound.
    let inode_handle = dentries.get(d).unwrap().d_inode;
    assert_eq!(inodes.get(inode_handle).unwrap().readcount, 0);
    let f = files.get(h).unwrap();
    assert_eq!((f.f_path.mnt, f.f_path.dentry, f.f_inode), (NIL, NIL, NIL));
}

#[test]
fn dentry_open_file_open_denial_drops_write_access() {
    let (_reg, mut inodes, dentries, _m, mnt, d) = world();
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    let mut hooks = LsmHooks {
        inode_permission: None,
        file_open: Some(&mut |_, _, _| -EPERM),
        file_post_open: None,
        file_truncate: None,
    };
    assert_eq!(
        do_dentry_open(
            &mut files,
            &dentries,
            &mut inodes,
            h,
            Some(Fops {
                open: false,
                ..Default::default()
            }),
            1,
            None,
            &Cred::new(1000, 1000),
            Some(&mut hooks),
        ),
        -EPERM
    );
    let inode_handle = dentries.get(d).unwrap().d_inode;
    assert_eq!(inodes.get(inode_handle).unwrap().write_access, 0);
}

#[test]
fn handle_truncate_lsm_denial_preserves_size_and_access() {
    let (reg, mut inodes, dentries, _m, mnt, d) = world();
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    let inode_handle = dentries.get(d).unwrap().d_inode;
    let cred = Cred::new(1000, 1000);
    let mut hooks = LsmHooks {
        inode_permission: None,
        file_open: None,
        file_post_open: None,
        file_truncate: Some(&mut |_| -EPERM),
    };
    assert_eq!(
        handle_truncate(&reg, &cred, &dentries, &mut inodes, &files, h, Some(&mut hooks)),
        -EPERM
    );
    let inode = inodes.get(inode_handle).unwrap();
    assert_eq!(inode.i_size, 4096, "do_truncate must not run");
    assert_eq!(inode.write_access, 0, "write access is always dropped");
    // An allowing hook truncates normally.
    let mut allow = LsmHooks {
        inode_permission: None,
        file_open: None,
        file_post_open: None,
        file_truncate: Some(&mut |_| 0),
    };
    assert_eq!(
        handle_truncate(&reg, &cred, &dentries, &mut inodes, &files, h, Some(&mut allow)),
        0
    );
    assert_eq!(inodes.get(inode_handle).unwrap().i_size, 0);
    assert_eq!(inodes.get(inode_handle).unwrap().write_access, 0);
}
