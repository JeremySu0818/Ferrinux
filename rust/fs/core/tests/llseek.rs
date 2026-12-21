//! `vfs_llseek` / `default_llseek` /
//! `generic_file_llseek_size` host cells
//! (fs/read_write.c:104-389).

use fs_core::llseek::*;
use fs_core::open::{FileTable, O_RDWR};
use fs_core::*;

fn mk_file() -> (FileTable, usize) {
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(h).unwrap().f_mode |= FMODE_LSEEK;
    files.get_mut(h).unwrap().f_pos = 100;
    (files, h)
}

#[test]
fn must_set_pos_rules() {
    let mut off = 10;
    assert_eq!(must_set_pos(100, &mut off, SEEK_END, 500), 1);
    assert_eq!(off, 510);
    // SEEK_CUR (non-zero) leaves offset for the caller
    // to add f_pos.
    assert_eq!(must_set_pos(100, &mut off, SEEK_CUR, 500), 1);
    assert_eq!(off, 510);
    let mut off = 0;
    assert_eq!(must_set_pos(100, &mut off, SEEK_CUR, 500), 0);
    assert_eq!(off, 100);
    let mut off = 500;
    assert_eq!(must_set_pos(100, &mut off, SEEK_DATA, 500), -6);
    let mut off = 499;
    assert_eq!(must_set_pos(100, &mut off, SEEK_HOLE, 500), 1);
    assert_eq!(off, 500);
}

#[test]
fn generic_seek_positions() {
    let (mut files, h) = mk_file();
    // SEEK_END relative to eof.
    assert_eq!(
        generic_file_llseek_size(&mut files, h, 0, SEEK_END, 0x7fff_ffff, 500, false),
        500
    );
    assert_eq!(files.get(h).unwrap().f_pos, 500);
    // SEEK_CUR query returns f_pos without writing.
    assert_eq!(
        generic_file_llseek_size(&mut files, h, 0, SEEK_CUR, 0x7fff_ffff, 500, false),
        500
    );
    // SEEK_CUR relative.
    assert_eq!(
        generic_file_llseek_size(&mut files, h, -200, SEEK_CUR, 0x7fff_ffff, 500, false),
        300
    );
    // SEEK_SET past maxsize: -EINVAL.
    assert_eq!(
        generic_file_llseek_size(
            &mut files,
            h,
            0x8000_0000,
            SEEK_SET,
            0x7fff_ffff,
            500,
            false
        ),
        -22
    );
    // Negative SEEK_SET: -EINVAL (FOP_UNSIGNED_OFFSET clear).
    assert_eq!(
        generic_file_llseek_size(&mut files, h, -1, SEEK_SET, 0x7fff_ffff, 500, false),
        -22
    );
    // SEEK_DATA at eof: -ENXIO.
    assert_eq!(
        generic_file_llseek_size(&mut files, h, 500, SEEK_DATA, 0x7fff_ffff, 500, false),
        -6
    );
    // SEEK_HOLE returns eof.
    assert_eq!(
        generic_file_llseek_size(&mut files, h, 10, SEEK_HOLE, 0x7fff_ffff, 500, false),
        500
    );
}

#[test]
fn default_seek_positions() {
    let (mut files, h) = mk_file();
    assert_eq!(
        default_llseek(&mut files, h, -100, SEEK_END, 500, false),
        400
    );
    assert_eq!(files.get(h).unwrap().f_pos, 400);
    assert_eq!(default_llseek(&mut files, h, 0, SEEK_CUR, 500, false), 400);
    assert_eq!(
        default_llseek(&mut files, h, 500, SEEK_DATA, 500, false),
        -6
    );
    assert_eq!(default_llseek(&mut files, h, 0, SEEK_HOLE, 500, false), 500);
    // Negative result without unsigned offsets.
    assert_eq!(
        default_llseek(&mut files, h, -600, SEEK_END, 500, false),
        -22
    );
    // With unsigned offsets the negative position is kept.
    assert_eq!(
        default_llseek(&mut files, h, -600, SEEK_END, 500, true),
        -100
    );
    assert_eq!(files.get(h).unwrap().f_pos, -100);
}

#[test]
fn vfs_llseek_gate_and_hook() {
    let (mut files, h) = mk_file();
    assert_eq!(
        vfs_llseek(&mut files, h, 42, SEEK_SET, Some(&mut |off, _| off * 2)),
        84
    );
    assert_eq!(vfs_llseek(&mut files, h, 42, SEEK_SET, None), -22);
    // No FMODE_LSEEK: -ESPIPE.
    let mut files = FileTable::default();
    let h2 = files.alloc_empty_file(O_RDWR).unwrap();
    assert_eq!(
        vfs_llseek(&mut files, h2, 42, SEEK_SET, Some(&mut |off, _| off)),
        -29
    );
}
