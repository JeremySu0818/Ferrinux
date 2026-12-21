//! `ksys_read` / `ksys_write` / `ksys_pread64` /
//! `ksys_pwrite64` host cells (fs/read_write.c).

use fs_core::ksys::*;
use fs_core::open::FileTable;
use fs_core::{
    FMODE_CAN_READ, FMODE_CAN_WRITE, FMODE_PREAD, FMODE_PWRITE, FMODE_READ, FMODE_WRITE,
};

fn file(files: &mut FileTable, mode: u32, f_pos: i64) -> usize {
    let f = files.alloc_empty_file(0).unwrap();
    files.get_mut(f).unwrap().f_mode = mode;
    files.get_mut(f).unwrap().f_pos = f_pos;
    f
}

#[test]
fn ksys_read_write_f_pos_writeback() {
    let mut files = FileTable::default();
    let f = file(&mut files, FMODE_READ | FMODE_CAN_READ, 10);
    let mut hook = |count: i64, pos: &mut i64| -> i64 {
        *pos += count;
        count
    };
    assert_eq!(
        ksys_read(&mut files, f, 4, true, true, false, Some(&mut hook)),
        4
    );
    assert_eq!(files.get(f).unwrap().f_pos, 14);
    // Non-seekable: f_pos untouched.
    assert_eq!(
        ksys_read(&mut files, f, 4, false, true, false, Some(&mut hook)),
        4
    );
    assert_eq!(files.get(f).unwrap().f_pos, 14);
    // Unknown fd: -EBADF.
    assert_eq!(
        ksys_read(&mut files, 999, 4, true, true, false, Some(&mut hook)),
        -9
    );
    // Write mirror.
    let wf = file(&mut files, FMODE_WRITE | FMODE_CAN_WRITE, 0);
    assert_eq!(
        ksys_write(&mut files, wf, 5, true, true, false, Some(&mut hook)),
        5
    );
    assert_eq!(files.get(wf).unwrap().f_pos, 5);
    // Failed read: no writeback.
    let mut bad = |_count: i64, _pos: &mut i64| -> i64 { -5 };
    assert_eq!(
        ksys_read(&mut files, f, 4, true, true, false, Some(&mut bad)),
        -5
    );
    assert_eq!(files.get(f).unwrap().f_pos, 14);
}

#[test]
fn ksys_pread_pwrite_gates() {
    let mut files = FileTable::default();
    // No FMODE_PREAD: -ESPIPE.
    let f = file(&mut files, FMODE_READ | FMODE_CAN_READ, 10);
    let mut hook = |count: i64, pos: &mut i64| -> i64 {
        *pos += count;
        count
    };
    assert_eq!(
        ksys_pread64(&mut files, f, 4, 100, true, false, Some(&mut hook)),
        -29
    );
    // Negative position: -EINVAL (checked before the fd).
    assert_eq!(
        ksys_pread64(&mut files, 999, 4, -1, true, false, Some(&mut hook)),
        -22
    );
    // Unknown fd: -EBADF.
    assert_eq!(
        ksys_pread64(&mut files, 999, 4, 0, true, false, Some(&mut hook)),
        -9
    );
    // With FMODE_PREAD: reads at the given position,
    // f_pos untouched.
    let pf = file(&mut files, FMODE_READ | FMODE_CAN_READ | FMODE_PREAD, 10);
    assert_eq!(
        ksys_pread64(&mut files, pf, 4, 100, true, false, Some(&mut hook)),
        4
    );
    assert_eq!(files.get(pf).unwrap().f_pos, 10);
    // Write mirror: no FMODE_PWRITE -> -ESPIPE.
    let wf = file(&mut files, FMODE_WRITE | FMODE_CAN_WRITE, 0);
    assert_eq!(
        ksys_pwrite64(&mut files, wf, 4, 0, true, false, Some(&mut hook)),
        -29
    );
    let pwf = file(&mut files, FMODE_WRITE | FMODE_CAN_WRITE | FMODE_PWRITE, 0);
    assert_eq!(
        ksys_pwrite64(&mut files, pwf, 4, 7, true, false, Some(&mut hook)),
        4
    );
    assert_eq!(files.get(pwf).unwrap().f_pos, 0);
}
