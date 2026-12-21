//! `do_fcntl()` (fs/fcntl.c:447) and `setfl()`
//! (fs/fcntl.c:39) on the fs-core tables. The
//! fd/file-flag cases are implemented here; the
//! lock, lease, owner, pipe, memfd, rw-hint and
//! delegation helpers are caller seams bundled in
//! `FcntlHelpers` (missing seam → `-EINVAL`, the
//! `do_fcntl` default). User-memory `flock` /
//! `delegation` copies are the arch layer's.

use super::dentry::DentryTable;
use super::fdtable::FdTable;
use super::inode::InodeTable;
use super::open::{FileTable, O_APPEND, O_DIRECT, O_NOATIME, O_NONBLOCK};
use super::permission::{inode_owner_or_capable, Cred};
use super::{EBADF, EINVAL, EPERM, FMODE_CAN_ODIRECT, FMODE_CREATED, NIL};

/// `F_*` commands (uapi/asm-generic/fcntl.h,
/// uapi/linux/fcntl.h).
pub const F_DUPFD: u32 = 0;
pub const F_GETFD: u32 = 1;
pub const F_SETFD: u32 = 2;
pub const F_GETFL: u32 = 3;
pub const F_SETFL: u32 = 4;
pub const F_GETLK: u32 = 5;
pub const F_SETLK: u32 = 6;
pub const F_SETLKW: u32 = 7;
pub const F_SETOWN: u32 = 8;
pub const F_GETOWN: u32 = 9;
pub const F_SETSIG: u32 = 10;
pub const F_GETSIG: u32 = 11;
pub const F_GETOWN_EX: u32 = 15;
pub const F_SETOWN_EX: u32 = 16;
pub const F_GETOWNER_UIDS: u32 = 17;
pub const F_OFD_GETLK: u32 = 36;
pub const F_OFD_SETLK: u32 = 37;
pub const F_OFD_SETLKW: u32 = 38;
pub const F_LINUX_SPECIFIC_BASE: u32 = 1024;
pub const F_SETLEASE: u32 = F_LINUX_SPECIFIC_BASE;
pub const F_GETLEASE: u32 = F_LINUX_SPECIFIC_BASE + 1;
pub const F_NOTIFY: u32 = F_LINUX_SPECIFIC_BASE + 2;
pub const F_DUPFD_QUERY: u32 = F_LINUX_SPECIFIC_BASE + 3;
pub const F_CREATED_QUERY: u32 = F_LINUX_SPECIFIC_BASE + 4;
pub const F_DUPFD_CLOEXEC: u32 = F_LINUX_SPECIFIC_BASE + 6;
pub const F_SETPIPE_SZ: u32 = F_LINUX_SPECIFIC_BASE + 7;
pub const F_GETPIPE_SZ: u32 = F_LINUX_SPECIFIC_BASE + 8;
pub const F_ADD_SEALS: u32 = F_LINUX_SPECIFIC_BASE + 9;
pub const F_GET_SEALS: u32 = F_LINUX_SPECIFIC_BASE + 10;
pub const F_GET_RW_HINT: u32 = F_LINUX_SPECIFIC_BASE + 11;
pub const F_SET_RW_HINT: u32 = F_LINUX_SPECIFIC_BASE + 12;
pub const F_GETDELEG: u32 = F_LINUX_SPECIFIC_BASE + 15;
pub const F_SETDELEG: u32 = F_LINUX_SPECIFIC_BASE + 16;
/// `FD_CLOEXEC` (uapi/asm-generic/fcntl.h).
pub const FD_CLOEXEC: u32 = 1;
/// `FASYNC` / `O_ASYNC` (uapi/asm-generic/fcntl.h).
pub const FASYNC: u32 = 1 << 13;
/// `O_NDELAY` is `O_NONBLOCK` on this baseline.
pub const O_NDELAY: u32 = O_NONBLOCK;
/// `SETFL_MASK` (fs/fcntl.c:37).
pub const SETFL_MASK: u32 = O_APPEND | O_NONBLOCK | O_NDELAY | O_DIRECT | O_NOATIME;
/// `O_CLOEXEC` (uapi/asm-generic/fcntl.h).
pub const O_CLOEXEC: u32 = 1 << 19;

