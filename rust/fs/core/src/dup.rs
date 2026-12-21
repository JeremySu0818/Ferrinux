//! `dup()` / `dup2()` / `dup3()` (fs/file.c:1485,
//! 1466, 1427) and `do_dup2()` (fs/file.c:1296)
//! over the `FdTable`. The replaced file's
//! `filp_close` and the file refcount dance are
//! recorded absences; `expand_files` growth is
//! bounded by the fixed table capacity.

use super::fcntl::O_CLOEXEC;
use super::fdtable::FdTable;
use super::{EBADF, EINVAL};

/// `dup()` (fs/file.c:1485): the lowest free fd
/// for the same file.
pub fn dup_fd(fds: &mut FdTable, oldfd: usize) -> Result<usize, i32> {
    if !fds.is_installed(oldfd) {
        return Err(-EBADF);
    }
    let Some(entry) = fds.get(oldfd) else {
        return Err(-EBADF);
    };
    let file = entry.file;
    let fd = fds.alloc_fd(0)?;
    fds.install(fd, file, false)
}

/// `do_dup2()` (fs/file.c:1296): install `file` at
/// `fd`, replacing any previous entry, with the
/// close-on-exec flag from `flags`.
pub fn do_dup2(fds: &mut FdTable, file: usize, fd: usize, flags: u32) -> Result<usize, i32> {
    if fds
        .get(fd)
        .is_some_and(|e| e.allocated && e.file == super::NIL)
    {
        return Err(-super::EBUSY);
    }
    fds.install_replace(fd, file, flags & O_CLOEXEC != 0)
}

/// `ksys_dup3()` (fs/file.c:1427): only `O_CLOEXEC`
/// may be set, `oldfd == newfd` is `-EINVAL`,
/// `newfd >= RLIMIT_NOFILE` and a missing source
/// are `-EBADF`.
pub fn ksys_dup3(fds: &mut FdTable, oldfd: usize, newfd: usize, flags: u32) -> Result<usize, i32> {
    if flags & !O_CLOEXEC != 0 {
        return Err(-EINVAL);
    }
    if oldfd == newfd {
        return Err(-EINVAL);
    }
    if newfd >= fds.nofile as usize || !fds.is_installed(oldfd) {
        return Err(-EBADF);
    }
    let Some(entry) = fds.get(oldfd) else {
        return Err(-EBADF);
    };
    let file = entry.file;
    do_dup2(fds, file, newfd, flags)
}

/// `dup2()` (fs/file.c:1466): the `newfd == oldfd`
/// corner case returns `oldfd` when the fd exists.
pub fn dup2(fds: &mut FdTable, oldfd: usize, newfd: usize) -> Result<usize, i32> {
    if newfd == oldfd {
        if fds.is_installed(oldfd) {
            return Ok(oldfd);
        }
        return Err(-EBADF);
    }
    ksys_dup3(fds, oldfd, newfd, 0)
}
