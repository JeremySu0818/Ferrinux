//! `vfs_fsync_range()` (fs/sync.c:178) /
//! `vfs_fsync()` (fs/sync.c:198) / `do_fsync()`
//! (fs/sync.c:204) on the fs-core tables. The
//! `f_op->fsync` handler is a caller seam; a file
//! without one is `-EINVAL`. `sync_lazytime`
//! (non-datasync only) is a caller seam.

use super::open::FileTable;
use super::{EBADF, EINVAL};

/// The `f_op->fsync` hook signature: `(start, end,
/// datasync) -> error`.
pub type FsyncHook<'a> = &'a mut dyn FnMut(i64, i64, bool) -> i32;

/// `vfs_fsync_range()` (fs/sync.c:178).
pub fn vfs_fsync_range(
    file: usize,
    files: &FileTable,
    start: i64,
    end: i64,
    datasync: bool,
    fsync: Option<FsyncHook<'_>>,
    sync_lazytime: &mut dyn FnMut(),
) -> i32 {
    if files.get(file).is_none() {
        return -EBADF;
    }
    let Some(fsync) = fsync else {
        return -EINVAL;
    };
    if !datasync {
        sync_lazytime();
    }
    fsync(start, end, datasync)
}

/// `vfs_fsync()` (fs/sync.c:198): the whole file.
pub fn vfs_fsync(
    file: usize,
    files: &FileTable,
    datasync: bool,
    fsync: Option<FsyncHook<'_>>,
    sync_lazytime: &mut dyn FnMut(),
) -> i32 {
    vfs_fsync_range(file, files, 0, i64::MAX, datasync, fsync, sync_lazytime)
}

/// `do_fsync()` (fs/sync.c:204): `-EBADF` for an
/// unknown fd, else `vfs_fsync`.
pub fn do_fsync(
    files: &FileTable,
    file: usize,
    datasync: bool,
    fsync: Option<FsyncHook<'_>>,
    sync_lazytime: &mut dyn FnMut(),
) -> i32 {
    if files.get(file).is_none() {
        return -EBADF;
    }
    vfs_fsync(file, files, datasync, fsync, sync_lazytime)
}
