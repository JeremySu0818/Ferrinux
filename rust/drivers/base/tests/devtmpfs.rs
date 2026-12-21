//! devtmpfs request-construction host cells
//! (drivers/base/devtmpfs.c:160-320).

use drivers_base::devtmpfs::*;

#[test]
fn create_node_defaults() {
    // Thread not running: no-op success.
    assert_eq!(devtmpfs_create_node(false, None, true), Ok(None));
    // Missing devnode: -ENOMEM.
    assert_eq!(devtmpfs_create_node(true, None, true), Err(-12));
    // Mode 0 defaults to 0600.
    let req = devtmpfs_create_node(true, Some((b"block/sda", 0, 0, 0)), true).unwrap().unwrap();
    assert_eq!(req.mode, 0o600);
    assert_eq!(&req.name[..req.name_len], b"block/sda");
    assert_eq!(devtmpfs_request_mode(&req), 0o600 | S_IFBLK);
    // Character device bit.
    let req = devtmpfs_create_node(true, Some((b"tty0", 0o644, 0, 0)), false).unwrap().unwrap();
    assert_eq!(devtmpfs_request_mode(&req), 0o644 | S_IFCHR);
    // Supplied mode is kept.
    let req = devtmpfs_create_node(true, Some((b"x", 0o777, 1, 2)), false).unwrap().unwrap();
    assert_eq!((req.mode, req.uid, req.gid), (0o777, 1, 2));
}

#[test]
fn delete_node() {
    assert_eq!(devtmpfs_delete_node(false, None), Ok(None));
    assert_eq!(devtmpfs_delete_node(true, None), Err(-12));
    let req = devtmpfs_delete_node(true, Some(b"block/sda")).unwrap().unwrap();
    assert!(!req.create);
    assert_eq!(req.mode, 0);
}

#[test]
fn parent_directory_walk() {
    let (parents, overflow) = create_path_parents(b"/dev/block/sda");
    assert!(!overflow);
    assert_eq!(&parents[0].0[..parents[0].1], b"/dev");
    assert_eq!(&parents[1].0[..parents[1].1], b"/dev/block");
    assert_eq!(parents[2].1, 0);
    let (parents, overflow) = create_path_parents(b"sda");
    assert!(!overflow);
    assert_eq!(parents[0].1, 0);
    let (parents, overflow) = create_path_parents(b"a/b/c");
    assert!(!overflow);
    assert_eq!(&parents[0].0[..parents[0].1], b"a");
    assert_eq!(&parents[1].0[..parents[1].1], b"a/b");
    // More than 8 parents: overflow is reported, not dropped silently.
    let (_parents, overflow) = create_path_parents(b"a/b/c/d/e/f/g/h/i/j");
    assert!(overflow);
}

#[test]
fn devnode_name_overflow_is_enametoolong() {
    let long = vec![b'a'; 65];
    assert_eq!(
        devtmpfs_create_node(true, Some((&long, 0o600, 0, 0)), false),
        Err(-36)
    );
    assert_eq!(devtmpfs_delete_node(true, Some(&long)), Err(-36));
    let ok = vec![b'a'; 64];
    assert!(devtmpfs_create_node(true, Some((&ok, 0o600, 0, 0)), false)
        .unwrap()
        .is_some());
}

#[test]
fn queue_submit_drain() {
    let mut q = DevtmpfsQueue::default();
    assert_eq!(q.drain_one(), None);
    let req = devtmpfs_create_node(true, Some((b"tty0", 0, 0, 0)), false).unwrap().unwrap();
    assert_eq!(q.submit(req), 0);
    assert_eq!(q.count, 1);
    assert_eq!(q.drain_one(), Some(req));
    assert_eq!(q.count, 0);
    // Full queue: -ENOSPC.
    for _ in 0..16 {
        assert_eq!(q.submit(req), 0);
    }
    assert_eq!(q.submit(req), -28);
}