/// The helper seams behind `do_fcntl`. Each takes
/// `(cmd, arg)`; missing seams report `-EINVAL`.
pub struct FcntlHelpers<'a> {
    pub getlk: Option<&'a mut dyn FnMut(u32, u64) -> i32>,
    pub setlk: Option<&'a mut dyn FnMut(u32, u64) -> i32>,
    pub getown: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub setown: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub getown_ex: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub setown_ex: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub getowner_uids: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub getsig: Option<&'a mut dyn FnMut() -> i32>,
    pub setsig: Option<&'a mut dyn FnMut(i64) -> i32>,
    pub getlease: Option<&'a mut dyn FnMut() -> i32>,
    pub setlease: Option<&'a mut dyn FnMut(i64) -> i32>,
    pub notify: Option<&'a mut dyn FnMut(i64) -> i32>,
    pub pipe: Option<&'a mut dyn FnMut(u32, i64) -> i32>,
    pub memfd: Option<&'a mut dyn FnMut(u32, i64) -> i32>,
    pub get_rw_hint: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub set_rw_hint: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub getdeleg: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub setdeleg: Option<&'a mut dyn FnMut(u64) -> i32>,
    /// `f_op->check_flags`.
    pub check_flags: Option<&'a mut dyn FnMut(u32) -> i32>,
    /// `f_op->fasync`.
    pub fasync: Option<&'a mut dyn FnMut(bool) -> i32>,
}

fn run_arg(seam: &mut Option<&mut dyn FnMut(u64) -> i32>, arg: u64) -> i32 {
    match seam {
        Some(f) => f(arg),
        None => -EINVAL,
    }
}

fn run_cmd_arg(seam: &mut Option<&mut dyn FnMut(u32, u64) -> i32>, cmd: u32, arg: u64) -> i32 {
    match seam {
        Some(f) => f(cmd, arg),
        None => -EINVAL,
    }
}

fn run_plain(seam: &mut Option<&mut dyn FnMut() -> i32>) -> i32 {
    match seam {
        Some(f) => f(),
        None => -EINVAL,
    }
}

fn run_i64(seam: &mut Option<&mut dyn FnMut(i64) -> i32>, arg: i64) -> i32 {
    match seam {
        Some(f) => f(arg),
        None => -EINVAL,
    }
}

fn run_cmd_i64(seam: &mut Option<&mut dyn FnMut(u32, i64) -> i32>, cmd: u32, arg: u64) -> i32 {
    match seam {
        Some(f) => f(cmd, arg as i64),
        None => -EINVAL,
    }
}

/// `setfl()` (fs/fcntl.c:39): the append-only and
/// `O_NOATIME` ownership gates, the non-FIFO
/// `O_DIRECT` gate, the `check_flags` / `fasync`
/// seams, then the `SETFL_MASK` assignment.
#[allow(clippy::too_many_arguments)] // the pinned setfl context
pub fn setfl(
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &InodeTable,
    files: &mut FileTable,
    file: usize,
    arg: u32,
    ops: &mut FcntlHelpers<'_>,
) -> i32 {
    let Some(f) = files.get(file) else {
        return -EBADF;
    };
    let Some(dentry) = dentries.get(f.f_path.dentry) else {
        return -EBADF;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -EBADF;
    };
    let inode = *inode;
    if (arg ^ f.f_flags) & O_APPEND != 0 && inode.is_append() {
        return -EPERM;
    }
    if arg & O_NOATIME != 0 && f.f_flags & O_NOATIME == 0 && !inode_owner_or_capable(cred, &inode) {
        return -EPERM;
    }
    let mut arg = arg;
    if arg & O_NDELAY != 0 {
        arg |= O_NONBLOCK;
    }
    if !(inode.i_mode & super::S_IFMT == super::S_IFIFO)
        && arg & O_DIRECT != 0
        && f.f_mode & FMODE_CAN_ODIRECT == 0
    {
        return -EINVAL;
    }
    if let Some(check) = &mut ops.check_flags {
        let err = check(arg);
        if err != 0 {
            return err;
        }
    }
    if (arg ^ f.f_flags) & FASYNC != 0 {
        if let Some(fasync) = &mut ops.fasync {
            let err = fasync(arg & FASYNC != 0);
            if err < 0 {
                return err;
            }
        }
    }
    if let Some(f) = files.get_mut(file) {
        f.f_flags = (arg & SETFL_MASK) | (f.f_flags & !SETFL_MASK);
    }
    0
}

