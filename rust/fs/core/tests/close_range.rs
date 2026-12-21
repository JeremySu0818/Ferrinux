//! `close_range` host cells (fs/file.c:818).

use fs_core::close_range::*;
use fs_core::fdtable::FdTable;

fn setup() -> FdTable {
    let mut fds = FdTable::default();
    for fd in 0..6 {
        fds.install(fd, 100 + fd, false).unwrap();
    }
    fds
}

#[test]
fn close_range_closes() {
    let mut fds = setup();
    assert_eq!(close_range(&mut fds, 2, 4, 0), 0);
    assert!(fds.get(0).is_some());
    assert!(fds.get(1).is_some());
    assert!(fds.get(2).is_none());
    assert!(fds.get(3).is_none());
    assert!(fds.get(4).is_none());
    assert!(fds.get(5).is_some());
    // UNSHARE without CLOEXEC closes as well (single table).
    let mut fds = setup();
    assert_eq!(close_range(&mut fds, 0, 1, CLOSE_RANGE_UNSHARE), 0);
    assert!(fds.get(0).is_none() && fds.get(1).is_none());
}

#[test]
fn close_range_cloexec() {
    let mut fds = setup();
    assert_eq!(close_range(&mut fds, 1, 3, CLOSE_RANGE_CLOEXEC), 0);
    assert!(!fds.get(0).unwrap().cloexec);
    assert!(fds.get(1).unwrap().cloexec);
    assert!(fds.get(2).unwrap().cloexec);
    assert!(fds.get(3).unwrap().cloexec);
    assert!(!fds.get(4).unwrap().cloexec);
    // UNSHARE|CLOEXEC: cloexec, not close.
    let mut fds = setup();
    assert_eq!(
        close_range(&mut fds, 0, 1, CLOSE_RANGE_UNSHARE | CLOSE_RANGE_CLOEXEC),
        0
    );
    assert!(fds.get(0).is_some() && fds.get(0).unwrap().cloexec);
}

#[test]
fn close_range_gates() {
    let mut fds = setup();
    // Bad flag: -EINVAL.
    assert_eq!(close_range(&mut fds, 0, 1, 1), -22);
    // fd > max_fd: -EINVAL.
    assert_eq!(close_range(&mut fds, 5, 2, 0), -22);
    // Nothing changed.
    assert!(fds.get(0).is_some() && fds.get(5).is_some());
}
