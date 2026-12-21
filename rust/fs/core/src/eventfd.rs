//! `do_eventfd()` (fs/eventfd.c:379) over the
//! fs-core tables. The `eventfd_ctx` registry
//! carries the counter and the `eventfd_ida`
//! identity; read/write/poll semantics are
//! recorded absences (creation only).

use super::dentry::DentryTable;
use super::fcntl::O_CLOEXEC;
use super::fdtable::FdTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::{FileTable, O_NONBLOCK, O_RDWR};
use super::{
    EINVAL, ENFILE, ENOMEM, FMODE_CAN_READ, FMODE_CAN_WRITE, FMODE_NOWAIT, FMODE_READ, FMODE_WRITE,
    NIL, S_IFCHR,
};

/// `EFD_SEMAPHORE` (uapi/linux/eventfd.h).
pub const EFD_SEMAPHORE: u32 = 1 << 0;
/// `EFD_CLOEXEC` / `EFD_NONBLOCK` alias the `O_*`
/// constants (uapi/linux/eventfd.h).
pub const EFD_CLOEXEC: u32 = O_CLOEXEC;
pub const EFD_NONBLOCK: u32 = O_NONBLOCK;
/// `EFD_FLAGS_SET` (include/linux/eventfd.h).
pub const EFD_FLAGS_SET: u32 = EFD_SEMAPHORE | O_CLOEXEC | O_NONBLOCK;
/// `EFD_SHARED_FCNTL_FLAGS` (include/linux/eventfd.h).
pub const EFD_SHARED_FCNTL_FLAGS: u32 = O_CLOEXEC | O_NONBLOCK;

/// `struct eventfd_ctx` value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventfdCtx {
    pub count: u64,
    pub flags: u32,
    /// `eventfd_ida` identity.
    pub id: u32,
    pub allocated: bool,
}

/// The eventfd context registry.
#[derive(Clone, Debug)]
pub struct EventfdTable {
    pub ctxs: [Option<EventfdCtx>; 64],
    /// The `eventfd_ida` counter.
    pub next_id: u32,
}

impl Default for EventfdTable {
    fn default() -> Self {
        EventfdTable {
            ctxs: core::array::from_fn(|_| None),
            next_id: 0,
        }
    }
}

impl EventfdTable {
    /// Allocate a ctx with the next ida identity.
    pub fn alloc(&mut self, count: u64, flags: u32) -> Result<usize, i32> {
        for (i, slot) in self.ctxs.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(EventfdCtx {
                    count,
                    flags,
                    id: self.next_id,
                    allocated: true,
                });
                self.next_id += 1;
                return Ok(i);
            }
        }
        Err(-ENOMEM)
    }
}

/// `do_eventfd()` (fs/eventfd.c:379): flag mask,
/// ctx allocation, a `O_RDWR` file over an anon
/// inode, and one fd with the cloexec flag.
#[allow(clippy::too_many_arguments)] // the pinned do_eventfd context
pub fn do_eventfd(
    fds: &mut FdTable,
    dentries: &mut DentryTable,
    inodes: &mut InodeTable,
    files: &mut FileTable,
    ctxs: &mut EventfdTable,
    count: u64,
    flags: u32,
) -> Result<usize, i32> {
    if flags & !EFD_FLAGS_SET != 0 {
        return Err(-EINVAL);
    }
    let ctx = ctxs.alloc(count, flags)?;
    let ino = inodes.new_inode(0).map_err(|_| -ENFILE)?;
    {
        let o = inodes.get_mut(ino).unwrap();
        o.i_mode = S_IFCHR | 0o600;
    }
    let d = dentries.d_alloc(NIL, b"[eventfd]").map_err(|_| -ENFILE)?;
    dentries.d_instantiate(d, ino);
    let file_flags = (flags & EFD_SHARED_FCNTL_FLAGS) | O_RDWR;
    let f = files.alloc_empty_file(file_flags)?;
    {
        let f = files.get_mut(f).unwrap();
        f.f_path = Path {
            mnt: NIL,
            dentry: d,
        };
        f.f_mode = FMODE_READ | FMODE_WRITE | FMODE_CAN_READ | FMODE_CAN_WRITE | FMODE_NOWAIT;
    }
    let fd = fds.alloc_fd(0)?;
    fds.install(fd, f, flags & O_CLOEXEC != 0)?;
    let _ = ctx;
    Ok(fd)
}
