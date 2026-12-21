//! `vfs_copy_file_range()` (fs/read_write.c:1557)
//! and its `generic_copy_file_checks()` gate
//! chain. The filesystem `->copy_file_range`
//! hook is a caller callback; the splice
//! fallback (`do_splice_direct`) is a recorded
//! absence, so a missing hook is `-ENOSYS`.

use super::inode::InodeTable;
use super::open::{FileTable, O_APPEND};
use super::read_write::{rw_verify_area, MAX_RW_COUNT, READ, WRITE};
use super::{
    EBADF, EFBIG, EINVAL, EISDIR, ENOSYS, EOVERFLOW, EPERM, ETXTBSY, EXDEV, FMODE_READ, FMODE_WRITE,
};

/// `COPY_FILE_SPLICE` (include/linux/fs.h).
pub const COPY_FILE_SPLICE: u32 = 1 << 0;

/// The `->copy_file_range` hook signature: the
/// requested count in, bytes copied (or a
/// negative errno) out.
pub type CopyHook<'a> = &'a mut dyn FnMut(i64) -> i64;

/// `generic_file_rw_checks()` (fs/read_write.c):
/// no directories, regular files only, read
/// access on the source, write access and no
/// `O_APPEND` on the destination.
fn generic_file_rw_checks(
    files: &FileTable,
    inodes: &InodeTable,
    file_in: usize,
    file_out: usize,
) -> Result<(), i32> {
    let (Some(fin), Some(fout)) = (files.get(file_in), files.get(file_out)) else {
        return Err(-EBADF);
    };
    let (Some(iin), Some(iout)) = (inodes.get(fin.f_inode), inodes.get(fout.f_inode)) else {
        return Err(-EBADF);
    };
    if iin.is_dir() || iout.is_dir() {
        return Err(-EISDIR);
    }
    if !iin.is_reg() || !iout.is_reg() {
        return Err(-EINVAL);
    }
    if fin.f_mode & FMODE_READ == 0
        || fout.f_mode & FMODE_WRITE == 0
        || fout.f_flags & O_APPEND != 0
    {
        return Err(-EBADF);
    }
    Ok(())
}

/// `generic_write_check_limits()` leg: negative
/// destination position or a wrapping end is
/// rejected (the `i_size_max` leg has no model).
fn generic_write_check_limits(pos_out: i64, count: i64) -> Result<(), i32> {
    if pos_out < 0 {
        return Err(-EINVAL);
    }
    if pos_out.wrapping_add(count) < pos_out {
        return Err(-EFBIG);
    }
    Ok(())
}

/// `vfs_copy_file_range()` (fs/read_write.c:1557):
/// flag mask, `generic_copy_file_checks` (type,
/// modes, cross-sb, immutable, swapfile, wrap,
/// EOF shortening, write limits, same-file
/// overlap), `rw_verify_area` on both sides,
/// `MAX_RW_COUNT` clamp for splice / hook-less
/// copies, then the `->copy_file_range` hook.
/// `in_op` / `out_op` are the `f_op`
/// `->copy_file_range` identities (0 = none).
#[allow(clippy::too_many_arguments)] // the pinned vfs_copy_file_range context
pub fn vfs_copy_file_range(
    files: &FileTable,
    inodes: &InodeTable,
    file_in: usize,
    pos_in: i64,
    file_out: usize,
    pos_out: i64,
    len: i64,
    flags: u32,
    in_op: u32,
    out_op: u32,
    copy: Option<CopyHook<'_>>,
) -> i64 {
    if flags & !COPY_FILE_SPLICE != 0 {
        return -EINVAL as i64;
    }
    if let Err(e) = generic_file_rw_checks(files, inodes, file_in, file_out) {
        return e as i64;
    }
    let fin = files.get(file_in).unwrap();
    let fout = files.get(file_out).unwrap();
    let iin = inodes.get(fin.f_inode).unwrap();
    let iout = inodes.get(fout.f_inode).unwrap();
    // Cross-superblock: SPLICE allows it; a
    // copy op requires both sides to share it;
    // without an op the sb must match.
    if flags & COPY_FILE_SPLICE == 0 {
        if out_op != 0 {
            if in_op != out_op {
                return -EXDEV as i64;
            }
        } else if iin.i_sb != iout.i_sb {
            return -EXDEV as i64;
        }
    }
    if iout.is_immutable() {
        return -EPERM as i64;
    }
    if iin.is_swapfile || iout.is_swapfile {
        return -ETXTBSY as i64;
    }
    if pos_in.wrapping_add(len) < pos_in || pos_out.wrapping_add(len) < pos_out {
        return -EOVERFLOW as i64;
    }
    // Shorten the copy to EOF.
    let mut count = if pos_in >= iin.i_size {
        0
    } else {
        len.min(iin.i_size - pos_in)
    };
    if count > 0 {
        if let Err(e) = generic_write_check_limits(pos_out, count) {
            return e as i64;
        }
    }
    // Don't allow overlapped copying within the
    // same file.
    if fin.f_inode == fout.f_inode
        && pos_out.wrapping_add(count) > pos_in
        && pos_out < pos_in.wrapping_add(count)
    {
        return -EINVAL as i64;
    }
    let ret = rw_verify_area(READ, Some(pos_in), len, false);
    if ret != 0 {
        return ret as i64;
    }
    let ret = rw_verify_area(WRITE, Some(pos_out), len, false);
    if ret != 0 {
        return ret as i64;
    }
    if count == 0 {
        return 0;
    }
    if flags & COPY_FILE_SPLICE != 0 || out_op == 0 {
        count = count.min(MAX_RW_COUNT);
    }
    match copy {
        Some(hook) => hook(count),
        None => -ENOSYS as i64,
    }
}
