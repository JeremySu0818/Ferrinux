//! `vfs_utimes` / `do_utimes_path` host cells
//! (fs/utimes.c:20, 83).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::{MountTable, Path};
use fs_core::open::{FileTable, O_RDWR};
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
use fs_core::utimes::*;
use fs_core::*;

fn setup() -> (FileSystemRegistry, InodeTable, DentryTable, usize) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(sb).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    inodes.get_mut(dir).unwrap().i_uid = 1000;
    dentries.d_instantiate(root, dir);
    (reg, inodes, dentries, root)
}

fn add_file(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    parent: usize,
    mode: u32,
    uid: u32,
) -> usize {
    let i = inodes.new_inode(0).unwrap();
    let obj = inodes.get_mut(i).unwrap();
    obj.i_mode = mode;
    obj.i_uid = uid;
    obj.i_atime = 100;
    obj.i_mtime = 200;
    let d = dentries.d_alloc(parent, b"f").unwrap();
    dentries.d_add(d, i);
    d
}

#[test]
fn utimes_explicit_and_omit() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 1000);
    let d = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let path = Path { mnt: 0, dentry: d };
    // Explicit atime + mtime.
    assert_eq!(
        vfs_utimes(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            path,
            Some((111, 0, 222, 0))
        ),
        0
    );
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!((inode.i_atime, inode.i_mtime), (111, 222));
    // UTIME_OMIT on atime leaves it; explicit mtime applies.
    assert_eq!(
        vfs_utimes(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            path,
            Some((0, UTIME_OMIT, 333, 0))
        ),
        0
    );
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!((inode.i_atime, inode.i_mtime), (111, 333));
    // Invalid nsec: -EINVAL.
    assert_eq!(
        vfs_utimes(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            path,
            Some((0, 1_000_000_000, 0, 0))
        ),
        -22
    );
    // Both UTIME_NOW behaves as touch (both times advance).
    assert_eq!(
        vfs_utimes(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            path,
            Some((0, UTIME_NOW, 0, UTIME_NOW))
        ),
        0
    );
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    // Touch stamps both fields with a single `now`.
    assert_eq!((inode.i_atime, inode.i_mtime), (334, 334));
}

#[test]
fn utimes_touch_and_permission() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let d = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o600, 1000);
    let path = Path { mnt: 0, dentry: d };
    // Touch (times == None) by a stranger without write: -EACCES.
    assert_eq!(
        vfs_utimes(
            &reg,
            &Cred::new(2000, 2000),
            &dentries,
            &mut inodes,
            path,
            None
        ),
        -13
    );
    // Touch by the owner: times advance.
    assert_eq!(
        vfs_utimes(
            &reg,
            &Cred::new(1000, 1000),
            &dentries,
            &mut inodes,
            path,
            None
        ),
        0
    );
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    // Touch stamps both fields with a single `now`.
    assert_eq!((inode.i_atime, inode.i_mtime), (201, 201));
    // Explicit times by a stranger: -EPERM (setattr_prepare).
    assert_eq!(
        vfs_utimes(
            &reg,
            &Cred::new(2000, 2000),
            &dentries,
            &mut inodes,
            path,
            Some((1, 0, 2, 0))
        ),
        -1
    );
    // Immutable: -EPERM via may_setattr.
    inodes
        .get_mut(dentries.get(d).unwrap().d_inode)
        .unwrap()
        .i_flags |= S_IMMUTABLE;
    assert_eq!(
        vfs_utimes(
            &reg,
            &Cred::new(1000, 1000),
            &dentries,
            &mut inodes,
            path,
            Some((1, 0, 2, 0))
        ),
        -1
    );
}

#[test]
fn do_utimes_path_flags() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 1000);
    let d = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let path = Path { mnt: 0, dentry: d };
    assert_eq!(
        do_utimes_path(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            Some((5, 0, 6, 0)),
            0x8000,
            &mut || Ok(path)
        ),
        -22
    );
    assert_eq!(
        do_utimes_path(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            Some((5, 0, 6, 0)),
            0,
            &mut || Err(-2)
        ),
        -2
    );
    assert_eq!(
        do_utimes_path(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            Some((5, 0, 6, 0)),
            0,
            &mut || Ok(path)
        ),
        0
    );
}

#[test]
fn do_futimens_sets_times() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 1000);
    let d = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let mut mounts = MountTable::default();
    let mnt = mounts.mount_nodev(0, root, 0).unwrap();
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    assert_eq!(
        do_futimens(
            &reg,
            &cred,
            &files,
            &dentries,
            &mut inodes,
            h,
            Some((11, 0, 22, 0))
        ),
        0
    );
    let inode = dentries.get(d).unwrap().d_inode;
    assert_eq!(inodes.get(inode).unwrap().i_atime, 11);
    assert_eq!(inodes.get(inode).unwrap().i_mtime, 22);
    // Unknown file: -EBADF.
    assert_eq!(
        do_futimens(&reg, &cred, &files, &dentries, &mut inodes, 99, None),
        -9
    );
}
