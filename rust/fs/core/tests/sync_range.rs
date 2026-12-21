//! `sync_file_range` host cells (fs/sync.c:222).

use std::cell::RefCell;

use fs_core::dentry::DentryTable;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::open::FileTable;
use fs_core::sync_range::*;
use fs_core::*;

fn world(mode: u32) -> (InodeTable, DentryTable, FileTable, usize) {
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut files = FileTable::default();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let ino = inodes.new_inode(0).unwrap();
    inodes.get_mut(ino).unwrap().i_mode = mode;
    let d = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(d, ino);
    let f = files.alloc_empty_file(0).unwrap();
    files.get_mut(f).unwrap().f_path = Path { mnt: 0, dentry: d };
    (inodes, dentries, files, f)
}

fn ops<'a>(
    wait: &'a mut dyn FnMut(i64, i64) -> i32,
    write_and_wait: &'a mut dyn FnMut(i64, i64) -> i32,
    flush: &'a mut dyn FnMut(i64, i64) -> i32,
) -> SyncRangeOps<'a> {
    SyncRangeOps {
        wait,
        write_and_wait,
        flush,
    }
}

#[test]
fn sync_range_validation() {
    let (inodes, dentries, files, f) = world(S_IFREG | 0o644);
    let mut wait = |_: i64, _: i64| 0;
    let mut ww = |_: i64, _: i64| 0;
    let mut flush = |_: i64, _: i64| 0;
    // Bad flag: -EINVAL.
    assert_eq!(
        sync_file_range(
            &files,
            &dentries,
            &inodes,
            f,
            0,
            10,
            0x8,
            &mut ops(&mut wait, &mut ww, &mut flush)
        ),
        -22
    );
    // Negative offset: -EINVAL.
    assert_eq!(
        sync_file_range(
            &files,
            &dentries,
            &inodes,
            f,
            -1,
            10,
            0,
            &mut ops(&mut wait, &mut ww, &mut flush)
        ),
        -22
    );
    // Unknown fd: -EBADF.
    assert_eq!(
        sync_file_range(
            &files,
            &dentries,
            &inodes,
            999,
            0,
            10,
            0,
            &mut ops(&mut wait, &mut ww, &mut flush)
        ),
        -9
    );
    // FIFO: -ESPIPE.
    let (inodes, dentries, files, f) = world(S_IFIFO | 0o644);
    assert_eq!(
        sync_file_range(
            &files,
            &dentries,
            &inodes,
            f,
            0,
            10,
            0,
            &mut ops(&mut wait, &mut ww, &mut flush)
        ),
        -29
    );
}

#[test]
fn sync_range_sequencing() {
    let (inodes, dentries, files, f) = world(S_IFREG | 0o644);
    let calls = RefCell::new(Vec::<&'static str>::new());
    let ranges = RefCell::new(Vec::<(i64, i64)>::new());
    let mut wait = |o: i64, e: i64| -> i32 {
        calls.borrow_mut().push("wait");
        ranges.borrow_mut().push((o, e));
        0
    };
    let mut ww = |o: i64, e: i64| -> i32 {
        calls.borrow_mut().push("ww");
        ranges.borrow_mut().push((o, e));
        0
    };
    let mut flush = |o: i64, e: i64| -> i32 {
        calls.borrow_mut().push("flush");
        ranges.borrow_mut().push((o, e));
        0
    };
    // WRITE_AND_WAIT: wait, write_and_wait, wait; endbyte inclusive.
    assert_eq!(
        sync_file_range(
            &files,
            &dentries,
            &inodes,
            f,
            10,
            20,
            SYNC_FILE_RANGE_WRITE_AND_WAIT,
            &mut ops(&mut wait, &mut ww, &mut flush)
        ),
        0
    );
    assert_eq!(*calls.borrow(), vec!["wait", "ww", "wait"]);
    assert_eq!(*ranges.borrow(), vec![(10, 29), (10, 29), (10, 29)]);
    // WRITE alone: flush only.
    calls.borrow_mut().clear();
    ranges.borrow_mut().clear();
    assert_eq!(
        sync_file_range(
            &files,
            &dentries,
            &inodes,
            f,
            0,
            5,
            SYNC_FILE_RANGE_WRITE,
            &mut ops(&mut wait, &mut ww, &mut flush)
        ),
        0
    );
    assert_eq!(*calls.borrow(), vec!["flush"]);
    assert_eq!(*ranges.borrow(), vec![(0, 4)]);
    // nbytes 0: endbyte is LLONG_MAX.
    ranges.borrow_mut().clear();
    assert_eq!(
        sync_file_range(
            &files,
            &dentries,
            &inodes,
            f,
            3,
            0,
            SYNC_FILE_RANGE_WAIT_AFTER,
            &mut ops(&mut wait, &mut ww, &mut flush)
        ),
        0
    );
    assert_eq!(*ranges.borrow(), vec![(3, i64::MAX)]);
    // A failing wait-before stops the sequence.
    let mut bad_wait = |_: i64, _: i64| -> i32 { -5 };
    assert_eq!(
        sync_file_range(
            &files,
            &dentries,
            &inodes,
            f,
            0,
            5,
            SYNC_FILE_RANGE_WRITE_AND_WAIT,
            &mut ops(&mut bad_wait, &mut ww, &mut flush)
        ),
        -5
    );
}

#[test]
fn ksys_sync_file_range_fd_lookup() {
    let (inodes, dentries, files, f) = world(S_IFREG | 0o644);
    let mut fds = FdTable::default();
    let fd = fds.alloc_fd(3).unwrap();
    fds.install(fd, f, false).unwrap();
    let mut wait = |_: i64, _: i64| 0;
    let mut ww = |_: i64, _: i64| 0;
    let mut flush = |_: i64, _: i64| 0;
    assert_eq!(
        ksys_sync_file_range(
            &fds,
            &files,
            &dentries,
            &inodes,
            fd,
            0,
            5,
            SYNC_FILE_RANGE_WAIT_AFTER,
            &mut ops(&mut wait, &mut ww, &mut flush)
        ),
        0
    );
    let mut files = files;
    files.get_mut(f).unwrap().f_mode = FMODE_PATH | FMODE_OPENED;
    assert_eq!(
        ksys_sync_file_range(
            &fds,
            &files,
            &dentries,
            &inodes,
            fd,
            -1,
            5,
            !0,
            &mut ops(&mut wait, &mut ww, &mut flush)
        ),
        -EBADF
    );
    // Unknown fd: -EBADF.
    assert_eq!(
        ksys_sync_file_range(
            &fds,
            &files,
            &dentries,
            &inodes,
            42,
            0,
            5,
            0,
            &mut ops(&mut wait, &mut ww, &mut flush)
        ),
        -9
    );
}
