//! `vfs_truncate` / `do_ftruncate` host cells
//! (fs/open.c:72, 170).

use fs_core::dentry::DentryTable;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::mount::{MountTable, Path};
use fs_core::open::FileTable;
use fs_core::open::O_RDWR;
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
use fs_core::truncate::*;
use fs_core::*;

fn setup() -> (
    FileSystemRegistry,
    InodeTable,
    DentryTable,
    MountTable,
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
    (reg, inodes, dentries, mounts, mnt)
}

fn add_inode(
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
    obj.i_size = 4096;
    let d = dentries.d_alloc(parent, b"f").unwrap();
    dentries.d_instantiate(d, i);
    d
}

#[test]
fn vfs_truncate_gates_and_setsize() {
    let (reg, mut inodes, mut dentries, _m, mnt) = setup();
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let cred = Cred::new(1000, 1000);
    // Directory: -EISDIR.
    let d = add_inode(&mut inodes, &mut dentries, root, S_IFDIR | 0o755, 1000);
    assert_eq!(
        vfs_truncate(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            Path { mnt, dentry: d },
            10
        ),
        -21
    );
    // Non-regular: -EINVAL.
    let d = add_inode(&mut inodes, &mut dentries, root, S_IFIFO | 0o644, 1000);
    assert_eq!(
        vfs_truncate(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            Path { mnt, dentry: d },
            10
        ),
        -22
    );
    // Non-owner without write permission: -EACCES.
    let d = add_inode(&mut inodes, &mut dentries, root, S_IFREG | 0o600, 1000);
    assert_eq!(
        vfs_truncate(
            &reg,
            &Cred::new(2000, 2000),
            &dentries,
            &mut inodes,
            Path { mnt, dentry: d },
            10
        ),
        -13
    );
    // Owner truncates: size set, access released.
    assert_eq!(
        vfs_truncate(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            Path { mnt, dentry: d },
            128
        ),
        0
    );
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!(inode.i_size, 128);
    assert_eq!(inode.write_access, 0);
    // Negative length: -EINVAL.
    assert_eq!(
        vfs_truncate(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            Path { mnt, dentry: d },
            -1
        ),
        -22
    );
    // Append-only: -EPERM.
    let d = add_inode(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    inodes
        .get_mut(dentries.get(d).unwrap().d_inode)
        .unwrap()
        .i_flags |= S_APPEND;
    assert_eq!(
        vfs_truncate(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            Path { mnt, dentry: d },
            0
        ),
        -1
    );
}

#[test]
fn do_ftruncate_gates() {
    let (reg, mut inodes, mut dentries, _m, mnt) = setup();
    let cred = Cred::new(1000, 1000);
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let d = add_inode(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    // Happy path.
    assert_eq!(
        do_ftruncate(&reg, &cred, &files, &dentries, &mut inodes, h, 64, 0),
        0
    );
    assert_eq!(
        inodes.get(dentries.get(d).unwrap().d_inode).unwrap().i_size,
        64
    );
    // Over MAX_NON_LFS without O_LARGEFILE: -EINVAL.
    assert_eq!(
        do_ftruncate(
            &reg,
            &cred,
            &files,
            &dentries,
            &mut inodes,
            h,
            MAX_NON_LFS + 1,
            0
        ),
        -22
    );
    // FTRUNCATE_LFS allows it.
    assert_eq!(
        do_ftruncate(
            &reg,
            &cred,
            &files,
            &dentries,
            &mut inodes,
            h,
            MAX_NON_LFS + 1,
            FTRUNCATE_LFS
        ),
        0
    );
    // O_LARGEFILE allows it.
    let h2 = files.alloc_empty_file(O_RDWR | O_LARGEFILE).unwrap();
    files.get_mut(h2).unwrap().f_path = Path { mnt, dentry: d };
    assert_eq!(
        do_ftruncate(
            &reg,
            &cred,
            &files,
            &dentries,
            &mut inodes,
            h2,
            MAX_NON_LFS + 1,
            0
        ),
        0
    );
    // Read-only file: -EINVAL.
    let h3 = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(h3).unwrap().f_path = Path { mnt, dentry: d };
    files.get_mut(h3).unwrap().f_mode &= !FMODE_WRITE;
    assert_eq!(
        do_ftruncate(&reg, &cred, &files, &dentries, &mut inodes, h3, 0, 0),
        -22
    );
}

#[test]
fn ksys_truncate_lookup_and_estale_retry() {
    let (reg, mut inodes, mut dentries, _m, mnt) = setup();
    let cred = Cred::new(1000, 1000);
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let d = add_inode(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let path = Path { mnt, dentry: d };
    // Happy path through the lookup hook.
    assert_eq!(
        ksys_truncate(&reg, &cred, &dentries, &mut inodes, 32, &mut |_f| Ok(path)),
        0
    );
    assert_eq!(
        inodes.get(dentries.get(d).unwrap().d_inode).unwrap().i_size,
        32
    );
    // Lookup error propagates.
    assert_eq!(
        ksys_truncate(&reg, &cred, &dentries, &mut inodes, 10, &mut |_f| Err(-2)),
        -2
    );
    // Negative length: -EINVAL, hook not called.
    let mut calls = 0;
    assert_eq!(
        ksys_truncate(&reg, &cred, &dentries, &mut inodes, -1, &mut |_f| {
            calls += 1;
            Ok(path)
        }),
        -22
    );
    assert_eq!(calls, 0);
    // A lookup error of -ESTALE propagates (the
    // retry only fires on vfs_truncate's -ESTALE).
    assert_eq!(
        ksys_truncate(&reg, &cred, &dentries, &mut inodes, 64, &mut |_f| Err(
            -ESTALE
        )),
        -ESTALE
    );
}

#[test]
fn ksys_ftruncate_fd_gates() {
    let (reg, mut inodes, mut dentries, _m, mnt) = setup();
    let cred = Cred::new(1000, 1000);
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let d = add_inode(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    let mut fds = FdTable::default();
    let fd = fds.alloc_fd(3).unwrap();
    fds.install(fd, h, false).unwrap();
    // Negative length: -EINVAL (before fd lookup).
    assert_eq!(
        ksys_ftruncate(&reg, &cred, &fds, &files, &dentries, &mut inodes, fd, -1, 0),
        -22
    );
    // Unknown fd: -EBADF.
    assert_eq!(
        ksys_ftruncate(&reg, &cred, &fds, &files, &dentries, &mut inodes, 42, 10, 0),
        -9
    );
    // Happy path through the fd.
    assert_eq!(
        ksys_ftruncate(&reg, &cred, &fds, &files, &dentries, &mut inodes, fd, 32, 0),
        0
    );
    assert_eq!(
        inodes.get(dentries.get(d).unwrap().d_inode).unwrap().i_size,
        32
    );
}
