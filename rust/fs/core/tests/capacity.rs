//! Fixed-capacity table exhaustion: every
//! table must fail honestly (-ENOMEM / -EMFILE)
//! instead of panicking, wrapping, or silently
//! truncating. The capacities are model bounds,
//! not upstream behavior (see
//! docs/inventory/10-integration-classification.md).

use fs_core::dentry::DentryTable;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::mount::MountTable;
use fs_core::open::FileTable;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

#[test]
fn inode_table_exhaustion_is_enomem() {
    let mut inodes = InodeTable::default();
    for _ in 0..MAX_INODES {
        assert!(inodes.alloc_inode(0).is_ok());
    }
    assert_eq!(inodes.alloc_inode(0), Err(-ENOMEM));
}

#[test]
fn dentry_table_exhaustion_is_enomem() {
    let mut dentries = DentryTable::default();
    for _ in 0..MAX_DENTRIES {
        assert!(dentries.d_alloc(NIL, b"x").is_ok());
    }
    assert_eq!(dentries.d_alloc(NIL, b"x"), Err(-ENOMEM));
    // Overlong names are rejected before capacity.
    assert_eq!(dentries.d_alloc(NIL, &[b'a'; NAME_MAX + 1]), Err(-36));
}

#[test]
fn mount_table_exhaustion_is_enomem() {
    let mut mounts = MountTable::default();
    for _ in 0..MAX_MOUNTS {
        assert!(mounts.alloc_vfsmnt().is_ok());
    }
    assert_eq!(mounts.alloc_vfsmnt(), Err(-ENOMEM));
}

#[test]
fn file_table_exhaustion_is_enomem() {
    let mut files = FileTable::default();
    for _ in 0..32 {
        assert!(files.alloc_empty_file(0).is_ok());
    }
    assert_eq!(files.alloc_empty_file(0), Err(-ENOMEM));
}

#[test]
fn fd_table_exhaustion_is_emfile() {
    let mut fds = FdTable {
        nofile: MAX_FDS as u32,
        ..Default::default()
    };
    for _ in 0..MAX_FDS {
        assert!(fds.alloc_fd(0).is_ok());
    }
    assert_eq!(fds.alloc_fd(0), Err(-24)); // -EMFILE
                                           // fs/file.c alloc_fd and f_dupfd check different conditions.
    assert_eq!(fds.alloc_fd(MAX_FDS as u32), Err(-EMFILE));
    fds.nofile = 0;
    assert_eq!(fds.alloc_fd(0), Err(-EMFILE));
    assert_eq!(fcntl::f_dupfd(&mut fds, 1, 0, false), Err(-EINVAL));
}

#[test]
fn superblock_table_exhaustion_is_enomem() {
    let mut reg = FileSystemRegistry::default();
    for i in 0..MAX_SUPERBLOCKS {
        let name = format!("fs{i}").into_bytes();
        assert!(reg.sget(&name, i as u64, |_| {}).is_ok());
    }
    assert_eq!(reg.sget(b"zz", 99, |_| {}), Err(-ENOMEM));
}
