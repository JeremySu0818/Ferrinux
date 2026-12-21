//! `do_splice` / pipe-ring host cells (fs/splice.c).

use fs_core::inode::InodeTable;
use fs_core::open::{FileTable, O_RDONLY, O_RDWR, O_WRONLY};
use fs_core::splice::*;
use fs_core::*;

fn fifo(inodes: &mut InodeTable) -> usize {
    let i = inodes.alloc_inode(1).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFIFO | 0o644;
    i
}

fn reg(inodes: &mut InodeTable) -> usize {
    let i = inodes.alloc_inode(1).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFREG | 0o644;
    i
}

fn open_file(files: &mut FileTable, inode: usize, flags: u32) -> usize {
    let f = files.alloc_empty_file(flags).unwrap();
    files.get_mut(f).unwrap().f_inode = inode;
    f
}

#[test]
fn pipe_to_pipe_moves_and_splits() {
    let mut ip = Pipe {
        readers: 1,
        writers: 1,
        ..Default::default()
    };
    let mut op = Pipe {
        readers: 1,
        writers: 1,
        ..Default::default()
    };
    ip.push(PipeBuf {
        len: 100,
        offset: 0,
    })
    .unwrap();
    ip.push(PipeBuf {
        len: 50,
        offset: 100,
    })
    .unwrap();
    // Move 120: whole first buffer + 20 of the second.
    assert_eq!(splice_pipe_to_pipe(&mut ip, &mut op, 120, 0), 120);
    assert_eq!(op.len_bytes(), 120);
    assert_eq!(ip.len_bytes(), 30);
    assert_eq!(ip.bufs[ip.head % PIPE_BUFFERS].unwrap().len, 30);
    assert_eq!(ip.bufs[ip.head % PIPE_BUFFERS].unwrap().offset, 120);
    // Empty source with NONBLOCK: -EAGAIN.
    let mut empty = Pipe::default();
    assert_eq!(
        splice_pipe_to_pipe(&mut empty, &mut op, 10, SPLICE_F_NONBLOCK),
        -11
    );
    // Output with no readers: -EPIPE.
    let mut noread = Pipe {
        ..Default::default()
    };
    assert_eq!(splice_pipe_to_pipe(&mut ip, &mut noread, 10, 0), -32);
}

#[test]
fn do_splice_dispatch_gates() {
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let p_in = fifo(&mut inodes);
    let p_out = fifo(&mut inodes);
    let r = reg(&mut inodes);
    let fin = open_file(&mut files, p_in, O_RDONLY);
    let fout = open_file(&mut files, p_out, O_WRONLY);
    let freg = open_file(&mut files, r, O_WRONLY);
    let mut pipes: [Option<Pipe>; 32] = core::array::from_fn(|_| None);
    pipes[fin] = Some(Pipe {
        readers: 1,
        writers: 1,
        ..Default::default()
    });
    pipes[fout] = Some(Pipe {
        readers: 1,
        writers: 1,
        ..Default::default()
    });
    // Pipe->pipe moves a buffer.
    pipes[fin]
        .as_mut()
        .unwrap()
        .push(PipeBuf { len: 10, offset: 0 })
        .unwrap();
    assert_eq!(
        do_splice(&mut files, &inodes, &mut pipes, fin, None, fout, None, 10, 0, None),
        10
    );
    assert_eq!(pipes[fout].as_ref().unwrap().len_bytes(), 10);
    // Explicit offsets on pipes: -ESPIPE.
    let mut o: i64 = 0;
    assert_eq!(
        do_splice(
            &mut files,
            &inodes,
            &mut pipes,
            fin,
            Some(&mut o),
            fout,
            None,
            10,
            0,
            None
        ),
        -29
    );
    // Self-splice (read/write file): -EINVAL.
    let frw = open_file(&mut files, p_in, O_RDWR);
    pipes[frw] = Some(Pipe {
        readers: 1,
        writers: 1,
        ..Default::default()
    });
    assert_eq!(
        do_splice(&mut files, &inodes, &mut pipes, frw, None, frw, None, 10, 0, None),
        -22
    );
    // Regular -> regular: -EINVAL.
    let freg_r = open_file(&mut files, r, O_RDONLY);
    assert_eq!(
        do_splice(&mut files, &inodes, &mut pipes, freg_r, None, freg, None, 10, 0, None),
        -22
    );
    // Output without FMODE_WRITE: -EBADF.
    let fout_r = open_file(&mut files, p_out, O_RDONLY);
    assert_eq!(
        do_splice(&mut files, &inodes, &mut pipes, fin, None, fout_r, None, 10, 0, None),
        -9
    );
    // File -> pipe via hook.
    let mut seen = 0i64;
    assert_eq!(
        do_splice(
            &mut files,
            &inodes,
            &mut pipes,
            freg_r,
            None,
            fout,
            None,
            8,
            0,
            Some(&mut |n: i64| {
                seen = n;
                n
            })
        ),
        8
    );
    assert_eq!(seen, 8);
    assert_eq!(pipes[fout].as_ref().unwrap().len_bytes(), 18);
    // Pipe -> file via hook drains the pipe.
    pipes[fin]
        .as_mut()
        .unwrap()
        .push(PipeBuf { len: 10, offset: 0 })
        .unwrap();
    let ret = do_splice(
        &mut files,
        &inodes,
        &mut pipes,
        fin,
        None,
        freg,
        None,
        100,
        SPLICE_F_NONBLOCK,
        Some(&mut |n: i64| n),
    );
    assert_eq!(ret, 10);
    assert_eq!(pipes[fin].as_ref().unwrap().len_bytes(), 0);
    assert_eq!(files.get(freg).unwrap().f_pos, 10);
}

#[test]
fn splice_file_to_pipe_full_and_empty() {
    let mut pipe = Pipe {
        readers: 1,
        writers: 1,
        ..Default::default()
    };
    let mut off: i64 = 0;
    // No hook: -ENOSYS.
    assert_eq!(splice_file_to_pipe(&mut pipe, &mut off, 10, 0, None), -38);
    assert_eq!(
        splice_file_to_pipe(&mut pipe, &mut off, 10, 0, Some(&mut |n: i64| n)),
        10
    );
    assert_eq!(off, 10);
    // Fill the ring (one buffer already in), then
    // a full pipe: -EAGAIN.
    for _ in 0..PIPE_BUFFERS - 1 {
        pipe.push(PipeBuf { len: 1, offset: 0 }).unwrap();
    }
    assert_eq!(
        splice_file_to_pipe(
            &mut pipe,
            &mut off,
            10,
            SPLICE_F_NONBLOCK,
            Some(&mut |n: i64| n)
        ),
        -11
    );
    // do_splice_from on an empty pipe with writers: -EAGAIN.
    let mut empty = Pipe {
        writers: 1,
        ..Default::default()
    };
    assert_eq!(
        do_splice_from(
            &mut empty,
            &mut off,
            10,
            SPLICE_F_NONBLOCK,
            Some(&mut |n: i64| n)
        ),
        -11
    );
    // No writers: 0.
    let mut drained = Pipe::default();
    assert_eq!(do_splice_from(&mut drained, &mut off, 10, 0, None), 0);
}
