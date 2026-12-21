//! `vfs_poll` / `do_pollfd` host cells
//! (include/linux/poll.h:78; fs/select.c:860).

use fs_core::fdtable::FdTable;
use fs_core::open::FileTable;
use fs_core::poll::*;

#[test]
fn vfs_poll_default_and_handler() {
    let mut files = FileTable::default();
    let f = files.alloc_empty_file(0).unwrap();
    assert_eq!(vfs_poll(&files, f, None), DEFAULT_POLLMASK);
    assert_eq!(
        vfs_poll(&files, f, Some(&mut |_| POLLIN | POLLOUT)),
        POLLIN | POLLOUT
    );
    // Unknown file: NVAL.
    assert_eq!(vfs_poll(&files, 999, None), EPOLLNVAL);
}

#[test]
fn do_pollfd_filtering() {
    let mut fds = FdTable::default();
    let mut files = FileTable::default();
    let f = files.alloc_empty_file(0).unwrap();
    fds.install(0, f, false).unwrap();
    // Handler returns IN|OUT|ERR; filter is IN only
    // (plus ERR/HUP forced in): IN|ERR survive.
    let (revents, busy) = do_pollfd(
        &fds,
        &files,
        0,
        POLLIN as u16,
        0,
        Some(&mut |_| POLLIN | POLLOUT | POLLERR),
    );
    assert_eq!(revents, (POLLIN | POLLERR) as u16);
    assert!(!busy);
    // Negative fd: 0.
    assert_eq!(
        do_pollfd(&fds, &files, -1, POLLIN as u16, 0, None),
        (0, false)
    );
    // Unknown fd: POLLNVAL.
    assert_eq!(
        do_pollfd(&fds, &files, 42, POLLIN as u16, 0, None),
        (POLLNVAL as u16, false)
    );
    // No handler: DEFAULT_POLLMASK filtered by IN.
    assert_eq!(
        do_pollfd(&fds, &files, 0, POLLIN as u16, 0, None),
        (POLLIN as u16, false)
    );
    // Busy flag reported when the handler sets it.
    let (revents, busy) = do_pollfd(
        &fds,
        &files,
        0,
        (POLLIN | POLL_BUSY_LOOP) as u16,
        POLL_BUSY_LOOP,
        Some(&mut |_| POLLIN | POLL_BUSY_LOOP),
    );
    assert_eq!(revents, POLLIN as u16); // BUSY_LOOP is outside the union mask
    assert!(busy);
}

#[test]
fn mangle_demangle_identity() {
    assert_eq!(
        mangle_poll(POLLIN | POLLRDNORM | 0x4000),
        (POLLIN | POLLRDNORM) as u16
    );
    assert_eq!(demangle_poll((POLLIN | POLLERR) as u16), POLLIN | POLLERR);
}
