//! `do_loop_readv_writev()` (fs/read_write.c:840) —
//! the per-`iovec` fallback loop behind
//! `readv` / `writev` when the file has no
//! `->read_iter` / `->write_iter`. Each segment goes
//! through the landed `vfs_read` / `vfs_write`
//! gates; the segment address is not passed to the
//! hook model (user-pointer copy is the arch
//! layer's). `do_iter_readv_writev` (the kiocb
//! `->*_iter` path) is a recorded absence.

use super::open::FileTable;
use super::read_write::{vfs_read, vfs_write, IoHook};
use super::EOPNOTSUPP;

/// `RWF_HIPRI` (uapi/linux/fs.h).
pub const RWF_HIPRI: u32 = 0x1;

/// One `struct iovec` segment: `(iov_base, iov_len)`.
pub type IovSeg = (u64, i64);

/// `do_loop_readv_writev()` (fs/read_write.c:840):
/// only `RWF_HIPRI` may be set; walk the segments,
/// stop on the first error (kept only when nothing
/// was transferred yet) or on a short transfer.
#[allow(clippy::too_many_arguments)] // the pinned do_loop_readv_writev context
pub fn do_loop_readv_writev(
    files: &mut FileTable,
    file: usize,
    segments: &[IovSeg],
    pos: &mut i64,
    is_read: bool,
    flags: u32,
    access_ok: bool,
    fop_unsigned_offset: bool,
    mut hook: Option<IoHook<'_>>,
) -> i64 {
    if flags & !RWF_HIPRI != 0 {
        return -EOPNOTSUPP as i64;
    }
    let mut ret: i64 = 0;
    for &(_, len) in segments {
        let nr = if is_read {
            match &mut hook {
                Some(h) => vfs_read(
                    files,
                    file,
                    len,
                    pos,
                    access_ok,
                    fop_unsigned_offset,
                    Some(&mut **h),
                    None,
                ),
                None => vfs_read(
                    files,
                    file,
                    len,
                    pos,
                    access_ok,
                    fop_unsigned_offset,
                    None,
                    None,
                ),
            }
        } else {
            match &mut hook {
                Some(h) => vfs_write(
                    files,
                    file,
                    len,
                    pos,
                    access_ok,
                    fop_unsigned_offset,
                    Some(&mut **h),
                    None,
                ),
                None => vfs_write(
                    files,
                    file,
                    len,
                    pos,
                    access_ok,
                    fop_unsigned_offset,
                    None,
                    None,
                ),
            }
        };
        if nr < 0 {
            if ret == 0 {
                ret = nr;
            }
            break;
        }
        ret += nr;
        if nr != len {
            break;
        }
    }
    ret
}
