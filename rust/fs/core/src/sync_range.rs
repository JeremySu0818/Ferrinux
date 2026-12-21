//! `sync_file_range()` (fs/sync.c:222) on the
//! fs-core tables. The writeback legs
//! (`file_fdatawait_range`, `filemap_fdatawrite_range`,
//! `filemap_flush_range`) are caller seams; the
//! 32-bit `pgoff_t` clamping block is a recorded
//! arch absence (pinned baseline is x86-64).

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::open::FileTable;
use super::{EBADF, EINVAL, ESPIPE, NIL, S_IFBLK, S_IFDIR, S_IFMT, S_IFREG};

/// `SYNC_FILE_RANGE_*` (uapi/linux/fs.h).
pub const SYNC_FILE_RANGE_WAIT_BEFORE: u32 = 1;
pub const SYNC_FILE_RANGE_WRITE: u32 = 2;
pub const SYNC_FILE_RANGE_WAIT_AFTER: u32 = 4;
pub const SYNC_FILE_RANGE_WRITE_AND_WAIT: u32 =
    SYNC_FILE_RANGE_WRITE | SYNC_FILE_RANGE_WAIT_BEFORE | SYNC_FILE_RANGE_WAIT_AFTER;
/// `VALID_FLAGS` (fs/sync.c:22).
pub const SYNC_FILE_RANGE_VALID_FLAGS: u32 =
    SYNC_FILE_RANGE_WAIT_BEFORE | SYNC_FILE_RANGE_WRITE | SYNC_FILE_RANGE_WAIT_AFTER;

/// The writeback seams behind `sync_file_range`:
/// `(offset, endbyte_inclusive) -> error`.
pub struct SyncRangeOps<'a> {
    pub wait: &'a mut dyn FnMut(i64, i64) -> i32,
    pub write_and_wait: &'a mut dyn FnMut(i64, i64) -> i32,
    pub flush: &'a mut dyn FnMut(i64, i64) -> i32,
}

/// `ksys_sync_file_range()` (fs/sync.c): resolve
/// the fd through the `FdTable`, then
/// `sync_file_range`. An empty fd is `-EBADF`.
#[allow(clippy::too_many_arguments)] // the pinned ksys_sync_file_range context
pub fn ksys_sync_file_range(
    fds: &super::fdtable::FdTable,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    fd: usize,
    offset: i64,
    nbytes: i64,
    flags: u32,
    ops: &mut SyncRangeOps<'_>,
) -> i32 {
    let Some(entry) = fds.get(fd) else {
        return -EBADF;
    };
    if entry.file == NIL || !entry.allocated {
        return -EBADF;
    }
    sync_file_range(files, dentries, inodes, entry.file, offset, nbytes, flags, ops)
}

/// `sync_file_range()` (fs/sync.c:222).
#[allow(clippy::too_many_arguments)] // the pinned sync_file_range context
pub fn sync_file_range(
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    file: usize,
    offset: i64,
    nbytes: i64,
    flags: u32,
    ops: &mut SyncRangeOps<'_>,
) -> i32 {
    if files.get(file).is_none() {
        return -EBADF;
    }
    if flags & !SYNC_FILE_RANGE_VALID_FLAGS != 0 {
        return -EINVAL;
    }
    let endbyte = offset.wrapping_add(nbytes);
    if offset < 0 || endbyte < 0 || endbyte < offset {
        return -EINVAL;
    }
    let endbyte = if nbytes == 0 {
        i64::MAX
    } else {
        endbyte - 1 // inclusive
    };
    let Some(dentry) = dentries.get(files.get(file).unwrap().f_path.dentry) else {
        return -EBADF;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -EBADF;
    };
    let ft = inode.i_mode & S_IFMT;
    if ft != S_IFREG && ft != S_IFBLK && ft != S_IFDIR {
        return -ESPIPE;
    }
    if flags & SYNC_FILE_RANGE_WAIT_BEFORE != 0 {
        let ret = (ops.wait)(offset, endbyte);
        if ret < 0 {
            return ret;
        }
    }
    if flags & SYNC_FILE_RANGE_WRITE != 0 {
        let ret = if flags & SYNC_FILE_RANGE_WRITE_AND_WAIT == SYNC_FILE_RANGE_WRITE_AND_WAIT {
            (ops.write_and_wait)(offset, endbyte)
        } else {
            (ops.flush)(offset, endbyte)
        };
        if ret < 0 {
            return ret;
        }
    }
    if flags & SYNC_FILE_RANGE_WAIT_AFTER != 0 {
        return (ops.wait)(offset, endbyte);
    }
    0
}
