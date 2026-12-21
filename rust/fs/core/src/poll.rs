//! `vfs_poll()` (include/linux/poll.h:78) and
//! `do_pollfd()` (fs/select.c:860) on the fs-core
//! tables. The `f_op->poll` handler is a caller
//! seam receiving the poll-table key; the wait
//! queue machinery is a recorded absence.

use super::fdtable::FdTable;
use super::open::FileTable;
use super::NIL;

/// `POLL*` / `EPOLL*` bits (uapi/asm-generic/poll.h,
/// uapi/linux/eventpoll.h — the bit positions
/// coincide, so `mangle_poll` / `demangle_poll`
/// are identity maps on the union mask).
pub const POLLIN: u32 = 0x0001;
pub const POLLPRI: u32 = 0x0002;
pub const POLLOUT: u32 = 0x0004;
pub const POLLERR: u32 = 0x0008;
pub const POLLHUP: u32 = 0x0010;
pub const POLLNVAL: u32 = 0x0020;
pub const POLLRDNORM: u32 = 0x0040;
pub const POLLRDBAND: u32 = 0x0080;
pub const POLLWRNORM: u32 = 0x0100;
pub const POLLWRBAND: u32 = 0x0200;
pub const POLLMSG: u32 = 0x0400;
pub const POLLRDHUP: u32 = 0x2000;
/// `EPOLL*` aliases (same bit positions).
pub const EPOLLIN: u32 = POLLIN;
pub const EPOLLPRI: u32 = POLLPRI;
pub const EPOLLOUT: u32 = POLLOUT;
pub const EPOLLERR: u32 = POLLERR;
pub const EPOLLHUP: u32 = POLLHUP;
pub const EPOLLNVAL: u32 = POLLNVAL;
pub const EPOLLRDNORM: u32 = POLLRDNORM;
pub const EPOLLRDBAND: u32 = POLLRDBAND;
pub const EPOLLWRNORM: u32 = POLLWRNORM;
pub const EPOLLWRBAND: u32 = POLLWRBAND;
pub const EPOLLMSG: u32 = POLLMSG;
pub const EPOLLRDHUP: u32 = POLLRDHUP;
/// `POLL_BUSY_LOOP` (uapi/asm-generic/poll.h).
pub const POLL_BUSY_LOOP: u32 = 0x8000;
/// `DEFAULT_POLLMASK` (include/linux/poll.h).
pub const DEFAULT_POLLMASK: u32 = EPOLLIN | EPOLLOUT | EPOLLRDNORM | EPOLLWRNORM;
/// The union mask walked by `mangle_poll` /
/// `demangle_poll` (include/linux/poll.h).
pub const POLL_UNION_MASK: u32 = EPOLLIN
    | EPOLLPRI
    | EPOLLOUT
    | EPOLLERR
    | EPOLLNVAL
    | EPOLLRDNORM
    | EPOLLRDBAND
    | EPOLLWRNORM
    | EPOLLWRBAND
    | EPOLLHUP
    | EPOLLRDHUP
    | EPOLLMSG;

/// `mangle_poll()` (include/linux/poll.h): the
/// `__MAP` scaling is the identity for the
/// coincident bit positions.
pub fn mangle_poll(val: u32) -> u16 {
    (val & POLL_UNION_MASK) as u16
}

/// `demangle_poll()` (include/linux/poll.h):
/// identity on the union mask.
pub fn demangle_poll(val: u16) -> u32 {
    (val as u32) & POLL_UNION_MASK
}

/// `vfs_poll()` (include/linux/poll.h:78): no
/// `f_op->poll` handler is `DEFAULT_POLLMASK`.
pub fn vfs_poll(files: &FileTable, file: usize, poll: Option<&mut dyn FnMut(u32) -> u32>) -> u32 {
    if files.get(file).is_none() {
        return EPOLLNVAL;
    }
    match poll {
        Some(f) => f(0),
        None => DEFAULT_POLLMASK,
    }
}

/// `do_pollfd()` (fs/select.c:860): negative fd
/// → 0, empty fd → `EPOLLNVAL`, else the handler
/// mask filtered by the requested events plus
/// `EPOLLERR` / `EPOLLHUP`.
pub fn do_pollfd(
    fds: &FdTable,
    files: &FileTable,
    fd: i32,
    events: u16,
    busy_flag: u32,
    poll: Option<&mut dyn FnMut(u32) -> u32>,
) -> (u16, bool) {
    if fd < 0 {
        return (0, false);
    }
    let Some(entry) = fds.get(fd as usize) else {
        return (EPOLLNVAL as u16, false);
    };
    if entry.file == NIL || files.get(entry.file).is_none() {
        return (EPOLLNVAL as u16, false);
    }
    let filter = demangle_poll(events) | EPOLLERR | EPOLLHUP;
    let key = filter | busy_flag;
    let mask = match poll {
        Some(f) => f(key),
        None => DEFAULT_POLLMASK,
    };
    let busy = mask & busy_flag != 0;
    (mangle_poll(mask & filter), busy)
}
