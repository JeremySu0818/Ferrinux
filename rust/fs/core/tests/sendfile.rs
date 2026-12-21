//! `do_sendfile` host cells (fs/read_write.c:1305).

use fs_core::inode::InodeTable;
use fs_core::open::{FileTable, O_RDONLY, O_WRONLY};
use fs_core::sendfile::do_sendfile;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

fn reg_file(inodes: &mut InodeTable, sb: usize) -> usize {
    let i = inodes.alloc_inode(sb).unwrap();
    let o = inodes.get_mut(i).unwrap();
    o.i_mode = S_IFREG | 0o644;
    i
}

fn open_file(files: &mut FileTable, inode: usize, flags: u32) -> usize {
    let f = files.alloc_empty_file(flags).unwrap();
    files.get_mut(f).unwrap().f_inode = inode;
    f
}

fn setup() -> (FileTable, FileSystemRegistry, InodeTable) {
    let mut sbs = FileSystemRegistry::default();
    sbs.sget(b"testfs", 0, |sb| sb.s_maxbytes = 1000).unwrap();
    let inodes = InodeTable::default();
    let files = FileTable::default();
    (files, sbs, inodes)
}

#[test]
fn sendfile_gates_and_positions() {
    let (mut files, sbs, mut inodes) = setup();
    let sb = sbs.superblocks.iter().position(|s| s.is_some()).unwrap();
    let src = reg_file(&mut inodes, sb);
    let dst = reg_file(&mut inodes, sb);
    let fin = open_file(&mut files, src, O_RDONLY);
    let fout = open_file(&mut files, dst, O_WRONLY);
    // Transfer via f_pos: positions advance.
    files.get_mut(fin).unwrap().f_pos = 10;
    let ret = do_sendfile(
        &mut files,
        &sbs,
        &inodes,
        fout,
        fin,
        None,
        40,
        0,
        Some(&mut |p: &mut i64, o: &mut i64, _n: i64| {
            *p += 40;
            *o += 40;
            40
        }),
    );
    assert_eq!(ret, 40);
    assert_eq!(files.get(fin).unwrap().f_pos, 50);
    assert_eq!(files.get(fout).unwrap().f_pos, 40);
    // Explicit ppos without FMODE_PREAD: -ESPIPE.
    let mut p: i64 = 0;
    assert_eq!(
        do_sendfile(
            &mut files,
            &sbs,
            &inodes,
            fout,
            fin,
            Some(&mut p),
            10,
            0,
            None
        ),
        -29
    );
    // Grant FMODE_PREAD: ppos is used and advanced.
    files.get_mut(fin).unwrap().f_mode |= FMODE_PREAD;
    let ret = do_sendfile(
        &mut files,
        &sbs,
        &inodes,
        fout,
        fin,
        Some(&mut p),
        10,
        0,
        Some(&mut |pp: &mut i64, o: &mut i64, _n: i64| {
            *pp += 10;
            *o += 10;
            10
        }),
    );
    assert_eq!(ret, 10);
    assert_eq!(p, 10);
    assert_eq!(files.get(fin).unwrap().f_pos, 50);
    // Input without FMODE_READ: -EBADF.
    let fin_w = open_file(&mut files, src, O_WRONLY);
    assert_eq!(
        do_sendfile(&mut files, &sbs, &inodes, fout, fin_w, None, 10, 0, None),
        -9
    );
    // Output without FMODE_WRITE: -EBADF.
    let fout_r = open_file(&mut files, dst, O_RDONLY);
    assert_eq!(
        do_sendfile(&mut files, &sbs, &inodes, fout_r, fin, None, 10, 0, None),
        -9
    );
    // Unknown fd: -EBADF.
    assert_eq!(
        do_sendfile(&mut files, &sbs, &inodes, fout, 99, None, 10, 0, None),
        -9
    );
    // No hook: -ENOSYS.
    assert_eq!(
        do_sendfile(&mut files, &sbs, &inodes, fout, fin, None, 10, 0, None),
        -38
    );
}

#[test]
fn sendfile_max_cap() {
    let (mut files, sbs, mut inodes) = setup();
    let sb = sbs.superblocks.iter().position(|s| s.is_some()).unwrap();
    let src = reg_file(&mut inodes, sb);
    let dst = reg_file(&mut inodes, sb);
    let fin = open_file(&mut files, src, O_RDONLY);
    let fout = open_file(&mut files, dst, O_WRONLY);
    // max = 1000 (s_maxbytes): count shortened.
    let mut seen = 0i64;
    let ret = do_sendfile(
        &mut files,
        &sbs,
        &inodes,
        fout,
        fin,
        None,
        2000,
        0,
        Some(&mut |p: &mut i64, o: &mut i64, n: i64| {
            seen = n;
            *p += n;
            *o += n;
            n
        }),
    );
    assert_eq!(ret, 1000);
    assert_eq!(seen, 1000);
    // pos at max with a positive count: -EOVERFLOW.
    files.get_mut(fin).unwrap().f_pos = 1000;
    assert_eq!(
        do_sendfile(&mut files, &sbs, &inodes, fout, fin, None, 10, 0, None),
        -75
    );
    // Explicit max of 50: shortened to 50.
    files.get_mut(fin).unwrap().f_pos = 0;
    let ret = do_sendfile(
        &mut files,
        &sbs,
        &inodes,
        fout,
        fin,
        None,
        100,
        50,
        Some(&mut |p: &mut i64, o: &mut i64, n: i64| {
            assert_eq!(n, 50);
            *p += n;
            *o += n;
            n
        }),
    );
    assert_eq!(ret, 50);
}
