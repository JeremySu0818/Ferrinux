//! Syscall dispatch subset for the init task (pinned
//! v7.3.9, x86_64 syscall numbers from
//! `arch/x86/entry/syscalls/syscall_64.tbl`):
//!
//! - `write` (1): fds 1/2 go to the serial console via
//!   the sink; other fds → -EBADF.
//! - `uname` (63): fills the `struct utsname` (6 × 65
//!   bytes) from the pinned release identity.
//! - `getpid` (39): the init task's pid is 1.
//! - `iopl` (172): the init task is root; a valid level
//!   (0..=3) returns the level and the caller patches the
//!   saved user RFLAGS IOPL bits (syscall_dispatch_struct).
//! - `reboot` (169): magic1/magic2/cmd validation;
//!   `LINUX_REBOOT_CMD_RESTART` triggers the sink's
//!   orderly shutdown (the payload exits QEMU through
//!   the isa-debug-exit port, as the reference boot
//!   does).
//!
//! Anything else → -ENOSYS. The `syscall_entry` assembly
//! stub (payload) switches to a kernel stack, calls
//! `dispatch`, and returns with `sysretq`.

#![no_std]

pub const EINVAL: i32 = 22;
pub const EBADF: i32 = 9;
pub const ENOSYS: i32 = 38;
pub const EPERM: i32 = 1;

pub const SYS_WRITE: u64 = 1;
pub const SYS_UNAME: u64 = 63;
pub const SYS_REBOOT: u64 = 169;
pub const SYS_GETPID: u64 = 39;
pub const SYS_IOPL: u64 = 172;
pub const SYS_EXIT: u64 = 60;
pub const SYS_GETUID: u64 = 102;
pub const SYS_GETGID: u64 = 104;
pub const SYS_GETPPID: u64 = 110;
pub const SYS_GETTID: u64 = 186;
pub const SYS_GETEUID: u64 = 107;
pub const SYS_GETEGID: u64 = 108;
pub const SYS_GETSID: u64 = 124;
pub const SYS_GETPGID: u64 = 121;

pub const LINUX_REBOOT_MAGIC1: u64 = 0xfee1dead;
pub const LINUX_REBOOT_MAGIC2: u64 = 0x28121969;
pub const LINUX_REBOOT_CMD_RESTART: u64 = 0x4321fedc;
pub const LINUX_REBOOT_CMD_POWER_OFF: u64 = 0x4321fedc | 0x1000; // not used by fixture

/// `struct utsname` (6 × 65 bytes).
pub const UTSNAME_SIZE: usize = 6 * 65;

/// The pinned release identity (utsrelease.h / golden
/// banner): sysname Linux, release 7.3.9, machine
/// x86_64.
pub fn build_utsname(out: &mut [u8; UTSNAME_SIZE]) {
    out.fill(0);
    let fields: [&[u8]; 6] = [
        b"Linux",
        b"(none)",
        b"7.3.9",
        b"#1 SMP PREEMPT_DYNAMIC",
        b"x86_64",
        b"(none)",
    ];
    for (i, f) in fields.iter().enumerate() {
        out[i * 65..i * 65 + f.len()].copy_from_slice(f);
    }
}

/// Host-side sink for syscall effects.
pub trait SyscallSink {
    /// Write `count` bytes from user `buf` to fd.
    fn write(&mut self, fd: u64, buf: *const u8, count: usize) -> i64;
    /// Orderly shutdown (reboot RESTART / POWER_OFF).
    fn shutdown(&mut self) -> !;
    /// `iopl(level)` (kernel/sys.c:4020-4045): set the
    /// caller's IOPL. Returns the new level on success.
    fn iopl(&mut self, level: u64) -> i64;
    /// `exit(code)` (kernel/exit.c): the init task
    /// cannot exit; the sink panics / halts.
    fn exit(&mut self, code: u64) -> !;
}

/// Dispatch one syscall. `user_mem` writes uname data
/// into the (identity-mapped) user buffer. `iopl_out`
/// receives the new IOPL level (0..=3) when an `iopl`
/// succeeds, so the entry stub's caller can patch the
/// saved user RFLAGS; `u32::MAX` means "no change".
pub fn dispatch(
    nr: u64,
    args: [u64; 6],
    sink: &mut dyn SyscallSink,
    user_write: &mut dyn FnMut(*mut u8, &[u8]),
    iopl_out: &mut u32,
) -> i64 {
    match nr {
        SYS_WRITE => {
            let (fd, buf, count) = (args[0], args[1] as *const u8, args[2] as usize);
            if fd > 2 || buf.is_null() {
                return -(EBADF as i64);
            }
            sink.write(fd, buf, count)
        }
        SYS_UNAME => {
            if args[0] == 0 {
                return -(EINVAL as i64);
            }
            let mut uts = [0u8; UTSNAME_SIZE];
            build_utsname(&mut uts);
            user_write(args[0] as *mut u8, &uts);
            0
        }
        SYS_GETPID => 1,
        SYS_GETTID => 1,
        // The init task is root, with no parent.
        SYS_GETUID | SYS_GETGID | SYS_GETPPID => 0,
        // Init is effective root too, and is its
        // own session/process-group leader (id 1).
        SYS_GETEUID | SYS_GETEGID => 0,
        SYS_GETSID | SYS_GETPGID => 1,
        SYS_EXIT => sink.exit(args[0]),
        SYS_IOPL => {
            let rc = sink.iopl(args[0]);
            if rc >= 0 {
                *iopl_out = rc as u32;
            }
            rc
        }
        SYS_REBOOT => {
            if args[0] != LINUX_REBOOT_MAGIC1 || args[1] != LINUX_REBOOT_MAGIC2 {
                return -(EINVAL as i64);
            }
            match args[2] {
                LINUX_REBOOT_CMD_RESTART => sink.shutdown(),
                _ => -(EPERM as i64),
            }
        }
        _ => -(ENOSYS as i64),
    }
}
