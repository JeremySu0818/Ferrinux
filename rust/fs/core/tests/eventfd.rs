//! `do_eventfd` host cells (fs/eventfd.c:379).

use fs_core::dentry::DentryTable;
use fs_core::eventfd::*;
use fs_core::fcntl::O_CLOEXEC;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::open::{FileTable, O_NONBLOCK, O_RDWR};

#[test]
fn eventfd_creation() {
    let mut fds = FdTable::default();
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let mut ctxs = EventfdTable::default();
    let fd = do_eventfd(
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        &mut ctxs,
        42,
        EFD_SEMAPHORE | O_CLOEXEC | O_NONBLOCK,
    )
    .unwrap();
    assert_eq!(fd, 0);
    assert!(fds.get(0).unwrap().cloexec);
    let f = fds.get(0).unwrap().file;
    // File flags keep O_CLOEXEC (EFD_SHARED_FCNTL_FLAGS) plus O_RDWR.
    assert_eq!(
        files.get(f).unwrap().f_flags,
        O_RDWR | O_NONBLOCK | O_CLOEXEC
    );
    assert_eq!(ctxs.ctxs[0].as_ref().unwrap().count, 42);
    assert_eq!(ctxs.ctxs[0].as_ref().unwrap().id, 0);
    // Second eventfd: next id.
    let fd2 = do_eventfd(
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        &mut ctxs,
        0,
        0,
    )
    .unwrap();
    assert_eq!(fd2, 1);
    assert_eq!(ctxs.ctxs[1].as_ref().unwrap().id, 1);
    assert!(!fds.get(1).unwrap().cloexec);
    // The file is read/write capable.
    assert_eq!(files.get(fds.get(1).unwrap().file).unwrap().f_flags, O_RDWR);
}

#[test]
fn eventfd_flag_gate() {
    let mut fds = FdTable::default();
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let mut ctxs = EventfdTable::default();
    assert_eq!(
        do_eventfd(
            &mut fds,
            &mut dentries,
            &mut inodes,
            &mut files,
            &mut ctxs,
            0,
            0x10
        ),
        Err(-22)
    );
    // No fd was allocated.
    assert!(fds.get(0).is_none());
}
