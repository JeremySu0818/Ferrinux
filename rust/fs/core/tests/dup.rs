//! `dup` / `dup2` / `dup3` host cells
//! (fs/file.c:1427, 1466, 1485).

use fs_core::dup::*;
use fs_core::fcntl::O_CLOEXEC;
use fs_core::fdtable::FdTable;

fn setup() -> (FdTable, usize) {
    let mut fds = FdTable::default();
    fds.install(0, 7, false).unwrap();
    fds.install(1, 9, false).unwrap();
    (fds, 0)
}

#[test]
fn dup_lowest_free() {
    let (mut fds, old) = setup();
    // Lowest free fd (2) is taken, same file.
    assert_eq!(dup_fd(&mut fds, old), Ok(2));
    assert_eq!(fds.get(2).unwrap().file, 7);
    assert!(!fds.get(2).unwrap().cloexec);
    // Missing source: -EBADF.
    assert_eq!(dup_fd(&mut fds, 42), Err(-9));
}

#[test]
fn dup3_gates_and_replace() {
    let (mut fds, old) = setup();
    // Bad flag: -EINVAL.
    assert_eq!(ksys_dup3(&mut fds, old, 5, 0x100), Err(-22));
    // Same fd: -EINVAL.
    assert_eq!(ksys_dup3(&mut fds, old, old, 0), Err(-22));
    // newfd >= nofile: -EBADF.
    assert_eq!(ksys_dup3(&mut fds, old, 64, 0), Err(-9));
    // Missing source: -EBADF.
    assert_eq!(ksys_dup3(&mut fds, 42, 5, 0), Err(-9));
    // Replace fd 1 (file 9) with file 7, cloexec set.
    assert_eq!(ksys_dup3(&mut fds, old, 1, O_CLOEXEC), Ok(1));
    assert_eq!(fds.get(1).unwrap().file, 7);
    assert!(fds.get(1).unwrap().cloexec);
}

#[test]
fn dup2_corner() {
    let (mut fds, old) = setup();
    // newfd == oldfd: returns oldfd when it exists.
    assert_eq!(dup2(&mut fds, old, old), Ok(0));
    assert_eq!(dup2(&mut fds, 42, 42), Err(-9));
    // Otherwise dup3 with flags 0: cloexec cleared.
    assert_eq!(dup2(&mut fds, old, 1), Ok(1));
    assert_eq!(fds.get(1).unwrap().file, 7);
    assert!(!fds.get(1).unwrap().cloexec);
}
