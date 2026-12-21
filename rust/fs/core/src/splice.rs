//! `do_splice()` (fs/splice.c:1303) and the
//! pipe-buffer model it moves between. File
//! content movement (`splice_file_to_pipe` /
//! `do_splice_from`) is a caller hook; pipe
//! buffers are real ring entries with split
//! semantics. Blocking waits are not modeled:
//! an empty/blocking pipe returns `-EAGAIN`.

use super::inode::InodeTable;
use super::open::{FileTable, O_APPEND, O_NONBLOCK};
use super::read_write::{rw_verify_area, READ, WRITE};
use super::{
    EAGAIN, EBADF, EINVAL, ENOSYS, EPIPE, ESPIPE, FMODE_PREAD, FMODE_PWRITE, FMODE_READ,
    FMODE_WRITE, S_IFIFO, S_IFMT,
};

/// `SPLICE_F_*` (include/linux/splice.h).
pub const SPLICE_F_MOVE: u32 = 0x01;
pub const SPLICE_F_NONBLOCK: u32 = 0x02;
pub const SPLICE_F_MORE: u32 = 0x04;
pub const SPLICE_F_GIFT: u32 = 0x08;
pub const SPLICE_F_ALL: u32 = SPLICE_F_MOVE | SPLICE_F_NONBLOCK | SPLICE_F_MORE | SPLICE_F_GIFT;

/// `PIPE_BUF` / `PIPE_MAX_SIZE` legs: ring
/// capacity in buffers (upstream `PIPE_BUFFERS`
/// is 16; the model uses 16).
pub const PIPE_BUFFERS: usize = 16;

/// One `pipe_buffer` (len + offset only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PipeBuf {
    pub len: u64,
    pub offset: u64,
}

/// `struct pipe_inode_info` ring model.
#[derive(Clone, Debug)]
pub struct Pipe {
    pub bufs: [Option<PipeBuf>; PIPE_BUFFERS],
    pub head: usize,
    pub tail: usize,
    pub readers: u32,
    pub writers: u32,
}

impl Default for Pipe {
    fn default() -> Self {
        Pipe {
            bufs: core::array::from_fn(|_| None),
            head: 0,
            tail: 0,
            readers: 0,
            writers: 0,
        }
    }
}

impl Pipe {
    pub fn len_bytes(&self) -> u64 {
        self.bufs.iter().flatten().map(|b| b.len).sum()
    }
    pub fn is_full(&self) -> bool {
        self.tail - self.head >= PIPE_BUFFERS
    }
    pub fn is_empty(&self) -> bool {
        self.head == self.tail
    }
    /// Push one buffer; returns `-ENOSPC` when
    /// the ring is full (callers map to the
    /// blocking/nonblock result).
    pub fn push(&mut self, buf: PipeBuf) -> Result<(), i32> {
        if self.is_full() {
            return Err(-28); // -ENOSPC
        }
        self.bufs[self.tail % PIPE_BUFFERS] = Some(buf);
        self.tail += 1;
        Ok(())
    }
    /// Pop the head buffer (whole).
    pub fn pop(&mut self) -> Option<PipeBuf> {
        if self.is_empty() {
            return None;
        }
        let b = self.bufs[self.head % PIPE_BUFFERS].take();
        self.head += 1;
        b
    }
}

/// `splice_pipe_to_pipe()` (fs/splice.c:1279):
/// move up to `len` bytes between rings,
/// splitting the head buffer when the request
/// ends inside it. No readers on the output →
/// `-EPIPE`; full output + `NONBLOCK` →
/// `-EAGAIN`.
pub fn splice_pipe_to_pipe(ipipe: &mut Pipe, opipe: &mut Pipe, mut len: u64, flags: u32) -> i64 {
    if len == 0 {
        return 0;
    }
    if opipe.readers == 0 {
        return -EPIPE as i64;
    }
    let mut moved = 0u64;
    while len > 0 {
        let Some(buf) = ipipe.bufs[ipipe.head % PIPE_BUFFERS] else {
            break;
        };
        if buf.len <= len {
            ipipe.pop();
            if opipe.push(buf).is_err() {
                if flags & SPLICE_F_NONBLOCK != 0 {
                    break;
                }
                return -EAGAIN as i64;
            }
            moved += buf.len;
            len -= buf.len;
        } else {
            // Split: move the prefix, keep the
            // remainder as the head buffer.
            if opipe
                .push(PipeBuf {
                    len,
                    offset: buf.offset,
                })
                .is_err()
            {
                if flags & SPLICE_F_NONBLOCK != 0 {
                    break;
                }
                return -EAGAIN as i64;
            }
            ipipe.bufs[ipipe.head % PIPE_BUFFERS] = Some(PipeBuf {
                len: buf.len - len,
                offset: buf.offset + len,
            });
            moved += len;
            break;
        }
    }
    if moved == 0 && flags & SPLICE_F_NONBLOCK != 0 {
        return -EAGAIN as i64;
    }
    moved as i64
}

/// The file-content hook for the file↔pipe
/// legs: returns the bytes it produced /
/// consumed, or a negative errno.
pub type SpliceHook<'a> = &'a mut dyn FnMut(i64) -> i64;

/// `splice_file_to_pipe()` (fs/splice.c:1283):
/// pull up to `len` bytes from the file into
/// one pipe buffer via the hook.
pub fn splice_file_to_pipe(
    pipe: &mut Pipe,
    offset: &mut i64,
    len: i64,
    _flags: u32,
    hook: Option<SpliceHook<'_>>,
) -> i64 {
    if pipe.readers == 0 {
        return -EPIPE as i64;
    }
    if pipe.is_full() {
        return -EAGAIN as i64;
    }
    let Some(hook) = hook else {
        return -ENOSYS as i64;
    };
    let n = hook(len);
    if n <= 0 {
        return n;
    }
    if pipe
        .push(PipeBuf {
            len: n as u64,
            offset: *offset as u64,
        })
        .is_err()
    {
        return -EAGAIN as i64;
    }
    *offset += n;
    n
}

