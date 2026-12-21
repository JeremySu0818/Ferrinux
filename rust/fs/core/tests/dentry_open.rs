//! `do_dentry_open` / `handle_truncate` host cells
//! (fs/open.c:934, fs/namei.c:4292).

use fs_core::dentry::DentryTable;
use fs_core::dentry_open::*;
use fs_core::inode::InodeTable;
use fs_core::mount::{MountTable, Path};
use fs_core::open::{FileTable, O_CREAT, O_DIRECT, O_EXCL, O_PATH, O_RDONLY, O_RDWR, O_TRUNC};
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

fn setup(
    mode: u32,
) -> (
    FileSystemRegistry,
    InodeTable,
    DentryTable,
    MountTable,
    usize,
    usize,
) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut mounts = MountTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let root_inode = inodes.new_inode(sb).unwrap();
    inodes.get_mut(root_inode).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, root_inode);
    let mnt = mounts.mount_nodev(sb, root, 0).unwrap();
    let i = inodes.new_inode(sb).unwrap();
    let obj = inodes.get_mut(i).unwrap();
    obj.i_mode = mode;
    obj.i_size = 4096;
    let d = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(d, i);
    (reg, inodes, dentries, mounts, mnt, d)
}

#[test]
fn dentry_open_read_regular() {
    let (_reg, mut inodes, dentries, _m, mnt, d) = setup(S_IFREG | 0o644);
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDONLY).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    let fops = Fops {
        open: true,
        read: true,
        write: true,
        llseek: true,
        direct_io: false,
    };
    let mut called = false;
    assert_eq!(
        do_dentry_open(
            &mut files,
            &dentries,
            &mut inodes,
            h,
            Some(fops),
            3,
            Some(&mut |_, _| {
                called = true;
                0
            }),
            &Cred::new(0, 0),
            None,
        ),
        0
    );
    assert!(called);
    let f = files.get(h).unwrap();
    assert!(f.f_mode & FMODE_OPENED != 0);
    assert!(f.f_mode & FMODE_ATOMIC_POS != 0);
    assert!(f.f_mode & FMODE_CAN_READ != 0);
    assert!(f.f_mode & FMODE_CAN_WRITE == 0);
    assert_eq!(f.f_op, 3);
    assert_eq!(f.f_inode, dentries.get(d).unwrap().d_inode);
    assert_eq!(inodes.get(f.f_inode).unwrap().readcount, 1);
}

#[test]
fn dentry_open_write_takes_access_and_no_llseek() {
    let (_reg, mut inodes, dentries, _m, mnt, d) = setup(S_IFREG | 0o644);
    let mut files = FileTable::default();
    let h = files
        .alloc_empty_file(O_RDWR | O_CREAT | O_EXCL | O_TRUNC)
        .unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    let fops = Fops {
        open: false,
        read: true,
        write: true,
        llseek: false,
        direct_io: false,
    };
    assert_eq!(
        do_dentry_open(
            &mut files,
            &dentries,
            &mut inodes,
            h,
            Some(fops),
            1,
            None,
            &Cred::new(0, 0),
            None
        ),
        0
    );
    let f = files.get(h).unwrap();
    assert!(f.f_mode & FMODE_WRITER != 0);
    assert!(f.f_mode & FMODE_LSEEK == 0);
    assert!(f.f_mode & FMODE_CAN_WRITE != 0);
    // Open-time flags are cleared.
    assert_eq!(f.f_flags & (O_CREAT | O_EXCL | O_TRUNC), 0);
    assert_eq!(inodes.get(f.f_inode).unwrap().write_access, 1);
}

