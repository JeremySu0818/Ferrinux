//! `timerfd_create` (fs/timerfd.c:424) over the
//! fs-core tables. The `timerfd_ctx` registry
//! carries the clock id and flags; arming /
//! expiry semantics are recorded absences
//! (creation only).

use super::dentry::DentryTable;
use super::fcntl::O_CLOEXEC;
use super::fdtable::FdTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::{FileTable, O_NONBLOCK, O_RDWR};
use super::permission::Cred;
use super::{
    EINVAL, ENFILE, ENOMEM, EPERM, FMODE_CAN_READ, FMODE_CAN_WRITE, FMODE_NOWAIT, FMODE_READ,
    FMODE_WRITE, NIL, S_IFCHR,
};

/// `CLOCK_*` (uapi/linux/time.h).
pub const CLOCK_REALTIME: i32 = 0;
pub const CLOCK_MONOTONIC: i32 = 1;
pub const CLOCK_BOOTTIME: i32 = 7;
pub const CLOCK_REALTIME_ALARM: i32 = 8;
pub const CLOCK_BOOTTIME_ALARM: i32 = 9;
/// `CAP_WAKE_ALARM` (include/uapi/linux/capability.h).
pub const CAP_WAKE_ALARM: u32 = 35;
/// `TFD_CLOEXEC` / `TFD_NONBLOCK` alias the `O_*`
/// constants (uapi/linux/timerfd.h).
pub const TFD_CLOEXEC: u32 = O_CLOEXEC;
pub const TFD_NONBLOCK: u32 = O_NONBLOCK;
/// `TFD_SHARED_FCNTL_FLAGS` / `TFD_CREATE_FLAGS`
/// (include/linux/timerfd.h).
pub const TFD_SHARED_FCNTL_FLAGS: u32 = O_CLOEXEC | O_NONBLOCK;
pub const TFD_CREATE_FLAGS: u32 = TFD_SHARED_FCNTL_FLAGS;

/// `struct timerfd_ctx` value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimerfdCtx {
    pub clockid: i32,
    pub flags: u32,
    pub allocated: bool,
}

/// The timerfd context registry.
#[derive(Clone, Debug)]
pub struct TimerfdTable {
    pub ctxs: [Option<TimerfdCtx>; 64],
}

impl Default for TimerfdTable {
    fn default() -> Self {
        TimerfdTable {
            ctxs: core::array::from_fn(|_| None),
        }
    }
}

impl TimerfdTable {
    pub fn alloc(&mut self, clockid: i32, flags: u32) -> Result<usize, i32> {
        for (i, slot) in self.ctxs.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(TimerfdCtx {
                    clockid,
                    flags,
                    allocated: true,
                });
                return Ok(i);
            }
        }
        Err(-ENOMEM)
    }
}

/// `timerfd_create` (fs/timerfd.c:424): the flag
/// mask and clock-id set, the alarm `CAP_WAKE_ALARM`
/// gate, then a `O_RDWR` file over an anon inode.
#[allow(clippy::too_many_arguments)] // the pinned timerfd_create context
pub fn timerfd_create(
    cred: &Cred,
    fds: &mut FdTable,
    dentries: &mut DentryTable,
    inodes: &mut InodeTable,
    files: &mut FileTable,
    ctxs: &mut TimerfdTable,
    clockid: i32,
    flags: u32,
) -> Result<usize, i32> {
    if flags & !TFD_CREATE_FLAGS != 0 {
        return Err(-EINVAL);
    }
    if !matches!(
        clockid,
        CLOCK_MONOTONIC
            | CLOCK_REALTIME
            | CLOCK_REALTIME_ALARM
            | CLOCK_BOOTTIME
            | CLOCK_BOOTTIME_ALARM
    ) {
        return Err(-EINVAL);
    }
    if (clockid == CLOCK_REALTIME_ALARM || clockid == CLOCK_BOOTTIME_ALARM)
        && !cred.has_cap(CAP_WAKE_ALARM)
    {
        return Err(-EPERM);
    }
    let ctx = ctxs.alloc(clockid, flags)?;
    let ino = inodes.new_inode(0).map_err(|_| -ENFILE)?;
    {
        let o = inodes.get_mut(ino).unwrap();
        o.i_mode = S_IFCHR | 0o600;
    }
    let d = dentries.d_alloc(NIL, b"[timerfd]").map_err(|_| -ENFILE)?;
    dentries.d_instantiate(d, ino);
    let file_flags = O_RDWR | (flags & TFD_SHARED_FCNTL_FLAGS);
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
