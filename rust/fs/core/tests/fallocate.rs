//! `vfs_fallocate` / `ksys_fallocate` host cells
//! (fs/open.c:256, 351).

use fs_core::dentry::DentryTable;
use fs_core::fallocate::*;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::open::FileTable;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

struct World {
    reg: FileSystemRegistry,
    inodes: InodeTable,
    dentries: DentryTable,
    files: FileTable,
    file: usize,
}

fn world(mode: u32, flags: u32) -> World {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut files = FileTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    reg.get_mut(sb).unwrap().s_maxbytes = 1 << 40;
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let ino = inodes.new_inode(sb).unwrap();
    inodes.get_mut(ino).unwrap().i_mode = mode;
    inodes.get_mut(ino).unwrap().i_flags = flags;
    let d = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(d, ino);
    let f = files.alloc_empty_file(0).unwrap();
    files.get_mut(f).unwrap().f_path = Path { mnt: 0, dentry: d };
    files.get_mut(f).unwrap().f_mode = FMODE_WRITE | FMODE_CAN_WRITE;
    World {
        reg,
        inodes,
        dentries,
        files,
        file: f,
    }
}

fn ok_hook() -> impl FnMut(u32, i64, i64) -> i32 {
    |_mode, _offset, _len| 0
}

#[test]
fn fallocate_gates() {
    let w = world(S_IFREG | 0o644, 0);
    // Negative offset / zero length: -EINVAL.
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            -1,
            10,
            Some(&mut ok_hook())
        ),
        -22
    );
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            0,
            Some(&mut ok_hook())
        ),
        -22
    );
    // Unknown mode bit: -EOPNOTSUPP.
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0x100,
            0,
            10,
            Some(&mut ok_hook())
        ),
        -95
    );
    // PUNCH_HOLE without KEEP_SIZE: -EOPNOTSUPP.
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            FALLOC_FL_PUNCH_HOLE,
            0,
            10,
            Some(&mut ok_hook())
        ),
        -95
    );
    // COLLAPSE with KEEP_SIZE: -EOPNOTSUPP.
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            FALLOC_FL_COLLAPSE_RANGE | FALLOC_FL_KEEP_SIZE,
            0,
            10,
            Some(&mut ok_hook())
        ),
        -95
    );
    // PUNCH_HOLE | KEEP_SIZE is fine.
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE,
            0,
            10,
            Some(&mut ok_hook())
        ),
        0
    );
    // Overflow: -EFBIG.
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            i64::MAX - 1,
            10,
            Some(&mut ok_hook())
        ),
        -27
    );
    // Beyond s_maxbytes: -EFBIG.
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            1 << 41,
            Some(&mut ok_hook())
        ),
        -27
    );
    // No handler: -EOPNOTSUPP.
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            10,
            None
        ),
        -95
    );
}

#[test]
fn fallocate_type_and_state_gates() {
    // Read-only file: -EBADF.
    let mut w = world(S_IFREG | 0o644, 0);
    w.files.get_mut(w.file).unwrap().f_mode = FMODE_CAN_READ;
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            10,
            Some(&mut ok_hook())
        ),
        -9
    );
    // Append-only + mode bits: -EPERM; KEEP_SIZE alone is allowed.
    let w = world(S_IFREG | 0o644, S_APPEND);
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            FALLOC_FL_ZERO_RANGE,
            0,
            10,
            Some(&mut ok_hook())
        ),
        -1
    );
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            FALLOC_FL_KEEP_SIZE,
            0,
            10,
            Some(&mut ok_hook())
        ),
        0
    );
    // Immutable: -EPERM.
    let w = world(S_IFREG | 0o644, S_IMMUTABLE);
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            10,
            Some(&mut ok_hook())
        ),
        -1
    );
    // Swapfile: -ETXTBSY.
    let w = world(S_IFREG | 0o644, S_SWAPFILE);
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            10,
            Some(&mut ok_hook())
        ),
        -26
    );
    // FIFO: -ESPIPE. Directory: -EISDIR. Char device: -ENODEV.
    let w = world(S_IFIFO | 0o644, 0);
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            10,
            Some(&mut ok_hook())
        ),
        -29
    );
    let w = world(S_IFDIR | 0o755, 0);
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            10,
            Some(&mut ok_hook())
        ),
        -21
    );
    let w = world(S_IFCHR | 0o644, 0);
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            10,
            Some(&mut ok_hook())
        ),
        -19
    );
    // Block device is allowed.
    let w = world(S_IFBLK | 0o660, 0);
    assert_eq!(
        vfs_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            10,
            Some(&mut ok_hook())
        ),
        0
    );
    // Hook error propagates; ksys gate: unknown fd -EBADF.
    let w = world(S_IFREG | 0o644, 0);
    let mut bad = |_: u32, _: i64, _: i64| -> i32 { -5 };
    assert_eq!(
        ksys_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            w.file,
            0,
            0,
            10,
            Some(&mut bad)
        ),
        -5
    );
    assert_eq!(
        ksys_fallocate(
            &w.reg,
            &w.dentries,
            &w.inodes,
            &w.files,
            999,
            0,
            0,
            10,
            None
        ),
        -9
    );
}
