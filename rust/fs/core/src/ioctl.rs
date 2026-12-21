//! `do_vfs_ioctl()` (fs/ioctl.c:492), `vfs_ioctl()`
//! (fs/ioctl.c:44) and the `ioctl` syscall wrapper
//! (fs/ioctl.c:590) on the fs-core tables.
//! The per-command helpers (`ioctl_fionbio`,
//! `ioctl_fsfreeze`, ...) and the `f_op`
//! `->unlocked_ioctl` / `->file_ioctl` dispatch are
//! caller seams bundled in `IoctlHelpers`; a
//! missing helper seam reports `-ENOTTY` (no fake
//! success). `set_close_on_exec` is a seam because
//! close-on-exec lives on the fd entry, not the
//! file. `security_file_ioctl` is recorded as 0.

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::open::FileTable;
use super::superblock::FileSystemRegistry;
use super::{EBADF, EINVAL, ENOIOCTLCMD, ENOTTY, S_IFDIR, S_IFLNK, S_IFMT, S_IFREG};

/// `FIOCLEX` / `FIONCLEX` / `FIONBIO` /
/// `FIOASYNC` / `FIONREAD` / `FIOQSIZE`
/// (uapi/asm-generic/ioctls.h).
pub const FIOCLEX: u32 = 0x5451;
pub const FIONCLEX: u32 = 0x5450;
pub const FIONBIO: u32 = 0x5421;
pub const FIOASYNC: u32 = 0x5452;
pub const FIONREAD: u32 = 0x541B;
pub const FIOQSIZE: u32 = 0x5460;
/// `FIGETBSZ` (uapi/linux/fs.h: `_IO(0x00, 2)`).
pub const FIGETBSZ: u32 = 0x8008_6659;
/// `FIFREEZE` / `FITHAW` (`_IOWR('X', 119/120, int)`).
pub const FIFREEZE: u32 = 0xC004_5877;
pub const FITHAW: u32 = 0xC004_5878;
/// `FICLONE` / `FICLONERANGE` / `FIDEDUPERANGE`
/// (uapi/linux/fs.h).
pub const FICLONE: u32 = 0x4004_9409;
pub const FICLONERANGE: u32 = 0x4020_940D;
pub const FIDEDUPERANGE: u32 = 0xC010_9436;
/// `FS_IOC_*` (uapi/linux/fs.h, x86-64 sizes).
pub const FS_IOC_GETFLAGS: u32 = 0x8008_6601;
pub const FS_IOC_SETFLAGS: u32 = 0x4008_6602;
pub const FS_IOC_FIEMAP: u32 = 0xC020_660B;
pub const FS_IOC_FSGETXATTR: u32 = 0x801C_581F;
pub const FS_IOC_FSSETXATTR: u32 = 0x401C_5820;
pub const FS_IOC_GETFSUUID: u32 = 0x8011_1500;
pub const FS_IOC_GETFSSYSFSPATH: u32 = 0x8081_1501;
/// `S_ANON_INODE` (include/linux/fs.h).
pub const S_ANON_INODE: u32 = 1 << 19;

/// The helper seams behind `do_vfs_ioctl()`. Each
/// takes the user `arg` where the pinned helper
/// does; `None` means "not modeled by this
/// consumer" and reports `-ENOTTY`.
pub struct IoctlHelpers<'a> {
    pub set_close_on_exec: &'a mut dyn FnMut(bool),
    pub fionbio: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub fioasync: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub fsfreeze: Option<&'a mut dyn FnMut() -> i32>,
    pub fsthaw: Option<&'a mut dyn FnMut() -> i32>,
    pub fiemap: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub file_clone: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub file_clone_range: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub file_dedupe_range: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub getflags: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub setflags: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub fsgetxattr: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub fssetxattr: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub getfsuuid: Option<&'a mut dyn FnMut(u64) -> i32>,
    pub get_fs_sysfs_path: Option<&'a mut dyn FnMut(u64) -> i32>,
    /// The regular-file `file_ioctl` default.
    pub file_ioctl: Option<&'a mut dyn FnMut(u64) -> i32>,
    /// `f_op->unlocked_ioctl`.
    pub unlocked_ioctl: Option<&'a mut dyn FnMut(u32, u64) -> i32>,
}

fn run_arg(seam: &mut Option<&mut dyn FnMut(u64) -> i32>, arg: u64) -> i32 {
    match seam {
        Some(f) => f(arg),
        None => -ENOTTY,
    }
}

fn run_plain(seam: &mut Option<&mut dyn FnMut() -> i32>) -> i32 {
    match seam {
        Some(f) => f(),
        None => -ENOTTY,
    }
}

/// The `FIOQSIZE` payload: `inode_get_bytes()`
/// (512-byte sectors) for directories, non-anon
/// regular files and symlinks, else `None`.
pub fn fioqsize_bytes(inode: &super::inode::Inode) -> Option<u64> {
    if inode.i_mode & S_IFMT == S_IFDIR
        || (inode.i_mode & S_IFMT == S_IFREG && inode.i_flags & S_ANON_INODE == 0)
        || inode.i_mode & S_IFMT == S_IFLNK
    {
        Some(inode.i_blocks << 9)
    } else {
        None
    }
}