/// `do_splice_from()` (fs/splice.c): drain up
/// to `len` bytes from the pipe through the
/// hook. Empty pipe with no writers → 0;
/// otherwise `-EAGAIN` (no wait in the model).
pub fn do_splice_from(
    pipe: &mut Pipe,
    offset: &mut i64,
    len: i64,
    _flags: u32,
    hook: Option<SpliceHook<'_>>,
) -> i64 {
    let mut moved = 0i64;
    let mut hook = hook;
    while moved < len {
        let Some(buf) = pipe.pop() else {
            if pipe.writers == 0 {
                return moved;
            }
            return if moved == 0 { -EAGAIN as i64 } else { moved };
        };
        let Some(h) = hook.as_deref_mut() else {
            return -ENOSYS as i64;
        };
        let want = (buf.len as i64).min(len - moved);
        let n = h(want);
        if n <= 0 {
            return n;
        }
        *offset += n;
        moved += n;
        if n < want {
            // Partial consumption: put the
            // remainder back at the head.
            pipe.bufs[pipe.head % PIPE_BUFFERS] = Some(PipeBuf {
                len: (buf.len as i64 - n) as u64,
                offset: buf.offset + n as u64,
            });
            break;
        }
    }
    moved
}

fn is_pipe(inodes: &InodeTable, file: usize) -> bool {
    inodes
        .get(file)
        .is_some_and(|i| i.i_mode & S_IFMT == S_IFIFO)
}

/// `do_splice()` (fs/splice.c:1303): mode
/// gates, then pipe↔pipe / pipe→file /
/// file→pipe dispatch. `pipes` indexes the
/// pipe ring by file handle; a missing ring
/// for a FIFO is `-ENOSYS`. `hook` serves the
/// file↔pipe legs.
#[allow(clippy::too_many_arguments)] // the pinned do_splice context
pub fn do_splice(
    files: &mut FileTable,
    inodes: &InodeTable,
    pipes: &mut [Option<Pipe>],
    in_file: usize,
    mut off_in: Option<&mut i64>,
    out_file: usize,
    mut off_out: Option<&mut i64>,
    len: i64,
    mut flags: u32,
    hook: Option<SpliceHook<'_>>,
) -> i64 {
    let (Some(fin), Some(fout)) = (files.get(in_file), files.get(out_file)) else {
        return -EBADF as i64;
    };
    if fin.f_mode & FMODE_READ == 0 || fout.f_mode & FMODE_WRITE == 0 {
        return -EBADF as i64;
    }
    let ipipe = is_pipe(inodes, fin.f_inode);
    let opipe = is_pipe(inodes, fout.f_inode);
    if ipipe && opipe {
        if off_in.is_some() || off_out.is_some() {
            return -ESPIPE as i64;
        }
        if in_file == out_file {
            return -EINVAL as i64;
        }
        if fin.f_flags & O_NONBLOCK != 0 || fout.f_flags & O_NONBLOCK != 0 {
            flags |= SPLICE_F_NONBLOCK;
        }
        if pipes[in_file].is_none() || pipes[out_file].is_none() {
            return -ENOSYS as i64;
        }
        // Take both rings out to get two
        // disjoint mutable borrows.
        let mut ip = pipes[in_file].take().unwrap();
        let mut op = pipes[out_file].take().unwrap();
        let ret = splice_pipe_to_pipe(&mut ip, &mut op, len.max(0) as u64, flags);
        pipes[in_file] = Some(ip);
        pipes[out_file] = Some(op);
        return ret;
    }
    if ipipe {
        if off_in.is_some() {
            return -ESPIPE as i64;
        }
        let mut offset = if let Some(o) = &mut off_out {
            if fout.f_mode & FMODE_PWRITE == 0 {
                return -EINVAL as i64;
            }
            **o
        } else {
            fout.f_pos
        };
        if fout.f_flags & O_APPEND != 0 {
            return -EINVAL as i64;
        }
        let ret = rw_verify_area(WRITE, Some(offset), len, false);
        if ret != 0 {
            return ret as i64;
        }
        if fin.f_flags & O_NONBLOCK != 0 {
            flags |= SPLICE_F_NONBLOCK;
        }
        let Some(p) = &mut pipes[in_file] else {
            return -ENOSYS as i64;
        };
        let ret = do_splice_from(p, &mut offset, len, flags, hook);
        if let Some(o) = &mut off_out {
            **o = offset;
        } else if ret >= 0 {
            files.get_mut(out_file).unwrap().f_pos = offset;
        }
        return ret;
    }
    if opipe {
        if off_out.is_some() {
            return -ESPIPE as i64;
        }
        let mut offset = if let Some(o) = &mut off_in {
            if fin.f_mode & FMODE_PREAD == 0 {
                return -EINVAL as i64;
            }
            **o
        } else {
            fin.f_pos
        };
        let ret = rw_verify_area(READ, Some(offset), len, false);
        if ret != 0 {
            return ret as i64;
        }
        if fout.f_flags & O_NONBLOCK != 0 {
            flags |= SPLICE_F_NONBLOCK;
        }
        let Some(p) = &mut pipes[out_file] else {
            return -ENOSYS as i64;
        };
        let ret = splice_file_to_pipe(p, &mut offset, len, flags, hook);
        if let Some(o) = &mut off_in {
            **o = offset;
        } else if ret >= 0 {
            files.get_mut(in_file).unwrap().f_pos = offset;
        }
        return ret;
    }
    -EINVAL as i64
}
