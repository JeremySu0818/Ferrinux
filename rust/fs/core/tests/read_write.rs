//! `vfs_read` / `vfs_write` / `rw_verify_area` host
//! cells (fs/read_write.c:455, 556, 669).

use fs_core::open::{FileTable, O_RDONLY, O_RDWR, O_WRONLY};
use fs_core::read_write::*;
use fs_core::*;

fn mk_file(flags: u32, mode_extra: u32) -> (FileTable, usize) {
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(flags).unwrap();
    files.get_mut(h).unwrap().f_mode |= mode_extra;
    (files, h)
}

#[test]
fn rw_verify_area_rules() {
    assert_eq!(rw_verify_area(READ, Some(0), -1, false), -22);
    assert_eq!(rw_verify_area(READ, Some(-1), 10, false), -22);
    assert_eq!(rw_verify_area(READ, Some(-1), 10, true), -75);
    assert_eq!(rw_verify_area(READ, Some(-10), 5, true), 0);
    assert_eq!(rw_verify_area(READ, Some(-10), 10, true), -75);
    assert_eq!(rw_verify_area(READ, Some(i64::MAX - 5), 10, false), -22);
    assert_eq!(rw_verify_area(READ, Some(i64::MAX - 5), 10, true), 0);
    // Unsigned magnitude 2^63 exceeds every valid ssize_t count.
    assert_eq!(rw_verify_area(READ, Some(i64::MIN), 0, true), 0);
    assert_eq!(rw_verify_area(READ, Some(i64::MIN), 10, true), 0);
    assert_eq!(rw_verify_area(READ, Some(i64::MIN), i64::MAX, true), 0);
    assert_eq!(
        rw_verify_area(READ, Some(i64::MIN + 1), i64::MAX, true),
        -75
    );
    assert_eq!(rw_verify_area(READ, Some(i64::MIN), 0, false), -22);
    assert_eq!(rw_verify_area(READ, None, 10, false), 0);
    assert_eq!(rw_verify_area(WRITE, Some(100), 1000, false), 0);
}

#[test]
fn vfs_read_gates_and_dispatch() {
    // No FMODE_READ: -EBADF.
    let (mut files, h) = mk_file(O_WRONLY, 0);
    let mut pos = 0;
    assert_eq!(
        vfs_read(&mut files, h, 10, &mut pos, true, false, None, None),
        -9
    );
    // FMODE_READ but no CAN_READ: -EINVAL.
    let (mut files, h) = mk_file(O_RDONLY, 0);
    assert_eq!(
        vfs_read(&mut files, h, 10, &mut pos, true, false, None, None),
        -22
    );
    // access_ok failure: -EFAULT.
    let (mut files, h) = mk_file(O_RDONLY, FMODE_CAN_READ);
    assert_eq!(
        vfs_read(&mut files, h, 10, &mut pos, false, false, None, None),
        -14
    );
    // No hook at all: -EINVAL.
    assert_eq!(
        vfs_read(&mut files, h, 10, &mut pos, true, false, None, None),
        -22
    );
    // ->read runs and advances pos.
    let mut pos = 100;
    assert_eq!(
        vfs_read(
            &mut files,
            h,
            10,
            &mut pos,
            true,
            false,
            Some(&mut |count, p| {
                *p += count;
                count
            }),
            None
        ),
        10
    );
    assert_eq!(pos, 110);
    // ->read_iter fallback.
    assert_eq!(
        vfs_read(
            &mut files,
            h,
            4,
            &mut pos,
            true,
            false,
            None,
            Some(&mut |c, _| c)
        ),
        4
    );
    // Oversized count is clamped to MAX_RW_COUNT
    // (verify runs first, so use pos 0).
    let mut seen = 0;
    let mut pos0 = 0;
    assert_eq!(
        vfs_read(
            &mut files,
            h,
            i64::MAX,
            &mut pos0,
            true,
            false,
            Some(&mut |c, _| {
                seen = c;
                0
            }),
            None
        ),
        0
    );
    assert_eq!(seen, MAX_RW_COUNT);
}

#[test]
fn vfs_write_gates_and_dispatch() {
    let (mut files, h) = mk_file(O_RDONLY, 0);
    let mut pos = 0;
    assert_eq!(
        vfs_write(&mut files, h, 10, &mut pos, true, false, None, None),
        -9
    );
    let (mut files, h) = mk_file(O_RDWR, FMODE_CAN_WRITE);
    assert_eq!(
        vfs_write(&mut files, h, 10, &mut pos, false, false, None, None),
        -14
    );
    assert_eq!(
        vfs_write(
            &mut files,
            h,
            8,
            &mut pos,
            true,
            false,
            Some(&mut |c, p| {
                *p += c;
                c
            }),
            None
        ),
        8
    );
    assert_eq!(pos, 8);
    // Write-only file without CAN_WRITE: -EINVAL.
    let (mut files, h) = mk_file(O_WRONLY, 0);
    assert_eq!(
        vfs_write(&mut files, h, 8, &mut pos, true, false, None, None),
        -22
    );
    // Negative pos without unsigned offsets: -EINVAL.
    let mut pos = -5;
    assert_eq!(
        vfs_write(&mut files, h, 8, &mut pos, true, false, None, None),
        -22
    );
}

#[test]
fn pinned_lp64_range_arithmetic() {
    let cases = include_str!("../../../../docs/evidence/vfs-range/reference.txt");
    assert_eq!(cases.lines().count(), 144);
    for line in cases.lines() {
        let mut fields = line.split_whitespace();
        let flag = fields.next().unwrap() == "1";
        let pos = fields.next().unwrap().parse().unwrap();
        let count = fields.next().unwrap().parse::<u64>().unwrap() as i64;
        let expected: i32 = fields.next().unwrap().parse().unwrap();
        assert_eq!(
            rw_verify_area(READ, Some(pos), count, flag),
            expected,
            "{line}"
        );
    }
}
