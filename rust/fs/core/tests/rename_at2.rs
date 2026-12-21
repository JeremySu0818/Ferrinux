//! `filename_renameat2` host cells (fs/namei.c:6252).
//! Lookup and last-component resolution are seams;
//! the driver gates themselves are exercised here.

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::permission::Cred;
use fs_core::rename::RENAME_EXCHANGE;
use fs_core::rename_at2::*;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

struct World {
    reg: FileSystemRegistry,
    inodes: InodeTable,
    dentries: DentryTable,
    dir_ino: usize,
    root: usize,
    src: usize,
    dst: usize,
}

fn world() -> World {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir_ino = inodes.new_inode(sb).unwrap();
    inodes.get_mut(dir_ino).unwrap().i_mode = S_IFDIR | 0o755;
    inodes.get_mut(dir_ino).unwrap().i_uid = 1000;
    dentries.d_instantiate(root, dir_ino);
    let file = inodes.new_inode(sb).unwrap();
    inodes.get_mut(file).unwrap().i_mode = S_IFREG | 0o644;
    inodes.get_mut(file).unwrap().i_uid = 1000;
    let src = dentries.d_alloc(root, b"old").unwrap();
    dentries.d_instantiate(src, file);
    let dst = dentries.d_alloc(root, b"new").unwrap(); // negative target
    World {
        reg,
        inodes,
        dentries,
        dir_ino,
        root,
        src,
        dst,
    }
}

fn parent(_w: &World, dentry: usize, ty: LastType, trailing: bool) -> ParentLookup {
    ParentLookup {
        parent: Path { mnt: 0, dentry },
        last_type: ty,
        trailing_slash: trailing,
    }
}

fn resolved(w: &World) -> ResolvedRename {
    ResolvedRename {
        old_dir: w.dir_ino,
        new_dir: w.dir_ino,
        old_dentry: w.src,
        new_dentry: w.dst,
        has_rename_op: true,
        old_is_mountpoint: false,
        new_is_mountpoint: false,
    }
}

fn run(
    w: &mut World,
    cred: &Cred,
    flags: u32,
    old: ParentLookup,
    new: ParentLookup,
    resolve: ResolvedRename,
    rename_ret: i32,
) -> (i32, bool) {
    let mut called = false;
    let ret = filename_renameat2(
        &w.reg,
        cred,
        &mut w.dentries,
        &mut w.inodes,
        flags,
        &mut || Ok(old),
        &mut || Ok(new),
        &mut |_, _| Ok(resolve),
        &mut || {
            called = true;
            rename_ret
        },
    );
    (ret, called)
}

#[test]
fn flag_validation() {
    let mut w = world();
    let cred = Cred::new(1000, 1000);
    let old = parent(&w, w.root, LastType::Norm, false);
    let new = parent(&w, w.root, LastType::Norm, false);
    let resolve = resolved(&w);
    let (ret, called) = run(&mut w, &cred, 0x10, old, new, resolve, 0);
    assert_eq!(ret, -22); // -EINVAL: unknown flag
    assert!(!called);
    let old = parent(&w, w.root, LastType::Norm, false);
    let new = parent(&w, w.root, LastType::Norm, false);
    let resolve = resolved(&w);
    let (ret, called) = run(
        &mut w,
        &cred,
        RENAME_NOREPLACE | RENAME_EXCHANGE,
        old,
        new,
        resolve,
        0,
    );
    assert_eq!(ret, -22); // -EINVAL: conflicting flags
    assert!(!called);
    let old = parent(&w, w.root, LastType::Norm, false);
    let new = parent(&w, w.root, LastType::Norm, false);
    let resolve = resolved(&w);
    let (ret, _) = run(&mut w, &cred, 0, old, new, resolve, 0);
    assert_eq!(ret, 0);
}

