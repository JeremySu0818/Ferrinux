//! `do_vfs_ioctl` / `vfs_ioctl` / `sys_ioctl`
//! host cells (fs/ioctl.c:44, 492, 590).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::ioctl::*;
use fs_core::mount::Path;
use fs_core::open::FileTable;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

fn world() -> (
    FileSystemRegistry,
    InodeTable,
    DentryTable,
    FileTable,
    usize,
    usize,
    usize,
) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut files = FileTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    reg.get_mut(sb).unwrap().s_blocksize = 4096;
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(sb).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, dir);
    let file_ino = inodes.new_inode(sb).unwrap();
    {
        let o = inodes.get_mut(file_ino).unwrap();
        o.i_mode = S_IFREG | 0o644;
        o.i_size = 100;
        o.i_blocks = 8;
    }
    let file_d = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(file_d, file_ino);
    let f = files.alloc_empty_file(0).unwrap();
    files.get_mut(f).unwrap().f_path = Path {
        mnt: 0,
        dentry: file_d,
    };
    files.get_mut(f).unwrap().f_pos = 30;
    (reg, inodes, dentries, files, sb, root, f)
}

fn ops<'a>(close: &'a mut dyn FnMut(bool)) -> IoctlHelpers<'a> {
    IoctlHelpers {
        set_close_on_exec: close,
        fionbio: None,
        fioasync: None,
        fsfreeze: None,
        fsthaw: None,
        fiemap: None,
        file_clone: None,
        file_clone_range: None,
        file_dedupe_range: None,
        getflags: None,
        setflags: None,
        fsgetxattr: None,
        fssetxattr: None,
        getfsuuid: None,
        get_fs_sysfs_path: None,
        file_ioctl: None,
        unlocked_ioctl: None,
    }
}

#[test]
fn inline_value_cases() {
    let (mut reg, inodes, dentries, files, sb, _root, f) = world();
    let mut close = |_: bool| {};
    let mut o = ops(&mut close);
    // FIOQSIZE on a regular file: success.
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIOQSIZE, 0, &mut o),
        0
    );
    // The pure payload: 8 sectors * 512.
    let inode = dentries
        .get(files.get(f).unwrap().f_path.dentry)
        .map(|d| d.d_inode)
        .and_then(|i| inodes.get(i).copied())
        .unwrap();
    assert_eq!(fioqsize_bytes(&inode), Some(4096));
    // FIONREAD on a regular file: success, remaining 70.
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIONREAD, 0, &mut o),
        0
    );
    assert_eq!(fionread_remaining(&inode, 30), Some(70));
    // FIGETBSZ with a blocksize: success.
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIGETBSZ, 0, &mut o),
        0
    );
    // FIGETBSZ with s_blocksize 0: -EINVAL.
    reg.get_mut(sb).unwrap().s_blocksize = 0;
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIGETBSZ, 0, &mut o),
        -22
    );
    // FIOCLEX / FIONCLEX flip the close-on-exec seam.
    let mut seen = Vec::new();
    {
        let mut close = |v: bool| seen.push(v);
        let mut o = ops(&mut close);
        assert_eq!(
            do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIOCLEX, 0, &mut o),
            0
        );
        assert_eq!(
            do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIONCLEX, 0, &mut o),
            0
        );
    }
    assert_eq!(seen, vec![true, false]);
}

#[test]
fn helper_seams_and_fallback() {
    let (reg, inodes, dentries, files, _sb, _root, f) = world();
    // FIONBIO without a seam: -ENOTTY (recorded absence).
    let mut close = |_: bool| {};
    let mut o = ops(&mut close);
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIONBIO, 1, &mut o),
        -25
    );
    // With a seam: its result (and arg) flow through.
    let mut o = IoctlHelpers {
        fionbio: Some(&mut |arg| if arg == 1 { 0 } else { -22 }),
        ..ops(&mut close)
    };
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIONBIO, 1, &mut o),
        0
    );
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIONBIO, 0, &mut o),
        -22
    );
    // Unknown command on a regular file with no
    // file_ioctl seam: -ENOIOCTLCMD.
    let mut o = ops(&mut close);
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, 0x9999, 0, &mut o),
        -524
    );
    // sys_ioctl falls back to vfs_ioctl: no
    // unlocked_ioctl -> -ENOTTY.
    let mut o = ops(&mut close);
    assert_eq!(
        sys_ioctl(&files, &reg, &dentries, &inodes, f, 0x9999, 0, &mut o),
        -25
    );
    // unlocked_ioctl -ENOIOCTLCMD also maps to -ENOTTY.
    let mut o = IoctlHelpers {
        unlocked_ioctl: Some(&mut |_, _| -524),
        ..ops(&mut close)
    };
    assert_eq!(
        sys_ioctl(&files, &reg, &dentries, &inodes, f, 0x9999, 0, &mut o),
        -25
    );
    // Unknown fd: -EBADF.
    let mut o = ops(&mut close);
    assert_eq!(
        sys_ioctl(&files, &reg, &dentries, &inodes, 999, FIOQSIZE, 0, &mut o),
        -9
    );
}

#[test]
fn anon_file_gates() {
    let (reg, mut inodes, mut dentries, mut files, _sb, _root, f) = world();
    // Mark the inode anonymous: FIOQSIZE and FIONREAD
    // no longer qualify.
    let d = files.get(f).unwrap().f_path.dentry;
    let ino = dentries.get(d).unwrap().d_inode;
    inodes.get_mut(ino).unwrap().i_flags |= S_ANON_INODE;
    let mut close = |_: bool| {};
    let mut o = ops(&mut close);
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIOQSIZE, 0, &mut o),
        -25
    );
    // FIONREAD falls back to vfs_ioctl -> -ENOTTY here.
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, FIONREAD, 0, &mut o),
        -25
    );
    // The default regular-file leg is also closed.
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f, 0x9999, 0, &mut o),
        -524
    );
    // A FIFO: FIOQSIZE -> -ENOTTY.
    let fifo = inodes.new_inode(0).unwrap();
    inodes.get_mut(fifo).unwrap().i_mode = S_IFIFO | 0o644;
    let fd = dentries.d_alloc(0, b"p").unwrap();
    dentries.d_instantiate(fd, fifo);
    let f2 = files.alloc_empty_file(0).unwrap();
    files.get_mut(f2).unwrap().f_path = Path { mnt: 0, dentry: fd };
    assert_eq!(
        do_vfs_ioctl(&files, &reg, &dentries, &inodes, f2, FIOQSIZE, 0, &mut o),
        -25
    );
}
