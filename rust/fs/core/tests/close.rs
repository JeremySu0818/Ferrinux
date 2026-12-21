//! `close_fd` / `sys_close` host cells
//! (fs/file.c:733, fs/open.c:1546).

use fs_core::close::*;
use fs_core::fdtable::FdTable;

#[test]
fn close_clears_and_flushes() {
    let mut fds = FdTable::default();
    fds.install(3, 7, false).unwrap();
    let mut flushed = 0;
    assert_eq!(
        sys_close(
            &mut fds,
            3,
            Some(&mut || {
                flushed += 1;
                0
            })
        ),
        0
    );
    assert_eq!(flushed, 1);
    assert!(fds.get(3).is_none());
    // Closing again: -EBADF.
    assert_eq!(sys_close(&mut fds, 3, None), -9);
    // Never-opened fd: -EBADF.
    assert_eq!(sys_close(&mut fds, 9, None), -9);
}

#[test]
fn close_flush_error_mapping() {
    let mut fds = FdTable::default();
    fds.install(0, 7, false).unwrap();
    // ERESTART* maps to -EINTR.
    assert_eq!(sys_close(&mut fds, 0, Some(&mut || ERESTARTSYS)), -4);
    fds.install(1, 8, false).unwrap();
    assert_eq!(
        sys_close(&mut fds, 1, Some(&mut || ERESTART_RESTARTBLOCK)),
        -4
    );
    // Other flush errors pass through.
    fds.install(2, 9, false).unwrap();
    assert_eq!(sys_close(&mut fds, 2, Some(&mut || -5)), -5);
    // A reserved (uninstalled) fd: -EBADF.
    let fd = fds.alloc_fd(0).unwrap();
    assert_eq!(sys_close(&mut fds, fd, None), -9);
}
