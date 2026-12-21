//! `ksys_lseek()` (fs/read_write.c:402) and the
//! 64-bit `llseek` syscall shape (fs/read_write.c:428)
//! over the landed `vfs_llseek`. The `->llseek`
//! hook is a caller seam, as in `llseek`.
//! On the pinned x86-64 baseline the LFS
//! `-EOVERFLOW` narrowing check in `ksys_lseek`
//! is unreachable (off_t is 64-bit), so the
//! result passes through unchanged.

use super::llseek::vfs_llseek;
use super::open::FileTable;
use super::{EBADF, EINVAL};

/// `SEEK_MAX` (uapi/linux/fs.h).
pub const SEEK_MAX: i32 = 5;

/// `ksys_lseek()` (fs/read_write.c:402): `-EBADF`
/// for an unknown fd, `whence > SEEK_MAX` is
/// `-EINVAL`, else `vfs_llseek`.
pub fn ksys_lseek(
    files: &mut FileTable,
    file: usize,
    offset: i64,
    whence: i32,
    llseek: Option<&mut dyn FnMut(i64, i32) -> i64>,
) -> i64 {
    if files.get(file).is_none() {
        return -EBADF as i64;
    }
    if whence > SEEK_MAX {
        return -EINVAL as i64;
    }
    vfs_llseek(files, file, offset, whence, llseek)
}

/// The `llseek` syscall offset assembly
/// (fs/read_write.c:428): `(offset_high << 32) |
/// offset_low`, reinterpreted as `loff_t`.
pub fn llseek_offset(offset_high: u64, offset_low: u64) -> i64 {
    ((offset_high << 32) | offset_low) as i64
}

/// The `llseek` syscall whence gate
/// (fs/read_write.c:428): `whence > SEEK_MAX`
/// is `-EINVAL`.
pub fn llseek_syscall_gate(whence: i32) -> Option<i32> {
    if whence > SEEK_MAX {
        Some(-EINVAL)
    } else {
        None
    }
}
