//! `vfs_fsync_range` / `vfs_fsync` / `do_fsync`
//! host cells (fs/sync.c:178, 198, 204).

use std::cell::RefCell;

use fs_core::fdtable::FdTable;
use fs_core::fsync::*;
use fs_core::open::FileTable;

#[test]
fn fsync_range_datasync_and_lazytime() {
    let mut files = FileTable::default();
    let f = files.alloc_empty_file(0).unwrap();
    let mut lazy = 0;
    let seen = RefCell::new(None::<(i64, i64, bool)>);
    let mut hook = |start: i64, end: i64, datasync: bool| -> i32 {
        *seen.borrow_mut() = Some((start, end, datasync));
        0
    };
    // Full fsync: lazitime runs, range is 0..MAX.
    assert_eq!(
        vfs_fsync(f, &files, false, Some(&mut hook), &mut || lazy += 1),
        0
    );
    assert_eq!(*seen.borrow(), Some((0, i64::MAX, false)));
    assert_eq!(lazy, 1);
    // fdatasync: no lazitime.
    assert_eq!(
        vfs_fsync(f, &files, true, Some(&mut hook), &mut || lazy += 1),
        0
    );
    assert_eq!(*seen.borrow(), Some((0, i64::MAX, true)));
    assert_eq!(lazy, 1);
    // Explicit range passes through.
    assert_eq!(
        vfs_fsync_range(f, &files, 10, 20, true, Some(&mut hook), &mut || {}),
        0
    );
    assert_eq!(*seen.borrow(), Some((10, 20, true)));
    // Hook error propagates.
    let mut bad = |_: i64, _: i64, _: bool| -> i32 { -5 };
    assert_eq!(vfs_fsync(f, &files, true, Some(&mut bad), &mut || {}), -5);
}

#[test]
fn fsync_no_handler_and_bad_fd() {
    let mut files = FileTable::default();
    let f = files.alloc_empty_file(0).unwrap();
    // No f_op->fsync: -EINVAL, lazitime not run.
    let mut lazy = 0;
    assert_eq!(vfs_fsync(f, &files, false, None, &mut || lazy += 1), -22);
    assert_eq!(lazy, 0);
    // Unknown file / fd: -EBADF.
    let mut hook = |_: i64, _: i64, _: bool| -> i32 { 0 };
    assert_eq!(
        vfs_fsync_range(999, &files, 0, 1, true, Some(&mut hook), &mut || {}),
        -9
    );
    assert_eq!(
        do_fsync(&files, 999, false, Some(&mut hook), &mut || {}),
        -9
    );
    assert_eq!(do_fsync(&files, f, false, Some(&mut hook), &mut || {}), 0);
}

#[test]
fn ksys_fsync_fd_lookup() {
    let mut files = FileTable::default();
    let f = files.alloc_empty_file(0).unwrap();
    let mut fds = FdTable::default();
    let fd = fds.alloc_fd(3).unwrap();
    fds.install(fd, f, false).unwrap();
    let mut lazy = 0;
    let mut hook = |_: i64, _: i64, ds: bool| -> i32 {
        assert!(ds);
        0
    };
    assert_eq!(
        ksys_fdatasync(&fds, &files, fd, Some(&mut hook), &mut || lazy += 1),
        0
    );
    assert_eq!(lazy, 0);
    files.get_mut(f).unwrap().f_mode = fs_core::FMODE_PATH | fs_core::FMODE_OPENED;
    assert_eq!(
        ksys_fdatasync(&fds, &files, fd, Some(&mut hook), &mut || panic!()),
        -9
    );
    assert_eq!(
        ksys_fsync(&fds, &files, fd, false, None, &mut || panic!()),
        -9
    );
    // Unknown fd: -EBADF.
    assert_eq!(
        ksys_fsync(&fds, &files, 42, false, Some(&mut hook), &mut || {}),
        -9
    );
}
