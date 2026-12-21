//! `__do_pipe_flags()` / `do_pipe_flags()` /
//! `do_pipe2()` (fs/pipe.c:1065, 1100, 1115) and
//! `create_pipe_files()` (fs/pipe.c:1009) on the
//! fs-core tables. Both ends share one FIFO
//! inode (the `pipe_inode_info` readers/writers
//! bookkeeping is a recorded absence); the
//! `O_NOTIFICATION_PIPE` watch-queue init is a
//! recorded absence as well.

use super::dentry::DentryTable;
use super::fcntl::O_CLOEXEC;
use super::fdtable::FdTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::{FileTable, O_DIRECT, O_EXCL, O_NONBLOCK, O_RDONLY, O_WRONLY};
use super::{
    EINVAL, ENFILE, FMODE_CAN_READ, FMODE_CAN_WRITE, FMODE_NONOTIFY_PERM, FMODE_NOWAIT, FMODE_READ,
    FMODE_WRITE, NIL, S_IFIFO,
};

/// `O_NOTIFICATION_PIPE` (uapi/linux/watch_queue.h):
/// aliases `O_EXCL` as a pipe2 flag.
pub const O_NOTIFICATION_PIPE: u32 = O_EXCL;

/// `create_pipe_files()` (fs/pipe.c:1009): one
/// shared FIFO inode, a write end (`O_WRONLY`)
/// and a read end (`O_RDONLY`), both carrying
/// `O_NONBLOCK` / `O_DIRECT` from `flags` and
/// `FMODE_NOWAIT` / `FMODE_NONOTIFY_PERM`.
fn create_pipe_files(
    dentries: &mut DentryTable,
    inodes: &mut InodeTable,
    files: &mut FileTable,
    flags: u32,
) -> Result<(usize, usize), i32> {
    let ino = inodes.new_inode(0).map_err(|_| -ENFILE)?;
    {
        let o = inodes.get_mut(ino).unwrap();
        o.i_mode = S_IFIFO | 0o600;
    }
    let d = dentries.d_alloc(NIL, b"").map_err(|_| -ENFILE)?;
    dentries.d_instantiate(d, ino);
    let path = Path {
        mnt: NIL,
        dentry: d,
    };
    let write_flags = O_WRONLY | (flags & (O_NONBLOCK | O_DIRECT));
    let read_flags = O_RDONLY | (flags & O_NONBLOCK);
    let w = files.alloc_empty_file(write_flags)?;
    {
        let f = files.get_mut(w).unwrap();
        f.f_path = path;
        f.f_mode = FMODE_WRITE | FMODE_CAN_WRITE | FMODE_NOWAIT | FMODE_NONOTIFY_PERM;
    }
    let r = files.alloc_empty_file(read_flags)?;
    {
        let f = files.get_mut(r).unwrap();
        f.f_path = path;
        f.f_mode = FMODE_READ | FMODE_CAN_READ | FMODE_NOWAIT | FMODE_NONOTIFY_PERM;
    }
    Ok((r, w))
}

/// `__do_pipe_flags()` (fs/pipe.c:1065): the flag
/// mask, the pipe files, then two `alloc_fd`s.
/// Returns `(read_fd, write_fd)`.
pub fn do_pipe_flags(
    fds: &mut FdTable,
    dentries: &mut DentryTable,
    inodes: &mut InodeTable,
    files: &mut FileTable,
    flags: u32,
) -> Result<[usize; 2], i32> {
    if flags & !(O_CLOEXEC | O_NONBLOCK | O_DIRECT | O_NOTIFICATION_PIPE) != 0 {
        return Err(-EINVAL);
    }
    let (read_file, write_file) = create_pipe_files(dentries, inodes, files, flags)?;
    let fdr = fds.alloc_fd(0)?;
    let fdw = match fds.alloc_fd(0) {
        Ok(fd) => fd,
        Err(e) => {
            // `err_fdr`: the read fd is released.
            fds.fds[fdr] = None;
            return Err(e);
        }
    };
    let cloexec = flags & O_CLOEXEC != 0;
    fds.install(fdr, read_file, cloexec)?;
    fds.install(fdw, write_file, cloexec)?;
    Ok([fdr, fdw])
}
