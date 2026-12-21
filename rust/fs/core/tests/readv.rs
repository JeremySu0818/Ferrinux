//! `do_loop_readv_writev` host cells
//! (fs/read_write.c:840), over the landed
//! `vfs_read` / `vfs_write` gates.

use fs_core::open::FileTable;
use fs_core::readv::*;
use fs_core::{FMODE_CAN_READ, FMODE_CAN_WRITE, FMODE_READ, FMODE_WRITE};

fn file(files: &mut FileTable, mode: u32) -> usize {
    let f = files.alloc_empty_file(0).unwrap();
    files.get_mut(f).unwrap().f_mode = mode;
    f
}

#[test]
fn loop_reads_all_segments() {
    let mut files = FileTable::default();
    let f = file(&mut files, FMODE_READ | FMODE_CAN_READ);
    let mut pos = 10;
    let mut hook = |count: i64, pos: &mut i64| -> i64 {
        *pos += count;
        count
    };
    let ret = do_loop_readv_writev(
        &mut files,
        f,
        &[(0x1000, 4), (0x2000, 6), (0x3000, 2)],
        &mut pos,
        true,
        0,
        true,
        false,
        Some(&mut hook),
    );
    assert_eq!(ret, 12);
    assert_eq!(pos, 22);
}

#[test]
fn loop_short_transfer_stops() {
    let mut files = FileTable::default();
    let f = file(&mut files, FMODE_WRITE | FMODE_CAN_WRITE);
    let mut pos = 0;
    let mut calls = 0;
    let mut hook = |count: i64, pos: &mut i64| -> i64 {
        calls += 1;
        if calls == 1 {
            // Short: only half of the first segment.
            *pos += count / 2;
            count / 2
        } else {
            *pos += count;
            count
        }
    };
    let ret = do_loop_readv_writev(
        &mut files,
        f,
        &[(0x1000, 8), (0x2000, 8)],
        &mut pos,
        false,
        RWF_HIPRI,
        true,
        false,
        Some(&mut hook),
    );
    assert_eq!(ret, 4);
    assert_eq!(calls, 1); // second segment never attempted
}

#[test]
fn loop_error_semantics() {
    let mut files = FileTable::default();
    let f = file(&mut files, FMODE_READ | FMODE_CAN_READ);
    let mut pos = 0;
    let mut calls = 0;
    let mut hook = |count: i64, pos: &mut i64| -> i64 {
        calls += 1;
        if calls == 1 {
            *pos += count;
            count
        } else {
            -5 // -EIO on the second segment
        }
    };
    // Partial success then error: the byte count wins.
    let ret = do_loop_readv_writev(
        &mut files,
        f,
        &[(0x1000, 4), (0x2000, 4)],
        &mut pos,
        true,
        0,
        true,
        false,
        Some(&mut hook),
    );
    assert_eq!(ret, 4);
    // Error on the first segment: the error is returned.
    let mut hook = |_count: i64, _pos: &mut i64| -> i64 { -5 };
    let ret = do_loop_readv_writev(
        &mut files,
        f,
        &[(0x1000, 4)],
        &mut pos,
        true,
        0,
        true,
        false,
        Some(&mut hook),
    );
    assert_eq!(ret, -5);
}

#[test]
fn loop_flag_gate_and_mode_gates() {
    let mut files = FileTable::default();
    let f = file(&mut files, FMODE_READ | FMODE_CAN_READ);
    let mut pos = 0;
    // Non-HIPRI flags: -EOPNOTSUPP.
    let mut hook = |count: i64, pos: &mut i64| -> i64 {
        *pos += count;
        count
    };
    assert_eq!(
        do_loop_readv_writev(
            &mut files,
            f,
            &[(0x1000, 4)],
            &mut pos,
            true,
            0x2, // RWF_DSYNC
            true,
            false,
            Some(&mut hook)
        ),
        -95
    );
    // Write on a read-only file: -EBADF from vfs_write.
    assert_eq!(
        do_loop_readv_writev(
            &mut files,
            f,
            &[(0x1000, 4)],
            &mut pos,
            false,
            0,
            true,
            false,
            Some(&mut hook)
        ),
        -9
    );
    // Empty segment list: 0.
    assert_eq!(
        do_loop_readv_writev(
            &mut files,
            f,
            &[],
            &mut pos,
            true,
            0,
            true,
            false,
            Some(&mut hook)
        ),
        0
    );
}
