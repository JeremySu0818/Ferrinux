//! `struct file` + open path host cells
//! (fs/open.c, fs/namei.c).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::open::*;
use fs_core::*;

fn setup_reg() -> (DentryTable, InodeTable, usize) {
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(0).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, dir);
    let file = dentries.d_alloc(root, b"f").unwrap();
    let fi = inodes.new_inode(0).unwrap();
    inodes.get_mut(fi).unwrap().i_mode = S_IFREG | 0o644;
    dentries.d_add(file, fi);
    (dentries, inodes, file)
}

#[test]
fn alloc_file_modes() {
    let mut files = FileTable::default();
    let ro = files.alloc_empty_file(O_RDONLY).unwrap();
    assert_eq!(files.get(ro).unwrap().f_mode, FMODE_READ);
    let wo = files.alloc_empty_file(O_WRONLY).unwrap();
    assert_eq!(files.get(wo).unwrap().f_mode, FMODE_WRITE);
    let rw = files.alloc_empty_file(O_RDWR).unwrap();
    assert_eq!(files.get(rw).unwrap().f_mode, FMODE_READ | FMODE_WRITE);
    let control = files.alloc_empty_file(O_ACCMODE | O_NONBLOCK).unwrap();
    assert_eq!(files.get(control).unwrap().f_mode, 0);
    assert_eq!(fmode_from_acc_mode(0o2), FMODE_READ | FMODE_WRITE);
    assert!(files.fget(rw));
    assert_eq!(files.get(rw).unwrap().count, 2);
    assert!(files.fput(rw));
    assert!(files.fput(rw));
    assert_eq!(files.get(rw), None);
}

#[test]
fn do_open_happy_and_truncate() {
    let (dentries, inodes, file) = setup_reg();
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR | O_TRUNC).unwrap();
    let path = Path {
        mnt: 0,
        dentry: file,
    };
    let mut truncated = false;
    assert_eq!(
        do_open(
            &mut files,
            &dentries,
            &inodes,
            h,
            path,
            O_RDWR | O_TRUNC,
            2,
            &mut OpenOps {
                complete_walk: &mut || 0,
                may_open: &mut |_| 0,
                open_file: &mut || 0,
                truncate: &mut || {
                    truncated = true;
                    0
                },
                post_open: &mut |_| 0,
            },
        ),
        0
    );
    assert!(truncated);
    // Re-opening the same (now FMODE_OPENED) file: -EINVAL.
    assert_eq!(
        do_open(
            &mut files,
            &dentries,
            &inodes,
            h,
            path,
            O_RDWR,
            2,
            &mut OpenOps {
                complete_walk: &mut || panic!("no walk"),
                may_open: &mut |_| panic!("no may_open"),
                open_file: &mut || panic!("no open"),
                truncate: &mut || panic!("no truncate"),
                post_open: &mut |_| 0,
            },
        ),
        -22
    );
    // O_CREAT + O_EXCL on an existing file: -EEXIST.
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR | O_CREAT | O_EXCL).unwrap();
    assert_eq!(
        do_open(
            &mut files,
            &dentries,
            &inodes,
            h,
            path,
            O_RDWR | O_CREAT | O_EXCL,
            2,
            &mut OpenOps {
                complete_walk: &mut || 0,
                may_open: &mut |_| panic!("no may_open"),
                open_file: &mut || panic!("no open"),
                truncate: &mut || panic!("no truncate"),
                post_open: &mut |_| 0,
            },
        ),
        -17
    );
    // __O_REGULAR on a directory: -EFTYPE.
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDONLY).unwrap();
    assert_eq!(
        do_open(
            &mut files,
            &dentries,
            &inodes,
            h,
            Path { mnt: 0, dentry: 0 },
            __O_REGULAR,
            0,
            &mut OpenOps {
                complete_walk: &mut || 0,
                may_open: &mut |_| panic!("no may_open"),
                open_file: &mut || panic!("no open"),
                truncate: &mut || panic!("no truncate"),
                post_open: &mut |_| 0,
            },
        ),
        -134 // -EFTYPE (pinned errno.h)
    );
}

#[test]
fn vfs_open_and_dentry_open() {
    let (_dentries, _inodes, file) = setup_reg();
    let mut files = FileTable::default();
    let path = Path {
        mnt: 0,
        dentry: file,
    };
    let h = dentry_open(&mut files, path, O_RDONLY, || 0).unwrap();
    assert!(files.get(h).unwrap().f_mode & FMODE_OPENED != 0);
    assert_eq!(files.get(h).unwrap().f_path.dentry, file);
    // Failed open frees the file.
    let h2 = dentry_open(&mut files, path, O_RDONLY, || -22);
    assert_eq!(h2, Err(-22));
    assert_eq!(files.files.iter().filter(|s| s.is_some()).count(), 1);
    let _ = _inodes;
}

#[test]
fn directory_guard_check() {
    let mut inodes = InodeTable::default();
    let dir = inodes.new_inode(0).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    assert_eq!(lookup_directory_check(inodes.get(dir).unwrap()), 0);
    let reg = inodes.new_inode(0).unwrap();
    inodes.get_mut(reg).unwrap().i_mode = S_IFREG | 0o644;
    assert_eq!(lookup_directory_check(inodes.get(reg).unwrap()), -20);
}
