//! `ksys_read()` / `ksys_write()` (fs/read_write.c:741,
//! 730) and `ksys_pread64()` / `ksys_pwrite64()`
//! (fs/read_write.c:755, 776) over the landed
//! `vfs_read` / `vfs_write`. `seekable` models
//! `file_ppos()`: a non-seekable file passes a
//! scratch position that is discarded and leaves
//! `f_pos` untouched. The `->read` / `->write`
//! hooks and the `access_ok` user-pointer gate are
//! caller seams, as in `read_write`.

use super::open::FileTable;
use super::read_write::{vfs_read, vfs_write, IoHook};
use super::{EBADF, EINVAL, ESPIPE, FMODE_PREAD, FMODE_PWRITE};

/// `ksys_read()` (fs/read_write.c:741): `-EBADF`
/// for an unknown fd; `f_pos` is written back only
/// when the file is seekable and the read succeeds.
#[allow(clippy::too_many_arguments)] // the pinned ksys_read context
pub fn ksys_read(
    files: &mut FileTable,
    file: usize,
    count: i64,
    seekable: bool,
    access_ok: bool,
    fop_unsigned_offset: bool,
    hook: Option<IoHook<'_>>,
) -> i64 {
    if files.get(file).is_none() {
        return -EBADF as i64;
    }
    let mut pos = files.get(file).map(|f| f.f_pos).unwrap_or(0);
    let ret = vfs_read(
        files,
        file,
        count,
        &mut pos,
        access_ok,
        fop_unsigned_offset,
        hook,
        None,
    );
    if ret >= 0 && seekable {
        if let Some(f) = files.get_mut(file) {
            f.f_pos = pos;
        }
    }
    ret
}

/// `ksys_write()` (fs/read_write.c:730): the write
/// mirror of `ksys_read`.
#[allow(clippy::too_many_arguments)] // the pinned ksys_write context
pub fn ksys_write(
    files: &mut FileTable,
    file: usize,
    count: i64,
    seekable: bool,
    access_ok: bool,
    fop_unsigned_offset: bool,
    hook: Option<IoHook<'_>>,
) -> i64 {
    if files.get(file).is_none() {
        return -EBADF as i64;
    }
    let mut pos = files.get(file).map(|f| f.f_pos).unwrap_or(0);
    let ret = vfs_write(
        files,
        file,
        count,
        &mut pos,
        access_ok,
        fop_unsigned_offset,
        hook,
        None,
    );
    if ret >= 0 && seekable {
        if let Some(f) = files.get_mut(file) {
            f.f_pos = pos;
        }
    }
    ret
}

/// `ksys_pread64()` (fs/read_write.c:755): negative
/// position `-EINVAL`, unknown fd `-EBADF`, no
/// `FMODE_PREAD` `-ESPIPE`; `f_pos` is untouched.
#[allow(clippy::too_many_arguments)] // the pinned ksys_pread64 context
pub fn ksys_pread64(
    files: &mut FileTable,
    file: usize,
    count: i64,
    pos: i64,
    access_ok: bool,
    fop_unsigned_offset: bool,
    hook: Option<IoHook<'_>>,
) -> i64 {
    if pos < 0 {
        return -EINVAL as i64;
    }
    let Some(f) = files.get(file) else {
        return -EBADF as i64;
    };
    if f.f_mode & FMODE_PREAD == 0 {
        return -ESPIPE as i64;
    }
    let mut pos = pos;
    vfs_read(
        files,
        file,
        count,
        &mut pos,
        access_ok,
        fop_unsigned_offset,
        hook,
        None,
    )
}

/// `ksys_pwrite64()` (fs/read_write.c:776): the
/// write mirror of `ksys_pread64`.
#[allow(clippy::too_many_arguments)] // the pinned ksys_pwrite64 context
pub fn ksys_pwrite64(
    files: &mut FileTable,
    file: usize,
    count: i64,
    pos: i64,
    access_ok: bool,
    fop_unsigned_offset: bool,
    hook: Option<IoHook<'_>>,
) -> i64 {
    if pos < 0 {
        return -EINVAL as i64;
    }
    let Some(f) = files.get(file) else {
        return -EBADF as i64;
    };
    if f.f_mode & FMODE_PWRITE == 0 {
        return -ESPIPE as i64;
    }
    let mut pos = pos;
    vfs_write(
        files,
        file,
        count,
        &mut pos,
        access_ok,
        fop_unsigned_offset,
        hook,
        None,
    )
}