#[test]
fn mount_and_last_type_gates() {
    let mut w = world();
    let cred = Cred::new(1000, 1000);
    // Cross-mount: -EXDEV.
    let mut new = parent(&w, w.root, LastType::Norm, false);
    new.parent.mnt = 1;
    let old = parent(&w, w.root, LastType::Norm, false);
    let resolve = resolved(&w);
    let (ret, called) = run(&mut w, &cred, 0, old, new, resolve, 0);
    assert_eq!(ret, -18);
    assert!(!called);
    // old_type LAST_ROOT: -EBUSY.
    let old = parent(&w, w.root, LastType::Root, false);
    let new = parent(&w, w.root, LastType::Norm, false);
    let resolve = resolved(&w);
    let (ret, _) = run(&mut w, &cred, 0, old, new, resolve, 0);
    assert_eq!(ret, -16);
    // new_type LAST_DOT with NOREPLACE: -EEXIST.
    let old = parent(&w, w.root, LastType::Norm, false);
    let new = parent(&w, w.root, LastType::Dot, false);
    let resolve = resolved(&w);
    let (ret, _) = run(&mut w, &cred, RENAME_NOREPLACE, old, new, resolve, 0);
    assert_eq!(ret, -17);
    // new_type LAST_DOT without NOREPLACE: -EBUSY.
    let old = parent(&w, w.root, LastType::Norm, false);
    let new = parent(&w, w.root, LastType::Dot, false);
    let resolve = resolved(&w);
    let (ret, _) = run(&mut w, &cred, 0, old, new, resolve, 0);
    assert_eq!(ret, -16);
}

#[test]
fn trailing_slash_and_lookup_errors() {
    let mut w = world();
    let cred = Cred::new(1000, 1000);
    // Trailing slash on a non-directory source: -ENOTDIR.
    let old = parent(&w, w.root, LastType::Norm, true);
    let new = parent(&w, w.root, LastType::Norm, false);
    let resolve = resolved(&w);
    let (ret, called) = run(&mut w, &cred, 0, old, new, resolve, 0);
    assert_eq!(ret, -20);
    assert!(!called);
    // Old lookup failure propagates.
    let ret = filename_renameat2(
        &w.reg,
        &cred,
        &mut w.dentries,
        &mut w.inodes,
        0,
        &mut || Err(-2),
        &mut || panic!("new lookup must not run"),
        &mut |_, _| panic!("resolve must not run"),
        &mut || panic!("rename must not run"),
    );
    assert_eq!(ret, -2);
    // New lookup failure propagates.
    let old = parent(&w, w.root, LastType::Norm, false);
    let ret = filename_renameat2(
        &w.reg,
        &cred,
        &mut w.dentries,
        &mut w.inodes,
        0,
        &mut || Ok(old),
        &mut || Err(-2),
        &mut |_, _| panic!("resolve must not run"),
        &mut || panic!("rename must not run"),
    );
    assert_eq!(ret, -2);
}

#[test]
fn exchange_negative_target_falls_through() {
    let mut w = world();
    let cred = Cred::new(1000, 1000);
    // RENAME_EXCHANGE onto a negative (non-dir)
    // target with no trailing slash reaches
    // vfs_rename.
    let old = parent(&w, w.root, LastType::Norm, false);
    let new = parent(&w, w.root, LastType::Norm, false);
    let resolve = resolved(&w);
    let (ret, called) = run(&mut w, &cred, RENAME_EXCHANGE, old, new, resolve, 0);
    assert_eq!(ret, 0);
    assert!(called);
    // With a trailing slash on the new name: -ENOTDIR.
    let old = parent(&w, w.root, LastType::Norm, false);
    let new = parent(&w, w.root, LastType::Norm, true);
    let resolve = resolved(&w);
    let (ret, called) = run(&mut w, &cred, RENAME_EXCHANGE, old, new, resolve, 0);
    assert_eq!(ret, -20);
    assert!(!called);
}

#[test]
fn rename_error_propagates() {
    let mut w = world();
    let cred = Cred::new(1000, 1000);
    let old = parent(&w, w.root, LastType::Norm, false);
    let new = parent(&w, w.root, LastType::Norm, false);
    let resolve = resolved(&w);
    let (ret, called) = run(&mut w, &cred, 0, old, new, resolve, -28); // -ENOSPC
    assert_eq!(ret, -28);
    assert!(called);
}