/// `f_dupfd()` (fs/file.c:1500): allocate the
/// lowest free fd at or above `from` and install
/// the same file handle there.
pub fn f_dupfd(fds: &mut FdTable, file: usize, from: u32, cloexec: bool) -> Result<usize, i32> {
    if from >= fds.nofile {
        return Err(-EINVAL);
    }
    let fd = fds.alloc_fd(from)?;
    fds.install(fd, file, cloexec)
}

/// `do_fcntl()` (fs/fcntl.c:447).
#[allow(clippy::too_many_arguments)] // the pinned do_fcntl context
pub fn do_fcntl(
    fds: &mut FdTable,
    files: &mut FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    cred: &Cred,
    fd: usize,
    cmd: u32,
    arg: u64,
    ops: &mut FcntlHelpers<'_>,
) -> i32 {
    let Some(entry) = fds.get(fd) else {
        return -EBADF;
    };
    let file = entry.file;
    if files.get(file).is_none() {
        return -EBADF;
    }
    match cmd {
        F_CREATED_QUERY => {
            if files
                .get(file)
                .is_some_and(|f| f.f_mode & FMODE_CREATED != 0)
            {
                1
            } else {
                0
            }
        }
        F_DUPFD => f_dupfd(fds, file, arg as u32, false)
            .map(|fd| fd as i32)
            .unwrap_or_else(|e| e),
        F_DUPFD_CLOEXEC => f_dupfd(fds, file, arg as u32, true)
            .map(|fd| fd as i32)
            .unwrap_or_else(|e| e),
        F_DUPFD_QUERY => match fds.get(arg as usize) {
            Some(e) if e.file != NIL && e.file == file => 1,
            Some(e) if e.file != NIL => 0,
            _ => -EBADF,
        },
        F_GETFD => {
            if entry.cloexec {
                FD_CLOEXEC as i32
            } else {
                0
            }
        }
        F_SETFD => {
            fds.set_close_on_exec(fd, arg & FD_CLOEXEC as u64 != 0);
            0
        }
        F_GETFL => files.get(file).map(|f| f.f_flags as i32).unwrap_or(-EBADF),
        F_SETFL => setfl(cred, dentries, inodes, files, file, arg as u32, ops),
        F_GETLK | F_OFD_GETLK => run_cmd_arg(&mut ops.getlk, cmd, arg),
        F_SETLK | F_SETLKW | F_OFD_SETLK | F_OFD_SETLKW => run_cmd_arg(&mut ops.setlk, cmd, arg),
        F_GETOWN => run_arg(&mut ops.getown, arg),
        F_SETOWN => run_arg(&mut ops.setown, arg),
        F_GETOWN_EX => run_arg(&mut ops.getown_ex, arg),
        F_SETOWN_EX => run_arg(&mut ops.setown_ex, arg),
        F_GETOWNER_UIDS => run_arg(&mut ops.getowner_uids, arg),
        F_GETSIG => run_plain(&mut ops.getsig),
        F_SETSIG => run_i64(&mut ops.setsig, arg as i64),
        F_GETLEASE => run_plain(&mut ops.getlease),
        F_SETLEASE => run_i64(&mut ops.setlease, arg as i64),
        F_NOTIFY => run_i64(&mut ops.notify, arg as i64),
        F_SETPIPE_SZ | F_GETPIPE_SZ => run_cmd_i64(&mut ops.pipe, cmd, arg),
        F_ADD_SEALS | F_GET_SEALS => run_cmd_i64(&mut ops.memfd, cmd, arg),
        F_GET_RW_HINT => run_arg(&mut ops.get_rw_hint, arg),
        F_SET_RW_HINT => run_arg(&mut ops.set_rw_hint, arg),
        F_GETDELEG => run_arg(&mut ops.getdeleg, arg),
        F_SETDELEG => run_arg(&mut ops.setdeleg, arg),
        _ => -EINVAL,
    }
}
