//! `handle_create` / `handle_remove` /
//! `devtmpfs_work_loop` host cells
//! (drivers/base/devtmpfs.c:255-430).

use drivers_base::devtmpfs::{devtmpfs_create_node, devtmpfs_delete_node, DevtmpfsQueue};
use drivers_base::devtmpfs_worker::*;
use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::superblock::FileSystemRegistry;
use fs_core::{NIL, S_IFCHR, S_IFDIR};

fn world() -> (FileSystemRegistry, InodeTable, DentryTable, usize) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let sb = reg.sget(b"devtmpfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let root_inode = inodes.new_inode(sb).unwrap();
    inodes.get_mut(root_inode).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, root_inode);
    (reg, inodes, dentries, root)
}

#[test]
fn handle_create_nested_and_attrs() {
    let (_reg, mut inodes, mut dentries, root) = world();
    assert_eq!(
        handle_create(
            &mut inodes,
            &mut dentries,
            root,
            b"block/sda",
            S_IFCHR | 0o660,
            0,
            6,
            0x10065
        ),
        0
    );
    let block = dentries.d_lookup(root, b"block").unwrap();
    let block_inode = dentries.get(block).unwrap().d_inode;
    assert_eq!(inodes.get(block_inode).unwrap().i_mode & 0o170000, S_IFDIR);
    assert_eq!(inodes.get(block_inode).unwrap().i_private, DEVTMPFS_THREAD_TAG);
    let leaf = dentries.d_lookup(block, b"sda").unwrap();
    let leaf_inode = dentries.get(leaf).unwrap().d_inode;
    let inode = inodes.get(leaf_inode).unwrap();
    assert_eq!(inode.i_mode, S_IFCHR | 0o660);
    assert_eq!((inode.i_uid, inode.i_gid), (0, 6));
    assert_eq!(inode.i_rdev, 0x10065);
    assert_eq!(inode.i_private, DEVTMPFS_THREAD_TAG);
    // Top-level node: no parent creation needed.
    assert_eq!(
        handle_create(
            &mut inodes,
            &mut dentries,
            root,
            b"console",
            S_IFCHR | 0o600,
            0,
            0,
            0x5
        ),
        0
    );
    // Empty name: -ENOENT.
    assert_eq!(handle_create(&mut inodes, &mut dentries, root, b"", 0, 0, 0, 0), -2);
}

#[test]
fn handle_remove_unlinks_and_prunes_parents() {
    let (_reg, mut inodes, mut dentries, root) = world();
    assert_eq!(
        handle_create(
            &mut inodes,
            &mut dentries,
            root,
            b"block/sda",
            S_IFCHR | 0o660,
            0,
            6,
            0x10065,
        ),
        0
    );
    // Wrong devt: not ours, node stays.
    assert_eq!(
        handle_remove(&mut inodes, &mut dentries, root, b"block/sda", false, 0x999),
        0
    );
    assert!(dentries.d_lookup(dentries.d_lookup(root, b"block").unwrap(), b"sda").is_some());
    // Correct devt: unlink + prune the empty parent.
    assert_eq!(
        handle_remove(&mut inodes, &mut dentries, root, b"block/sda", false, 0x10065),
        0
    );
    assert_eq!(dentries.d_lookup(root, b"block"), None);
    // Missing node: -ENOENT.
    assert_eq!(
        handle_remove(&mut inodes, &mut dentries, root, b"block/sda", false, 0x10065),
        -2
    );
}

#[test]
fn work_loop_drains_queue() {
    let (_reg, mut inodes, mut dentries, root) = world();
    let mut queue = DevtmpfsQueue::default();
    let create = devtmpfs_create_node(true, Some((b"tty0", 0o600, 0, 0)), false)
        .unwrap()
        .unwrap();
    assert_eq!(queue.submit(create), 0);
    let delete = devtmpfs_delete_node(true, Some(b"tty0")).unwrap().unwrap();
    assert_eq!(queue.submit(delete), 0);
    let (results, count) = devtmpfs_work_loop(&mut queue, &mut inodes, &mut dentries, root, 0x10065);
    assert_eq!(count, 2);
    assert_eq!(results[..2], [0, 0]);
    assert_eq!(queue.count, 0);
    assert_eq!(dentries.d_lookup(root, b"tty0"), None);
}