/// The `FIONREAD` payload: `i_size - f_pos` for a
/// non-anon regular file, else `None` (the caller
/// falls back to `vfs_ioctl`).
pub fn fionread_remaining(inode: &super::inode::Inode, f_pos: i64) -> Option<i64> {
    if inode.i_mode & S_IFMT == S_IFREG && inode.i_flags & S_ANON_INODE == 0 {
        Some(inode.i_size - f_pos)
    } else {
        None
    }
}

/// `vfs_ioctl()` (fs/ioctl.c:44): no `unlocked_ioctl`
/// is `-ENOTTY`; a `-ENOIOCTLCMD` from the handler
/// maps to `-ENOTTY`.
pub fn vfs_ioctl(ops: &mut IoctlHelpers<'_>, cmd: u32, arg: u64) -> i32 {
    let Some(f) = &mut ops.unlocked_ioctl else {
        return -ENOTTY;
    };
    let ret = f(cmd, arg);
    if ret == -ENOIOCTLCMD {
        -ENOTTY
    } else {
        ret
    }
}

/// `do_vfs_ioctl()` (fs/ioctl.c:492).
#[allow(clippy::too_many_arguments)] // the pinned do_vfs_ioctl context
pub fn do_vfs_ioctl(
    files: &FileTable,
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    inodes: &InodeTable,
    file: usize,
    cmd: u32,
    arg: u64,
    ops: &mut IoctlHelpers<'_>,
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
    match cmd {
        FIOCLEX => {
            (ops.set_close_on_exec)(true);
            0
        }
        FIONCLEX => {
            (ops.set_close_on_exec)(false);
            0
        }
        FIONBIO => run_arg(&mut ops.fionbio, arg),
        FIOASYNC => run_arg(&mut ops.fioasync, arg),
        FIOQSIZE => {
            // `copy_to_user(&res) ? -EFAULT : 0`.
            if fioqsize_bytes(&inode).is_some() {
                0
            } else {
                -ENOTTY
            }
        }
        FIFREEZE => run_plain(&mut ops.fsfreeze),
        FITHAW => run_plain(&mut ops.fsthaw),
        FS_IOC_FIEMAP => run_arg(&mut ops.fiemap, arg),
        FIGETBSZ => {
            // `put_user(s_blocksize)`: 0 on success.
            match reg.get(inode.i_sb) {
                Some(sb) if sb.s_blocksize != 0 => 0,
                _ => -EINVAL,
            }
        }
        FICLONE => run_arg(&mut ops.file_clone, arg),
        FICLONERANGE => run_arg(&mut ops.file_clone_range, arg),
        FIDEDUPERANGE => run_arg(&mut ops.file_dedupe_range, arg),
        FIONREAD => {
            if fionread_remaining(&inode, f.f_pos).is_some() {
                0
            } else {
                vfs_ioctl(ops, cmd, arg)
            }
        }
        FS_IOC_GETFLAGS => run_arg(&mut ops.getflags, arg),
        FS_IOC_SETFLAGS => run_arg(&mut ops.setflags, arg),
        FS_IOC_FSGETXATTR => run_arg(&mut ops.fsgetxattr, arg),
        FS_IOC_FSSETXATTR => run_arg(&mut ops.fssetxattr, arg),
        FS_IOC_GETFSUUID => run_arg(&mut ops.getfsuuid, arg),
        FS_IOC_GETFSSYSFSPATH => run_arg(&mut ops.get_fs_sysfs_path, arg),
        _ => {
            if inode.i_mode & S_IFMT == S_IFREG && inode.i_flags & S_ANON_INODE == 0 {
                // `file_ioctl()`: no handler is
                // `-ENOIOCTLCMD`, so `sys_ioctl`
                // falls back to `vfs_ioctl`.
                return match &mut ops.file_ioctl {
                    Some(f) => f(arg),
                    None => -ENOIOCTLCMD,
                };
            }
            -ENOIOCTLCMD
        }
    }
}

/// The `ioctl` syscall wrapper (fs/ioctl.c:590):
/// `-EBADF` for an unknown fd, then `do_vfs_ioctl`,
/// falling back to `vfs_ioctl` on `-ENOIOCTLCMD`.
#[allow(clippy::too_many_arguments)] // the pinned ioctl syscall context
pub fn sys_ioctl(
    files: &FileTable,
    reg: &FileSystemRegistry,
    dentries: &DentryTable,
    inodes: &InodeTable,
    file: usize,
    cmd: u32,
    arg: u64,
    ops: &mut IoctlHelpers<'_>,
) -> i32 {
    if files.get(file).is_none() {
        return -EBADF;
    }
    let error = do_vfs_ioctl(files, reg, dentries, inodes, file, cmd, arg, ops);
    if error == -ENOIOCTLCMD {
        vfs_ioctl(ops, cmd, arg)
    } else {
        error
    }
}
