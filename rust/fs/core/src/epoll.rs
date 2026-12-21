//! `do_epoll_create()` (fs/eventpoll.c:2509) over
//! the fs-core tables. The `struct eventpoll`
//! registry is a placeholder for the watch-list
//! state; add/remove/wait semantics are recorded
//! absences (creation only).

use super::dentry::DentryTable;
use super::fcntl::O_CLOEXEC;
use super::fdtable::FdTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::{FileTable, O_RDWR};
use super::{
    EINVAL, ENFILE, ENOMEM, FMODE_CAN_READ, FMODE_CAN_WRITE, FMODE_READ, FMODE_WRITE, NIL, S_IFCHR,
};

/// `EPOLL_CLOEXEC` (uapi/linux/eventpoll.h).
pub const EPOLL_CLOEXEC: u32 = O_CLOEXEC;

/// The `eventpoll_fops` operations index (the
/// `is_file_epoll` identity check).
pub const EPOLL_FOPS: u32 = 2;

/// `struct epitem` watch entry: the watched file
/// and the requested event mask / data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    pub file: usize,
    pub events: u32,
    pub data: u64,
    pub allocated: bool,
}

/// `struct eventpoll` value model.
#[derive(Clone, Debug)]
pub struct Eventpoll {
    pub allocated: bool,
    /// The interest list (the `epitems` RB tree
    /// in table form).
    pub watches: [Option<Watch>; 16],
}

impl Default for Eventpoll {
    fn default() -> Self {
        Eventpoll {
            allocated: false,
            watches: core::array::from_fn(|_| None),
        }
    }
}

/// The eventpoll registry.
#[derive(Clone, Debug)]
pub struct EpollTable {
    pub eps: [Option<Eventpoll>; 64],
}

impl Default for EpollTable {
    fn default() -> Self {
        EpollTable {
            eps: core::array::from_fn(|_| None),
        }
    }
}

impl EpollTable {
    /// `ep_alloc()` (fs/eventpoll.c).
    pub fn alloc(&mut self) -> Result<usize, i32> {
        for (i, slot) in self.eps.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(Eventpoll {
                    allocated: true,
                    ..Default::default()
                });
                return Ok(i);
            }
        }
        Err(-ENOMEM)
    }
}

/// `do_epoll_create()` (fs/eventpoll.c:2509): only
/// `EPOLL_CLOEXEC` may be set; an `O_RDWR` file
/// over an anon inode.
#[allow(clippy::too_many_arguments)] // the pinned do_epoll_create context
pub fn do_epoll_create(
    fds: &mut FdTable,
    dentries: &mut DentryTable,
    inodes: &mut InodeTable,
    files: &mut FileTable,
    eps: &mut EpollTable,
    flags: u32,
) -> Result<usize, i32> {
    if flags & !EPOLL_CLOEXEC != 0 {
        return Err(-EINVAL);
    }
    let ep = eps.alloc()?;
    let ino = inodes.new_inode(0).map_err(|_| -ENFILE)?;
    {
        let o = inodes.get_mut(ino).unwrap();
        o.i_mode = S_IFCHR | 0o600;
        o.i_private = ep as u64;
    }
    let d = dentries.d_alloc(NIL, b"[eventpoll]").map_err(|_| -ENFILE)?;
    dentries.d_instantiate(d, ino);
    let file_flags = O_RDWR | (flags & O_CLOEXEC);
    let f = files.alloc_empty_file(file_flags)?;
    {
        let f = files.get_mut(f).unwrap();
        f.f_path = Path {
            mnt: NIL,
            dentry: d,
        };
        f.f_mode = FMODE_READ | FMODE_WRITE | FMODE_CAN_READ | FMODE_CAN_WRITE;
        f.f_op = EPOLL_FOPS;
        f.can_poll = true;
    }
    let fd = fds.alloc_fd(0)?;
    fds.install(fd, f, flags & O_CLOEXEC != 0)?;
    Ok(fd)
}

/// `epoll_create()` (fs/eventpoll.c:2545): the
/// legacy size argument must be positive, then
/// `do_epoll_create(0)`.
#[allow(clippy::too_many_arguments)] // the pinned epoll_create context
pub fn epoll_create(
    fds: &mut FdTable,
    dentries: &mut DentryTable,
    inodes: &mut InodeTable,
    files: &mut FileTable,
    eps: &mut EpollTable,
    size: i32,
) -> Result<usize, i32> {
    if size <= 0 {
        return Err(-EINVAL);
    }
    do_epoll_create(fds, dentries, inodes, files, eps, 0)
}
