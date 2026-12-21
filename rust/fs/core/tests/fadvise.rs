//! `generic_fadvise` host cells (mm/fadvise.c).

use fs_core::fadvise::*;
use fs_core::inode::InodeTable;
use fs_core::open::{FileTable, O_RDWR};
use fs_core::*;

fn open_file(files: &mut FileTable, inodes: &mut InodeTable, mode: u32) -> usize {
    let i = inodes.alloc_inode(1).unwrap();
    inodes.get_mut(i).unwrap().i_mode = mode;
    let f = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(f).unwrap().f_inode = i;
    f
}

#[test]
fn fadvise_flag_and_ra_effects() {
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let f = open_file(&mut files, &mut inodes, S_IFREG | 0o644);
    assert_eq!(
        generic_fadvise(&mut files, &inodes, f, 0, 100, POSIX_FADV_RANDOM, 16, false),
        0
    );
    assert_ne!(files.get(f).unwrap().f_mode & FMODE_RANDOM, 0);
    assert_eq!(
        generic_fadvise(
            &mut files,
            &inodes,
            f,
            0,
            100,
            POSIX_FADV_SEQUENTIAL,
            16,
            false
        ),
        0
    );
    assert_eq!(files.get(f).unwrap().f_mode & FMODE_RANDOM, 0);
    assert_eq!(files.get(f).unwrap().ra_pages, 32);
    assert_eq!(
        generic_fadvise(
            &mut files,
            &inodes,
            f,
            0,
            100,
            POSIX_FADV_NOREUSE,
            16,
            false
        ),
        0
    );
    assert_ne!(files.get(f).unwrap().f_mode & FMODE_NOREUSE, 0);
    assert_eq!(
        generic_fadvise(&mut files, &inodes, f, 0, 100, POSIX_FADV_NORMAL, 16, false),
        0
    );
    assert_eq!(
        files.get(f).unwrap().f_mode & (FMODE_RANDOM | FMODE_NOREUSE),
        0
    );
    assert_eq!(files.get(f).unwrap().ra_pages, 16);
    // Regression: FMODE_RANDOM (1<<12) / FMODE_NOREUSE
    // (1<<23) must not alias FMODE_CAN_READ (1<<17) /
    // FMODE_CAN_WRITE (1<<18); NORMAL keeps both.
    files.get_mut(f).unwrap().f_mode |= FMODE_CAN_READ | FMODE_CAN_WRITE;
    assert_eq!(
        generic_fadvise(&mut files, &inodes, f, 0, 100, POSIX_FADV_NORMAL, 16, false),
        0
    );
    assert_eq!(
        files.get(f).unwrap().f_mode & (FMODE_CAN_READ | FMODE_CAN_WRITE),
        FMODE_CAN_READ | FMODE_CAN_WRITE
    );
    // WILLNEED / DONTNEED validate and succeed.
    assert_eq!(
        generic_fadvise(
            &mut files,
            &inodes,
            f,
            0,
            100,
            POSIX_FADV_WILLNEED,
            16,
            false
        ),
        0
    );
    assert_eq!(
        generic_fadvise(
            &mut files,
            &inodes,
            f,
            0,
            100,
            POSIX_FADV_DONTNEED,
            16,
            false
        ),
        0
    );
    // Unknown advice: -EINVAL.
    assert_eq!(
        generic_fadvise(&mut files, &inodes, f, 0, 100, 99, 16, false),
        -22
    );
    // Negative offset / len: -EINVAL.
    assert_eq!(
        generic_fadvise(
            &mut files,
            &inodes,
            f,
            -1,
            100,
            POSIX_FADV_NORMAL,
            16,
            false
        ),
        -22
    );
    assert_eq!(
        generic_fadvise(&mut files, &inodes, f, 0, -1, POSIX_FADV_NORMAL, 16, false),
        -22
    );
}

#[test]
fn fadvise_fifo_and_no_cache() {
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let f = open_file(&mut files, &mut inodes, S_IFIFO | 0o644);
    assert_eq!(
        generic_fadvise(&mut files, &inodes, f, 0, 1, POSIX_FADV_NORMAL, 16, false),
        -29
    );
    // DAX / noop bdi: known advice accepted, ignored.
    let r = open_file(&mut files, &mut inodes, S_IFREG | 0o644);
    assert_eq!(
        generic_fadvise(&mut files, &inodes, r, 0, 1, POSIX_FADV_RANDOM, 16, true),
        0
    );
    assert_eq!(files.get(r).unwrap().f_mode & FMODE_RANDOM, 0);
    assert_eq!(
        generic_fadvise(&mut files, &inodes, r, 0, 1, 99, 16, true),
        -22
    );
}
