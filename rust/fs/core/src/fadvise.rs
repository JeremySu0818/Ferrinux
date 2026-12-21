//! `generic_fadvise()` (mm/fadvise.c:30). The
//! page-cache legs (`POSIX_FADV_WILLNEED` /
//! `POSIX_FADV_DONTNEED`) are recorded seams:
//! they validate and succeed without a cache.

use super::inode::InodeTable;
use super::open::FileTable;
use super::{EBADF, EINVAL, ESPIPE, FMODE_NOREUSE, FMODE_RANDOM};

/// `POSIX_FADV_*` (uapi/asm-generic/fcntl.h).
pub const POSIX_FADV_NORMAL: i32 = 0;
pub const POSIX_FADV_RANDOM: i32 = 1;
pub const POSIX_FADV_SEQUENTIAL: i32 = 2;
pub const POSIX_FADV_WILLNEED: i32 = 3;
pub const POSIX_FADV_DONTNEED: i32 = 4;
pub const POSIX_FADV_NOREUSE: i32 = 5;

/// `generic_fadvise()` (mm/fadvise.c:30): FIFO
/// → `-ESPIPE`, negative `len`/`offset` →
/// `-EINVAL`, unknown advice → `-EINVAL`.
/// `NORMAL` / `SEQUENTIAL` reset `f_mode` and
/// set `ra_pages` from the backing device's
/// default; `RANDOM` / `NOREUSE` set their
/// `FMODE_*` bits. `no_cache` models the
/// DAX / noop-bdi path, which accepts the
/// known advice and ignores it.
#[allow(clippy::too_many_arguments)] // the pinned generic_fadvise context
pub fn generic_fadvise(
    files: &mut FileTable,
    inodes: &InodeTable,
    file: usize,
    offset: i64,
    len: i64,
    advice: i32,
    ra_pages: u32,
    no_cache: bool,
) -> i32 {
    let Some(f) = files.get(file) else {
        return -EBADF;
    };
    let Some(inode) = inodes.get(f.f_inode) else {
        return -EBADF;
    };
    if inode.i_mode & super::S_IFMT == super::S_IFIFO {
        return -ESPIPE;
    }
    if len < 0 || offset < 0 {
        return -EINVAL;
    }
    if no_cache {
        return match advice {
            POSIX_FADV_NORMAL
            | POSIX_FADV_RANDOM
            | POSIX_FADV_SEQUENTIAL
            | POSIX_FADV_WILLNEED
            | POSIX_FADV_NOREUSE
            | POSIX_FADV_DONTNEED => 0,
            _ => -EINVAL,
        };
    }
    let f = files.get_mut(file).unwrap();
    match advice {
        POSIX_FADV_NORMAL => {
            f.ra_pages = ra_pages;
            f.f_mode &= !(FMODE_RANDOM | FMODE_NOREUSE);
            0
        }
        POSIX_FADV_RANDOM => {
            f.f_mode |= FMODE_RANDOM;
            0
        }
        POSIX_FADV_SEQUENTIAL => {
            f.ra_pages = ra_pages.wrapping_mul(2);
            f.f_mode &= !FMODE_RANDOM;
            0
        }
        POSIX_FADV_NOREUSE => {
            f.f_mode |= FMODE_NOREUSE;
            0
        }
        // Page-cache legs: no cache in the model.
        POSIX_FADV_WILLNEED | POSIX_FADV_DONTNEED => 0,
        _ => -EINVAL,
    }
}
