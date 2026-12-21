//! `ksys_lseek` / `llseek_offset` /
//! `llseek_syscall_gate` host cells
//! (fs/read_write.c:402, 428).

use fs_core::ksys_lseek::*;
use fs_core::llseek::{SEEK_CUR, SEEK_END, SEEK_HOLE};
use fs_core::open::FileTable;
use fs_core::FMODE_LSEEK;

fn file(files: &mut FileTable, mode: u32) -> usize {
    let f = files.alloc_empty_file(0).unwrap();
    files.get_mut(f).unwrap().f_mode = mode;
    f
}

#[test]
fn ksys_lseek_gates() {
    let mut files = FileTable::default();
    let f = file(&mut files, FMODE_LSEEK);
    let mut hook = |offset: i64, whence: i32| -> i64 { offset + whence as i64 };
    // Hook result passes through.
    assert_eq!(ksys_lseek(&mut files, f, 10, SEEK_CUR, Some(&mut hook)), 11);
    // whence > SEEK_MAX: -EINVAL, hook not called.
    assert_eq!(
        ksys_lseek(
            &mut files,
            f,
            10,
            SEEK_MAX + 1,
            Some(&mut |_, _| panic!("no hook"))
        ),
        -22
    );
    // SEEK_HOLE (4) and SEEK_MAX (5) are accepted.
    assert_eq!(ksys_lseek(&mut files, f, 0, SEEK_HOLE, Some(&mut hook)), 4);
    assert_eq!(ksys_lseek(&mut files, f, 0, SEEK_MAX, Some(&mut hook)), 5);
    // Unknown fd: -EBADF.
    assert_eq!(
        ksys_lseek(&mut files, 999, 0, SEEK_CUR, Some(&mut hook)),
        -9
    );
    // No FMODE_LSEEK: -ESPIPE from vfs_llseek.
    let plain = file(&mut files, 0);
    assert_eq!(
        ksys_lseek(&mut files, plain, 0, SEEK_END, Some(&mut hook)),
        -29
    );
    // No llseek hook: -EINVAL from vfs_llseek.
    assert_eq!(ksys_lseek(&mut files, f, 0, SEEK_CUR, None), -22);
}

#[test]
fn llseek_offset_assembly() {
    assert_eq!(llseek_offset(0, 42), 42);
    assert_eq!(llseek_offset(1, 0), 1i64 << 32);
    assert_eq!(llseek_offset(u64::MAX, u64::MAX), -1);
    assert_eq!(llseek_syscall_gate(SEEK_MAX), None);
    assert_eq!(llseek_syscall_gate(SEEK_MAX + 1), Some(-22));
}
