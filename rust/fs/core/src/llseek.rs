//! `vfs_llseek()` / `default_llseek()` /
//! `generic_file_llseek_size()` (fs/read_write.c:104-245,
//! 332-389). The `->llseek` hook is a caller callback;
//! inode locking (`inode_lock_killable`) is the
//! single-CPU era's no-op.

use super::open::FileTable;
use super::{ENOENT, ENXIO, EINVAL, ESPIPE, FMODE_LSEEK};

/// `SEEK_*` (uapi/linux/fs.h).
pub const SEEK_SET: i32 = 0;
pub const SEEK_CUR: i32 = 1;
pub const SEEK_END: i32 = 2;
pub const SEEK_DATA: i32 = 3;
pub const SEEK_HOLE: i32 = 4;

/// `unsigned_offsets()` (fs/read_write.c): `->llseek`
/// is the `no_llseek` stub.
pub fn unsigned_offsets(no_llseek: bool) -> bool {
    no_llseek
}

/// `must_set_pos()` (fs/read_write.c:104): adjust
/// `offset` per `whence`. Returns 0 when `f_pos`
/// needs no update (the `SEEK_CUR, 0` query), 1 when
/// it does, or `-ENXIO`.
pub fn must_set_pos(f_pos: i64, offset: &mut i64, whence: i32, eof: i64) -> i32 {
    match whence {
        SEEK_END => *offset = offset.wrapping_add(eof),
        SEEK_CUR => {
            if *offset == 0 {
                *offset = f_pos;
                return 0;
            }
        }
        SEEK_DATA => {
            if *offset as u64 >= eof as u64 {
                return -ENXIO;
            }
        }
        SEEK_HOLE => {
            if *offset as u64 >= eof as u64 {
                return -ENXIO;
            }
            *offset = eof;
        }
        _ => {}
    }
    1
}

/// `vfs_setpos()` (fs/read_write.c:85): bounds-check
/// and store `f_pos`.
pub fn vfs_setpos(
    files: &mut FileTable,
    file: usize,
    offset: i64,
    maxsize: i64,
    no_llseek: bool,
) -> i64 {
    if offset < 0 && !unsigned_offsets(no_llseek) {
        return -EINVAL as i64;
    }
    if offset > maxsize {
        return -EINVAL as i64;
    }
    if let Some(f) = files.get_mut(file) {
        if offset != f.f_pos {
            f.f_pos = offset;
        }
    }
    offset
}

/// `generic_file_llseek_size()` (fs/read_write.c:161):
/// the regular-file seek. `eof` is `i_size_read`.
pub fn generic_file_llseek_size(
    files: &mut FileTable,
    file: usize,
    mut offset: i64,
    whence: i32,
    maxsize: i64,
    eof: i64,
    no_llseek: bool,
) -> i64 {
    let f_pos = files.get(file).map(|f| f.f_pos).unwrap_or(0);
    let ret = must_set_pos(f_pos, &mut offset, whence, eof);
    if ret < 0 {
        return ret as i64;
    }
    if ret == 0 {
        return offset;
    }
    if whence == SEEK_CUR {
        return vfs_setpos(files, file, f_pos.wrapping_add(offset), maxsize, no_llseek);
    }
    vfs_setpos(files, file, offset, maxsize, no_llseek)
}

/// `default_llseek()` (fs/read_write.c:332): the
/// generic fallback — `SEEK_DATA` / `SEEK_HOLE`
/// treat the whole file as data with a virtual hole
/// at `eof`.
pub fn default_llseek(
    files: &mut FileTable,
    file: usize,
    mut offset: i64,
    whence: i32,
    eof: i64,
    no_llseek: bool,
) -> i64 {
    let f_pos = files.get(file).map(|f| f.f_pos).unwrap_or(0);
    match whence {
        SEEK_END => offset = offset.wrapping_add(eof),
        SEEK_CUR => {
            if offset == 0 {
                return f_pos;
            }
            offset = offset.wrapping_add(f_pos);
        }
        SEEK_DATA => {
            if offset as u64 >= eof as u64 {
                return -ENXIO as i64;
            }
        }
        SEEK_HOLE => {
            if offset as u64 >= eof as u64 {
                return -ENXIO as i64;
            }
            offset = eof;
        }
        _ => {}
    }
    if offset < 0 && !unsigned_offsets(no_llseek) {
        return -EINVAL as i64;
    }
    if let Some(f) = files.get_mut(file) {
        if offset != f.f_pos {
            f.f_pos = offset;
        }
    }
    offset
}

/// `vfs_llseek()` (fs/read_write.c:389): the
/// `FMODE_LSEEK` gate, then the `->llseek` hook.
pub fn vfs_llseek(
    files: &mut FileTable,
    file: usize,
    offset: i64,
    whence: i32,
    llseek: Option<&mut dyn FnMut(i64, i32) -> i64>,
) -> i64 {
    let Some(f) = files.get(file) else {
        return -ENOENT as i64;
    };
    if f.f_mode & FMODE_LSEEK == 0 {
        return -ESPIPE as i64;
    }
    match llseek {
        Some(hook) => hook(offset, whence),
        None => -EINVAL as i64,
    }
}
