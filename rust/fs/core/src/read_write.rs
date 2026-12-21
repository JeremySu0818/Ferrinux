//! `vfs_read()` / `vfs_write()` (fs/read_write.c:556,
//! 669) and `rw_verify_area()` (fs/read_write.c:455).
//! The `->read` / `->write` / `->read_iter` /
//! `->write_iter` hooks are caller callbacks;
//! `security_file_permission` and
//! `fsnotify_file_area_perm` are 0 seams.
//! `access_ok` is a caller gate (user-pointer
//! validation is the arch layer's).

use super::open::FileTable;
use super::{
    EBADF, EFAULT, EINVAL, ENOENT, EOVERFLOW, FMODE_CAN_READ, FMODE_CAN_WRITE,
    FMODE_READ, FMODE_WRITE,
};

/// `MAX_RW_COUNT` (include/linux/fs.h:2449):
/// `INT_MAX & PAGE_MASK`.
pub const MAX_RW_COUNT: i64 = 0x7fff_f000;

/// `READ` / `WRITE` (include/linux/fs.h).
pub const READ: i32 = 0;
pub const WRITE: i32 = 1;

/// The `->read` / `->write` / `->*_iter` hook signature.
pub type IoHook<'a> = &'a mut dyn FnMut(i64, &mut i64) -> i64;

/// `unsigned_offsets()` (fs/read_write.c): the file's
/// `llseek` is the `no_llseek` stub.
pub fn unsigned_offsets(no_llseek: bool) -> bool {
    no_llseek
}

/// `rw_verify_area()` (fs/read_write.c:455): count and
/// position sanity. `pos` is `None` for a stream
/// file (`file_ppos` returns NULL).
pub fn rw_verify_area(_read_write: i32, pos: Option<i64>, count: i64, no_llseek: bool) -> i32 {
    if count < 0 {
        return -EINVAL;
    }
    if let Some(pos) = pos {
        if pos < 0 {
            if !unsigned_offsets(no_llseek) {
                return -EINVAL;
            }
            // Upstream's `count >= -pos` (fs/read_write.c:
            // "both values are in 0..LLONG_MAX"); use the
            // wrapping negation so `pos == i64::MIN` does
            // not panic in debug builds — it wraps to
            // `i64::MIN` and every `count >= 0` overflows.
            if count >= pos.wrapping_neg() {
                return -EOVERFLOW;
            }
        } else if pos.wrapping_add(count) < 0 && !unsigned_offsets(no_llseek) {
            return -EINVAL;
        }
    }
    0
}

/// `vfs_read()` (fs/read_write.c:556): FMODE_READ /
/// FMODE_CAN_READ gates, `access_ok`, `rw_verify_area`,
/// count clamp, then `->read` / `->read_iter` / -EINVAL.
/// The hook receives `&mut pos` (upstream advances it
/// inside the hook).
#[allow(clippy::too_many_arguments)] // the pinned vfs_read context
pub fn vfs_read(
    files: &mut FileTable,
    file: usize,
    count: i64,
    pos: &mut i64,
    access_ok: bool,
    no_llseek: bool,
    read: Option<IoHook<'_>>,
    read_iter: Option<IoHook<'_>>,
) -> i64 {
    let Some(f) = files.get(file) else {
        return -ENOENT as i64;
    };
    if f.f_mode & FMODE_READ == 0 {
        return -EBADF as i64;
    }
    if f.f_mode & FMODE_CAN_READ == 0 {
        return -EINVAL as i64;
    }
    if !access_ok {
        return -EFAULT as i64;
    }
    let ret = rw_verify_area(READ, Some(*pos), count, no_llseek);
    if ret != 0 {
        return ret as i64;
    }
    let count = count.min(MAX_RW_COUNT);
    if let Some(read) = read {
        return read(count, pos);
    }
    if let Some(read_iter) = read_iter {
        return read_iter(count, pos);
    }
    -EINVAL as i64
}

/// `vfs_write()` (fs/read_write.c:669): the write
/// mirror of `vfs_read`.
#[allow(clippy::too_many_arguments)] // the pinned vfs_write context
pub fn vfs_write(
    files: &mut FileTable,
    file: usize,
    count: i64,
    pos: &mut i64,
    access_ok: bool,
    no_llseek: bool,
    write: Option<IoHook<'_>>,
    write_iter: Option<IoHook<'_>>,
) -> i64 {
    let Some(f) = files.get(file) else {
        return -ENOENT as i64;
    };
    if f.f_mode & FMODE_WRITE == 0 {
        return -EBADF as i64;
    }
    if f.f_mode & FMODE_CAN_WRITE == 0 {
        return -EINVAL as i64;
    }
    if !access_ok {
        return -EFAULT as i64;
    }
    let ret = rw_verify_area(WRITE, Some(*pos), count, no_llseek);
    if ret != 0 {
        return ret as i64;
    }
    let count = count.min(MAX_RW_COUNT);
    if let Some(write) = write {
        return write(count, pos);
    }
    if let Some(write_iter) = write_iter {
        return write_iter(count, pos);
    }
    -EINVAL as i64
}
