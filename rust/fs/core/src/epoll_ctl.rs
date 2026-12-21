//! `do_epoll_ctl()` (fs/eventpoll.c:2741) and
//! `do_epoll_ctl_file()` (fs/eventpoll.c:2654).
//! The watch-list lives on the `Eventpoll`
//! registry (the file's `i_private` tags the
//! epoll). `ep_ctl_lock` nesting / deadlock
//! checks and `ep_insert`'s poll registration
//! are recorded absences.

use super::dentry::DentryTable;
use super::epoll::{EpollTable, Watch, EPOLL_FOPS};
use super::fdtable::FdTable;
use super::inode::InodeTable;
use super::open::FileTable;
use super::poll::{EPOLLERR, EPOLLHUP, EPOLLIN, EPOLLOUT};
use super::{EBADF, EEXIST, EINVAL, ENOENT, ENOMEM, EPERM, NIL};

/// `EPOLL_CTL_*` (uapi/linux/eventpoll.h).
pub const EPOLL_CTL_ADD: i32 = 1;
pub const EPOLL_CTL_MOD: i32 = 2;
pub const EPOLL_CTL_DEL: i32 = 3;
/// `EPOLLEXCLUSIVE` / `EPOLLET` / `EPOLLONESHOT`
/// / `EPOLLWAKEUP` (uapi/linux/eventpoll.h).
pub const EPOLLEXCLUSIVE: u32 = 1 << 28;
pub const EPOLLWAKEUP: u32 = 1 << 29;
pub const EPOLLONESHOT: u32 = 1 << 30;
pub const EPOLLET: u32 = 1 << 31;
/// `EPOLLEXCLUSIVE_OK_BITS` (fs/eventpoll.c:216).
pub const EPOLLEXCLUSIVE_OK_BITS: u32 =
    EPOLLIN | EPOLLOUT | EPOLLERR | EPOLLHUP | EPOLLWAKEUP | EPOLLET | EPOLLEXCLUSIVE;

/// `ep_op_has_event()` (include/linux/eventpoll.h):
/// every op except `EPOLL_CTL_DEL` carries an event.
pub const fn ep_op_has_event(op: i32) -> bool {
    op != EPOLL_CTL_DEL
}

/// The epoll index for a file via its inode's
/// `i_private` tag, or `None` if it is not an
/// eventpoll file.
fn epoll_index(
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    file: usize,
) -> Option<usize> {
    let f = files.get(file)?;
    if f.f_op != EPOLL_FOPS {
        return None;
    }
    let d = dentries.get(f.f_path.dentry)?;
    let inode = inodes.get(d.d_inode)?;
    Some(inode.i_private as usize)
}

/// `ep_find()`: the watch slot for `file`, if any.
pub fn ep_find(eps: &EpollTable, ep: usize, file: usize) -> Option<usize> {
    eps.eps
        .get(ep)?
        .as_ref()?
        .watches
        .iter()
        .position(|w| w.as_ref().is_some_and(|w| w.file == file))
}

/// `do_epoll_ctl_file()` (fs/eventpoll.c:2654).
#[allow(clippy::too_many_arguments)] // the pinned do_epoll_ctl context
pub fn do_epoll_ctl_file(
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    eps: &mut EpollTable,
    ep_file: usize,
    op: i32,
    target_file: usize,
    events: u32,
    data: u64,
) -> i32 {
    // The target file must support poll.
    let Some(target) = files.get(target_file) else {
        return -EBADF;
    };
    if !target.can_poll {
        return -EPERM;
    }
    // The epoll file itself, and no self-nesting.
    let Some(ep) = epoll_index(files, dentries, inodes, ep_file) else {
        return -EINVAL;
    };
    if ep_file == target_file {
        return -EINVAL;
    }
    if ep_op_has_event(op) && events & EPOLLEXCLUSIVE != 0 {
        if op == EPOLL_CTL_MOD {
            return -EINVAL;
        }
        if op == EPOLL_CTL_ADD
            && (files.get(target_file).is_some_and(|f| f.f_op == EPOLL_FOPS)
                || events & !EPOLLEXCLUSIVE_OK_BITS != 0)
        {
            return -EINVAL;
        }
    }
    let Some(ep_entry) = eps.eps.get_mut(ep).and_then(|e| e.as_mut()) else {
        return -EINVAL;
    };
    let found = ep_entry
        .watches
        .iter()
        .position(|w| w.as_ref().is_some_and(|w| w.file == target_file));
    match op {
        EPOLL_CTL_ADD => {
            if found.is_some() {
                return -EEXIST;
            }
            let watch = Watch {
                file: target_file,
                events: events | EPOLLERR | EPOLLHUP,
                data,
                allocated: true,
            };
            for slot in ep_entry.watches.iter_mut() {
                if slot.is_none() {
                    *slot = Some(watch);
                    return 0;
                }
            }
            -ENOMEM
        }
        EPOLL_CTL_DEL => match found {
            Some(i) => {
                ep_entry.watches[i] = None;
                0
            }
            None => -ENOENT,
        },
        EPOLL_CTL_MOD => match found {
            Some(i) => {
                if ep_entry.watches[i]
                    .as_ref()
                    .is_some_and(|w| w.events & EPOLLEXCLUSIVE != 0)
                {
                    -EINVAL
                } else {
                    let w = ep_entry.watches[i].as_mut().unwrap();
                    w.events = events | EPOLLERR | EPOLLHUP;
                    w.data = data;
                    0
                }
            }
            None => -ENOENT,
        },
        _ => -EINVAL,
    }
}

/// `do_epoll_ctl()` (fs/eventpoll.c:2741): resolve
/// both fds, then `do_epoll_ctl_file`.
#[allow(clippy::too_many_arguments)] // the pinned do_epoll_ctl context
pub fn do_epoll_ctl(
    fds: &FdTable,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    eps: &mut EpollTable,
    epfd: i32,
    op: i32,
    fd: i32,
    events: u32,
    data: u64,
) -> i32 {
    if epfd < 0 || fd < 0 {
        return -EBADF;
    }
    let Some(ep_entry) = fds.get(epfd as usize) else {
        return -EBADF;
    };
    let Some(tf_entry) = fds.get(fd as usize) else {
        return -EBADF;
    };
    if ep_entry.file == NIL || tf_entry.file == NIL {
        return -EBADF;
    }
    do_epoll_ctl_file(
        files,
        dentries,
        inodes,
        eps,
        ep_entry.file,
        op,
        tf_entry.file,
        events,
        data,
    )
}
