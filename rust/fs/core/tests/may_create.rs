//! `may_create_dentry` / `may_create_in_sticky` host
//! cells (fs/namei.c:3737, 1416).

use fs_core::create::{may_create_dentry, may_create_in_sticky};
use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

fn world() -> (FileSystemRegistry, InodeTable, DentryTable, usize, usize) {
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

#[test]
fn may_create_dentry_gates() {
    let (reg, mut inodes, mut dentries, dir, root) = world();
    let cred = Cred::new(1000, 1000);
    // Fresh negative child under a writable dir: ok.
    let child = dentries.d_alloc(root, b"new").unwrap();
    assert_eq!(
        may_create_dentry(&reg, &cred, &dentries, &inodes, dir, child),
        0
    );
    // Existing child: -EEXIST.
    let existing = dentries.d_alloc(root, b"old").unwrap();
    let i = inodes.new_inode(0).unwrap();
    dentries.d_instantiate(existing, i);
    assert_eq!(
        may_create_dentry(&reg, &cred, &dentries, &inodes, dir, existing),
        -17
    );
    // Non-owner without DAC: -EACCES.
    assert_eq!(
        may_create_dentry(&reg, &Cred::new(2000, 2000), &dentries, &inodes, dir, child),
        -13
    );
    // Dead dir: -ENOENT.
    assert_eq!(
        may_create_dentry(&reg, &cred, &dentries, &inodes, 31, child),
        -2
    );
}

#[test]
fn sticky_create_rules() {
    let cred = Cred::new(2000, 2000);
    let mut inodes = InodeTable::default();
    let i = inodes.new_inode(0).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFREG | 0o644;
    inodes.get_mut(i).unwrap().i_uid = 1000;
    let reg_file = *inodes.get(i).unwrap();
    // Sticky + world-writable, neither dir nor file owner: -EACCES.
    assert_eq!(
        may_create_in_sticky(&cred, S_IFDIR | 0o1777, 3000, &reg_file, 1, 1),
        -13
    );
    // Non-sticky: always allowed.
    assert_eq!(
        may_create_in_sticky(&cred, S_IFDIR | 0o0777, 1000, &reg_file, 1, 1),
        0
    );
    // protected_regular == 0: allowed even sticky.
    assert_eq!(
        may_create_in_sticky(&cred, S_IFDIR | 0o1777, 1000, &reg_file, 1, 0),
        0
    );
    // Directory owner matches the file owner: allowed.
    assert_eq!(
        may_create_in_sticky(&cred, S_IFDIR | 0o1777, 1000, &reg_file, 1, 1),
        0
    );
    // Caller owns the file: allowed.
    assert_eq!(
        may_create_in_sticky(
            &Cred::new(1000, 1000),
            S_IFDIR | 0o1777,
            2000,
            &reg_file,
            1,
            1
        ),
        0
    );
    // Group-writable only + protected_regular >= 2.
    assert_eq!(
        may_create_in_sticky(&cred, S_IFDIR | 0o1770, 3000, &reg_file, 1, 2),
        -13
    );
    assert_eq!(
        may_create_in_sticky(&cred, S_IFDIR | 0o1770, 3000, &reg_file, 1, 1),
        0
    );
    // FIFO with protected_fifos >= 2 in a group-writable sticky dir.
    let mut fifo = reg_file;
    fifo.i_mode = S_IFIFO | 0o644;
    assert_eq!(
        may_create_in_sticky(&cred, S_IFDIR | 0o1770, 3000, &fifo, 2, 0),
        -13
    );
    assert_eq!(
        may_create_in_sticky(&cred, S_IFDIR | 0o1770, 3000, &fifo, 1, 0),
        0
    );
}
