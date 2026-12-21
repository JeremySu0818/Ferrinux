//! `do_epoll_create` / `epoll_create` host cells
//! (fs/eventpoll.c:2509, 2545).

use fs_core::dentry::DentryTable;
use fs_core::epoll::*;
use fs_core::fcntl::O_CLOEXEC;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::open::{FileTable, O_RDWR};

#[test]
fn epoll_create_flags() {
    let mut fds = FdTable::default();
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let mut eps = EpollTable::default();
    let fd = do_epoll_create(
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        &mut eps,
        EPOLL_CLOEXEC,
    )
    .unwrap();
    assert_eq!(fd, 0);
    assert!(fds.get(0).unwrap().cloexec);
    assert_eq!(
        files.get(fds.get(0).unwrap().file).unwrap().f_flags,
        O_RDWR | O_CLOEXEC
    );
    assert!(eps.eps[0].is_some());
    // Unknown flag: -EINVAL.
    assert_eq!(
        do_epoll_create(
            &mut fds,
            &mut dentries,
            &mut inodes,
            &mut files,
            &mut eps,
            0x100
        ),
        Err(-22)
    );
    // Plain create: no cloexec.
    let fd2 = do_epoll_create(
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        &mut eps,
        0,
    )
    .unwrap();
    assert_eq!(fd2, 1);
    assert!(!fds.get(1).unwrap().cloexec);
}

#[test]
fn epoll_create_legacy_size() {
    let mut fds = FdTable::default();
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let mut eps = EpollTable::default();
    assert_eq!(
        epoll_create(
            &mut fds,
            &mut dentries,
            &mut inodes,
            &mut files,
            &mut eps,
            0
        ),
        Err(-22)
    );
    assert_eq!(
        epoll_create(
            &mut fds,
            &mut dentries,
            &mut inodes,
            &mut files,
            &mut eps,
            -1
        ),
        Err(-22)
    );
    assert_eq!(
        epoll_create(
            &mut fds,
            &mut dentries,
            &mut inodes,
            &mut files,
            &mut eps,
            10
        ),
        Ok(0)
    );
    assert!(!fds.get(0).unwrap().cloexec);
}