#[test]
fn dentry_open_o_path_and_errors() {
    let (_reg, mut inodes, dentries, _m, mnt, d) = setup(S_IFREG | 0o644);
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_PATH).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    assert_eq!(
        do_dentry_open(
            &mut files,
            &dentries,
            &mut inodes,
            h,
            None,
            0,
            None,
            &Cred::new(0, 0),
            None
        ),
        0
    );
    let f = files.get(h).unwrap();
    assert_eq!(f.f_mode, FMODE_PATH | FMODE_OPENED | FMODE_NONOTIFY);
    assert_eq!(f.f_op, 0);
    // No fop: -ENODEV and path cleared.
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDONLY).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    assert_eq!(
        do_dentry_open(
            &mut files,
            &dentries,
            &mut inodes,
            h,
            None,
            0,
            None,
            &Cred::new(0, 0),
            None
        ),
        -19
    );
    let f = files.get(h).unwrap();
    assert_eq!((f.f_path.mnt, f.f_path.dentry, f.f_inode), (NIL, NIL, NIL));
    // Open hook failure: cleanup, error propagated.
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDONLY).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    let fops = Fops {
        open: true,
        ..Default::default()
    };
    assert_eq!(
        do_dentry_open(
            &mut files,
            &dentries,
            &mut inodes,
            h,
            Some(fops),
            1,
            Some(&mut |_, _| -5),
            &Cred::new(0, 0),
            None,
        ),
        -5
    );
    assert_eq!(
        inodes
            .get(dentries.get(d).unwrap().d_inode)
            .unwrap()
            .readcount,
        0
    );
    // O_DIRECT without direct_io: -EINVAL.
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDONLY | O_DIRECT).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    assert_eq!(
        do_dentry_open(
            &mut files,
            &dentries,
            &mut inodes,
            h,
            Some(Fops {
                open: false,
                ..Default::default()
            }),
            1,
            None,
            &Cred::new(0, 0),
            None,
        ),
        -22
    );
    let opened = files.get(h).unwrap();
    assert_ne!(opened.f_mode & FMODE_OPENED, 0);
    assert_eq!(opened.f_path.dentry, d);
    assert_eq!(inodes.get(opened.f_inode).unwrap().readcount, 1);
}

#[test]
fn handle_truncate_zeroes_size_and_privs() {
    let (_reg, mut inodes, dentries, _m, mnt, d) = setup(S_IFREG | 0o6755);
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    let inode_handle = dentries.get(d).unwrap().d_inode;
    inodes.get_mut(inode_handle).unwrap().i_uid = 1000;
    inodes.get_mut(inode_handle).unwrap().i_gid = 200;
    // Unprivileged owner (not in the file's group):
    // suid and sgid both drop.
    let cred = Cred::new(1000, 1000);
    assert_eq!(
        handle_truncate(&_reg, &cred, &dentries, &mut inodes, &files, h, None),
        0
    );
    let inode = inodes.get(inode_handle).unwrap();
    assert_eq!(inode.i_size, 0);
    assert_eq!(inode.i_mode & 0o4000, 0);
    assert_eq!(inode.i_mode & 0o2000, 0);
    assert_eq!(inode.write_access, 0);
    // Missing file: -ENOENT.
    assert_eq!(
        handle_truncate(&_reg, &cred, &dentries, &mut inodes, &files, 31, None),
        -2
    );
}

#[test]
fn handle_truncate_root_retains_privs() {
    let (_reg, mut inodes, dentries, _m, mnt, d) = setup(S_IFREG | 0o6755);
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    let inode_handle = dentries.get(d).unwrap().d_inode;
    inodes.get_mut(inode_handle).unwrap().i_uid = 0;
    // CAP_FSETID caller: `setattr_should_drop_suidgid`
    // returns 0, so the bits survive the truncate.
    let root = Cred::new(0, 0).with_cap(CAP_FSETID);
    assert_eq!(
        handle_truncate(&_reg, &root, &dentries, &mut inodes, &files, h, None),
        0
    );
    let inode = inodes.get(inode_handle).unwrap();
    assert_eq!(inode.i_size, 0);
    assert_eq!(inode.i_mode & 0o4000, 0o4000);
    assert_eq!(inode.i_mode & 0o2000, 0o2000);
}

#[test]
fn special_file_detection() {
    assert!(special_file(S_IFCHR | 0o666));
    assert!(special_file(S_IFBLK | 0o660));
    assert!(special_file(S_IFIFO | 0o644));
    assert!(special_file(S_IFSOCK | 0o755));
    assert!(!special_file(S_IFREG | 0o644));
    assert!(!special_file(S_IFDIR | 0o755));
}
