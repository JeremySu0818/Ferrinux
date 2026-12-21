//! `chdir` / `fchdir` host cells (fs/open.c:550, 571).

use fs_core::chdir::*;
use fs_core::dentry::DentryTable;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::mount::{MountTable, Path};
use fs_core::open::{FileTable, O_RDONLY};
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

fn setup() -> (FileSystemRegistry, InodeTable, DentryTable, MountTable, usize) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut mounts = MountTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(sb).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    inodes.get_mut(dir).unwrap().i_uid = 1000;
    dentries.d_instantiate(root, dir);
    let mnt = mounts.mount_nodev(sb, root, 0).unwrap();
    (reg, inodes, dentries, mounts, mnt)
}

fn add_dir(inodes: &mut InodeTable, dentries: &mut DentryTable, parent: usize, uid: u32) -> usize {
    let i = inodes.new_inode(0).unwrap();
    let o = inodes.get_mut(i).unwrap();
    o.i_mode = S_IFDIR | 0o755;
    o.i_uid = uid;
    let d = dentries.d_alloc(parent, b"sub").unwrap();
    dentries.d_instantiate(d, i);
    d
}

#[test]
fn chdir_sets_pwd() {
    let (reg, mut inodes, mut dentries, _m, mnt) = setup();
    let cred = Cred::new(1000, 1000);
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let sub = add_dir(&mut inodes, &mut dentries, root, 1000);
    let path = Path { mnt, dentry: sub };
    let mut fs = FsPwd::default();
    let mut flags_seen: Vec<u32> = Vec::new();
    assert_eq!(
        do_chdir(&mut fs, &reg, &cred, &dentries, &inodes, &mut |f| {
            flags_seen.push(f);
            Ok(path)
        }),
        0
    );
    assert_eq!(fs.pwd, Some(path));
    assert_eq!(flags_seen, vec![LOOKUP_FOLLOW | LOOKUP_DIRECTORY]);
    // Lookup error propagates.
    assert_eq!(do_chdir(&mut fs, &reg, &cred, &dentries, &inodes, &mut |_f| Err(-2)), -2);
}

#[test]
fn fchdir_requires_directory() {
    let (reg, mut inodes, mut dentries, _m, mnt) = setup();
    let cred = Cred::new(1000, 1000);
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let sub = add_dir(&mut inodes, &mut dentries, root, 1000);
    // A regular file: -ENOTDIR.
    let fi = inodes.new_inode(0).unwrap();
    inodes.get_mut(fi).unwrap().i_mode = S_IFREG | 0o644;
    let fdentry = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(fdentry, fi);
    let mut files = FileTable::default();
    let mut fds = FdTable::default();
    let fh = files.alloc_empty_file(O_RDONLY).unwrap();
    files.get_mut(fh).unwrap().f_path = Path { mnt, dentry: fdentry };
    let fd = fds.alloc_fd(3).unwrap();
    fds.install(fd, fh, false).unwrap();
    let mut fs = FsPwd::default();
    assert_eq!(do_fchdir(&mut fs, &reg, &cred, &fds, &files, &dentries, &inodes, fd), -20);
    // Unknown fd: -EBADF.
    assert_eq!(do_fchdir(&mut fs, &reg, &cred, &fds, &files, &dentries, &inodes, 42), -9);
    // Directory: success, pwd set.
    let dh = files.alloc_empty_file(O_RDONLY).unwrap();
    files.get_mut(dh).unwrap().f_path = Path { mnt, dentry: sub };
    let dfd = fds.alloc_fd(3).unwrap();
    fds.install(dfd, dh, false).unwrap();
    assert_eq!(do_fchdir(&mut fs, &reg, &cred, &fds, &files, &dentries, &inodes, dfd), 0);
    assert_eq!(fs.pwd, Some(Path { mnt, dentry: sub }));
}
