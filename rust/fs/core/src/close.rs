//! `close()` (fs/open.c:1546) and `close_fd()`
//! (fs/file.c:733) over the `FdTable`. The
//! `f_op->flush` handler is a caller seam; the
//! `ERESTART*` → `-EINTR` mapping follows the
//! pinned syscall wrapper.

use super::fdtable::FdTable;
use super::{EBADF, EINTR};

/// `ERESTARTSYS` / `ERESTARTNOINTR` /
/// `ERESTART_RESTARTBLOCK` (uapi/asm-generic/errno.h).
pub const ERESTARTSYS: i32 = 512;
pub const ERESTARTNOINTR: i32 = 513;
pub const ERESTART_RESTARTBLOCK: i32 = 516;

/// `close_fd()` (fs/file.c:733): clear the slot
/// and flush the file; a missing or merely
/// reserved fd is `-EBADF`.
pub fn close_fd(fds: &mut FdTable, fd: usize, flush: Option<&mut dyn FnMut() -> i32>) -> i32 {
    if !fds.is_installed(fd) {
        return -EBADF;
    }
    fds.fds[fd] = None;
    let ret = match flush {
        Some(f) => f(),
        None => 0,
    };
    if ret == ERESTARTSYS || ret == ERESTARTNOINTR || ret == ERESTART_RESTARTBLOCK {
        -EINTR
    } else {
        ret
    }
}

/// The `close` syscall (fs/open.c:1546) is
/// `close_fd` on the current fd table.
pub fn sys_close(fds: &mut FdTable, fd: usize, flush: Option<&mut dyn FnMut() -> i32>) -> i32 {
    close_fd(fds, fd, flush)
}
