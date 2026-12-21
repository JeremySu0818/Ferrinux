//! `vfs_copy_file_range` host cells (fs/read_write.c:1557).

use fs_core::copy_file_range::*;
use fs_core::inode::InodeTable;
use fs_core::open::{FileTable, O_APPEND, O_RDONLY, O_WRONLY};
use fs_core::*;

fn reg_file(inodes: &mut InodeTable, sb: usize, size: i64) -> usize {
    let i = inodes.alloc_inode(sb).unwrap();
    let o = inodes.get_mut(i).unwrap();
    o.i_mode = S_IFREG | 0o644;
    o.i_size = size;
    i
}

fn open_file(files: &mut FileTable, inode: usize, flags: u32) -> usize {
    let f = files.alloc_empty_file(flags).unwrap();
    files.get_mut(f).unwrap().f_inode = inode;
    f
}

#[test]
fn copy_gates_and_eof_shortening() {
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let src = reg_file(&mut inodes, 1, 100);
    let dst = reg_file(&mut inodes, 1, 0);
    let fin = open_file(&mut files, src, O_RDONLY);
    let fout = open_file(&mut files, dst, O_WRONLY);
    let mut seen: i64 = -1;
    let ret = vfs_copy_file_range(
        &files,
        &inodes,
        fin,
        0,
        fout,
        0,
        40,
        0,
        0,
        0,
        Some(&mut |n: i64| {
            seen = n;
            n
        }),
    );
    assert_eq!(ret, 40);
    assert_eq!(seen, 40);
    // Shortened to EOF: only 60 bytes remain from pos 40.
    let ret = vfs_copy_file_range(
        &files,
        &inodes,
        fin,
        40,
        fout,
        0,
        1000,
        0,
        0,
        0,
        Some(&mut |n: i64| n),
    );
    assert_eq!(ret, 60);
    // Past EOF: 0, hook not called.
    let ret = vfs_copy_file_range(&files, &inodes, fin, 100, fout, 0, 10, 0, 0, 0, None);
    assert_eq!(ret, 0);
    // Unknown flag: -EINVAL.
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fin, 0, fout, 0, 10, 0x2, 0, 0, None),
        -22
    );
    // Cross-sb without a copy op: -EXDEV.
    let dst2 = reg_file(&mut inodes, 2, 0);
    let fout2 = open_file(&mut files, dst2, O_WRONLY);
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fin, 0, fout2, 0, 10, 0, 0, 0, None),
        -18
    );
    // Cross-sb with matching ops: hook runs.
    assert_eq!(
        vfs_copy_file_range(
            &files,
            &inodes,
            fin,
            0,
            fout2,
            0,
            10,
            0,
            5,
            5,
            Some(&mut |n: i64| n)
        ),
        10
    );
    // Cross-sb with mismatched ops: -EXDEV.
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fin, 0, fout2, 0, 10, 0, 5, 6, None),
        -18
    );
    // SPLICE allows cross-sb.
    assert_eq!(
        vfs_copy_file_range(
            &files,
            &inodes,
            fin,
            0,
            fout2,
            0,
            10,
            COPY_FILE_SPLICE,
            0,
            0,
            Some(&mut |n: i64| n)
        ),
        10
    );
    // Immutable destination: -EPERM.
    inodes.get_mut(dst).unwrap().i_flags |= S_IMMUTABLE;
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fin, 0, fout, 0, 10, 0, 0, 0, None),
        -1
    );
    inodes.get_mut(dst).unwrap().i_flags &= !S_IMMUTABLE;
    // Swapfile source: -ETXTBSY.
    inodes.get_mut(src).unwrap().is_swapfile = true;
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fin, 0, fout, 0, 10, 0, 0, 0, None),
        -26
    );
    inodes.get_mut(src).unwrap().is_swapfile = false;
    // No hook: -ENOSYS.
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fin, 0, fout, 0, 10, 0, 0, 0, None),
        -38
    );
}

#[test]
fn copy_mode_and_overlap_gates() {
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let src = reg_file(&mut inodes, 1, 100);
    let fin = open_file(&mut files, src, O_RDONLY);
    // Destination opened without FMODE_WRITE: -EBADF.
    let fout_ro = open_file(&mut files, src, O_RDONLY);
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fin, 0, fout_ro, 0, 10, 0, 0, 0, None),
        -9
    );
    // O_APPEND destination: -EBADF.
    let fout_app = open_file(&mut files, src, O_WRONLY | O_APPEND);
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fin, 0, fout_app, 0, 10, 0, 0, 0, None),
        -9
    );
    // Same-file overlap: -EINVAL.
    let fout = open_file(&mut files, src, O_WRONLY);
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fin, 10, fout, 20, 20, 0, 0, 0, None),
        -22
    );
    // Same-file non-overlapping: allowed.
    assert_eq!(
        vfs_copy_file_range(
            &files,
            &inodes,
            fin,
            40,
            fout,
            0,
            10,
            0,
            0,
            0,
            Some(&mut |n: i64| n)
        ),
        10
    );
    // Directory source: -EISDIR.
    let d = inodes.alloc_inode(1).unwrap();
    inodes.get_mut(d).unwrap().i_mode = S_IFDIR | 0o755;
    let fdir = open_file(&mut files, d, O_RDONLY);
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fdir, 0, fout, 0, 10, 0, 0, 0, None),
        -21
    );
    // Negative position: rw_verify_area -EINVAL.
    assert_eq!(
        vfs_copy_file_range(&files, &inodes, fin, -1, fout, 0, 10, 0, 0, 0, None),
        -22
    );
}
