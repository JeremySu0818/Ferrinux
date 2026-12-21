//! `may_delete_dentry` / `vfs_rename` decision legs
//! host cells (fs/namei.c:3651, 3684, 6080).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::permission::Cred;
use fs_core::rename::*;
use fs_core::superblock::FileSystemRegistry;
use fs_core::EBUSY;
use fs_core::*;

fn setup() -> (FileSystemRegistry, InodeTable, DentryTable, usize, usize) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(sb).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    inodes.get_mut(dir).unwrap().i_uid = 1000;
    dentries.d_instantiate(root, dir);
    (reg, inodes, dentries, dir, root)
}

fn add_entry(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    parent: usize,
    mode: u32,
    uid: u32,
) -> usize {
    let i = inodes.new_inode(0).unwrap();
    let obj = inodes.get_mut(i).unwrap();
    obj.i_mode = mode;
    obj.i_uid = uid;
    let d = dentries.d_alloc(parent, b"e").unwrap();
    dentries.d_add(d, i);
    d
}

#[test]
fn check_sticky_rules() {
    let mut inodes = InodeTable::default();
    let dir = inodes.new_inode(0).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o1777;
    inodes.get_mut(dir).unwrap().i_uid = 1000;
    let file = inodes.new_inode(0).unwrap();
    inodes.get_mut(file).unwrap().i_mode = S_IFREG | 0o644;
    inodes.get_mut(file).unwrap().i_uid = 2000;
    let dir_inode = *inodes.get(dir).unwrap();
    let file_inode = *inodes.get(file).unwrap();
    // Stranger: denied.
    assert!(check_sticky(
        &Cred::new(3000, 3000),
        &dir_inode,
        &file_inode
    ));
    // File owner: allowed.
    assert!(!check_sticky(
        &Cred::new(2000, 2000),
        &dir_inode,
        &file_inode
    ));
    // Dir owner: allowed.
    assert!(!check_sticky(
        &Cred::new(1000, 1000),
        &dir_inode,
        &file_inode
    ));
    // CAP_FOWNER: allowed.
    assert!(!check_sticky(
        &Cred::new(3000, 3000).with_cap(CAP_FOWNER),
        &dir_inode,
        &file_inode
    ));
    // Non-sticky dir: always allowed.
    let mut plain = dir_inode;
    plain.i_mode = S_IFDIR | 0o777;
    assert!(!check_sticky(&Cred::new(3000, 3000), &plain, &file_inode));
}

#[test]
fn may_delete_dentry_gates() {
    let (reg, mut inodes, mut dentries, dir, root) = setup();
    let cred = Cred::new(1000, 1000);
    let d = add_entry(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    assert_eq!(
        may_delete_dentry(&reg, &cred, &dentries, &inodes, dir, d, false),
        0
    );
    // Directory victim with isdir=false: -EISDIR.
    let d = add_entry(&mut inodes, &mut dentries, root, S_IFDIR | 0o755, 1000);
    assert_eq!(
        may_delete_dentry(&reg, &cred, &dentries, &inodes, dir, d, false),
        -21
    );
    // File victim with isdir=true: -ENOTDIR.
    let d = add_entry(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    assert_eq!(
        may_delete_dentry(&reg, &cred, &dentries, &inodes, dir, d, true),
        -20
    );
    // Immutable victim: -EPERM.
    let d = add_entry(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    inodes
        .get_mut(dentries.get(d).unwrap().d_inode)
        .unwrap()
        .i_flags |= S_IMMUTABLE;
    assert_eq!(
        may_delete_dentry(&reg, &cred, &dentries, &inodes, dir, d, false),
        -1
    );
    // Non-writable dir: -EACCES.
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o555;
    assert_eq!(
        may_delete_dentry(&reg, &cred, &dentries, &inodes, dir, d, false),
        -13
    );
}

#[test]
fn vfs_rename_decision_legs() {
    let (reg, mut inodes, mut dentries, dir, root) = setup();
    let cred = Cred::new(1000, 1000);
    let old = add_entry(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    // Same inode on both sides: no-op 0.
    assert_eq!(
        vfs_rename(
            &reg,
            &cred,
            &mut dentries,
            &mut inodes,
            dir,
            dir,
            old,
            old,
            0,
            true,
            false,
            false,
            &mut || panic!("no rename")
        ),
        0
    );
    // Fresh target in the same dir: the callback runs.
    let new_d = dentries.d_alloc(root, b"new").unwrap();
    assert_eq!(
        vfs_rename(
            &reg,
            &cred,
            &mut dentries,
            &mut inodes,
            dir,
            dir,
            old,
            new_d,
            0,
            true,
            false,
            false,
            &mut || 0
        ),
        0
    );
    // No ->rename op: -EPERM.
    assert_eq!(
        vfs_rename(
            &reg,
            &cred,
            &mut dentries,
            &mut inodes,
            dir,
            dir,
            old,
            new_d,
            0,
            false,
            false,
            false,
            &mut || panic!("no rename")
        ),
        -1
    );
    // Mountpoint gate: -EBUSY.
    assert_eq!(
        vfs_rename(
            &reg,
            &cred,
            &mut dentries,
            &mut inodes,
            dir,
            dir,
            old,
            new_d,
            0,
            true,
            true,
            false,
            &mut || panic!("no rename")
        ),
        -EBUSY
    );
    // Swapfile source: -EPERM.
    inodes
        .get_mut(dentries.get(old).unwrap().d_inode)
        .unwrap()
        .i_flags |= S_SWAPFILE;
    assert_eq!(
        vfs_rename(
            &reg,
            &cred,
            &mut dentries,
            &mut inodes,
            dir,
            dir,
            old,
            new_d,
            0,
            true,
            false,
            false,
            &mut || panic!("no rename")
        ),
        -1
    );
}
