//! `close_range` (fs/file.c:818) over the
//! `FdTable`. `CLOSE_RANGE_UNSHARE`'s table
//! duplication (shared `files_struct`) is a
//! recorded absence — the model has a single
//! table, so the range operation applies
//! directly. `filp_close` on cleared entries is
//! the same recorded absence as in `dup`.

use super::fdtable::FdTable;
use super::EINVAL;

/// `CLOSE_RANGE_UNSHARE` / `CLOSE_RANGE_CLOEXEC`
/// (uapi/linux/close_range.h).
pub const CLOSE_RANGE_UNSHARE: u32 = 1 << 1;
pub const CLOSE_RANGE_CLOEXEC: u32 = 1 << 2;

/// `__range_cloexec()` (fs/file.c:761): set the
/// close-on-exec flag on every allocated fd in
/// `[fd, max_fd]`.
pub fn range_cloexec(fds: &mut FdTable, fd: usize, max_fd: usize) {
    for i in fd..=max_fd.min(fds.fds.len().saturating_sub(1)) {
        if let Some(e) = fds.get_mut(i) {
            e.cloexec = true;
        }
    }
}

/// `__range_close()` (fs/file.c:775): clear every
/// allocated fd in `[fd, max_fd]`.
pub fn range_close(fds: &mut FdTable, fd: usize, max_fd: usize) {
    for i in fd..=max_fd.min(fds.fds.len().saturating_sub(1)) {
        fds.fds[i] = None;
    }
}

/// `close_range` (fs/file.c:818): flag mask and
/// `fd > max_fd` are `-EINVAL`; then the cloexec
/// or close range operation.
pub fn close_range(fds: &mut FdTable, fd: usize, max_fd: usize, flags: u32) -> i32 {
    if flags & !(CLOSE_RANGE_UNSHARE | CLOSE_RANGE_CLOEXEC) != 0 {
        return -EINVAL;
    }
    if fd > max_fd {
        return -EINVAL;
    }
    if flags & CLOSE_RANGE_CLOEXEC != 0 {
        range_cloexec(fds, fd, max_fd);
    } else {
        range_close(fds, fd, max_fd);
    }
    0
}
