//! `do_sendfile()` (fs/read_write.c:1305). The
//! transfer itself (`do_splice_direct` /
//! `splice_file_to_pipe`) is a caller hook; a
//! missing hook is `-ENOSYS`.

use super::inode::InodeTable;
use super::open::FileTable;
use super::read_write::{rw_verify_area, MAX_RW_COUNT, READ, WRITE};
use super::superblock::FileSystemRegistry;
use super::{EBADF, ENOSYS, EOVERFLOW, ESPIPE, FMODE_PREAD, FMODE_READ, FMODE_WRITE};

/// The transfer hook signature: the input and
/// output positions (advanced by the hook) and
/// the clamped count in, bytes transferred (or
/// a negative errno) out.
pub type SendHook<'a> = &'a mut dyn FnMut(&mut i64, &mut i64, i64) -> i64;

/// `do_sendfile()` (fs/read_write.c:1305):
/// input/output mode gates, `FMODE_PREAD` for
/// an explicit position, `rw_verify_area` on
/// both sides, `MAX_RW_COUNT` clamp, the
/// `s_maxbytes` cap (`pos >= max` → `-EOVERFLOW`,
/// else shorten), then the transfer hook. On
/// success `f_pos` / `*ppos` are advanced, and
/// a final `pos > max` yields `-EOVERFLOW`.
#[allow(clippy::too_many_arguments)] // the pinned do_sendfile context
pub fn do_sendfile(
    files: &mut FileTable,
    sbs: &FileSystemRegistry,
    inodes: &InodeTable,
    out_file: usize,
    in_file: usize,
    mut ppos: Option<&mut i64>,
    mut count: i64,
    mut max: i64,
    send: Option<SendHook<'_>>,
) -> i64 {
    let Some(fin) = files.get(in_file) else {
        return -EBADF as i64;
    };
    if fin.f_mode & FMODE_READ == 0 {
        return -EBADF as i64;
    }
    let mut pos = if let Some(p) = &mut ppos {
        if fin.f_mode & FMODE_PREAD == 0 {
            return -ESPIPE as i64;
        }
        **p
    } else {
        fin.f_pos
    };
    let ret = rw_verify_area(READ, Some(pos), count, false);
    if ret != 0 {
        return ret as i64;
    }
    if count > MAX_RW_COUNT {
        count = MAX_RW_COUNT;
    }
    let Some(fout) = files.get(out_file) else {
        return -EBADF as i64;
    };
    if fout.f_mode & FMODE_WRITE == 0 {
        return -EBADF as i64;
    }
    let (Some(iin), Some(iout)) = (inodes.get(fin.f_inode), inodes.get(fout.f_inode)) else {
        return -EBADF as i64;
    };
    if max == 0 {
        let sin = sbs
            .get(iin.i_sb)
            .map(|s| s.s_maxbytes as i64)
            .unwrap_or(i64::MAX);
        let sout = sbs
            .get(iout.i_sb)
            .map(|s| s.s_maxbytes as i64)
            .unwrap_or(i64::MAX);
        max = sin.min(sout);
    }
    if count > 0 && pos > max {
        return -EOVERFLOW as i64;
    }
    if count > 0 && pos == max {
        return -EOVERFLOW as i64;
    }
    if count > max - pos {
        count = max - pos;
    }
    let mut out_pos = fout.f_pos;
    let ret = rw_verify_area(WRITE, Some(out_pos), count, false);
    if ret != 0 {
        return ret as i64;
    }
    let Some(send) = send else {
        return -ENOSYS as i64;
    };
    let retval = send(&mut pos, &mut out_pos, count);
    if retval > 0 {
        files.get_mut(out_file).unwrap().f_pos = out_pos;
        if let Some(p) = &mut ppos {
            **p = pos;
        } else {
            files.get_mut(in_file).unwrap().f_pos = pos;
        }
    }
    if pos > max {
        return -EOVERFLOW as i64;
    }
    retval
}
