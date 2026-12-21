//! `filename_symlinkat` / `filename_unlinkat` /
//! `filename_rmdir` host cells
//! (fs/namei.c:5560, 5682, 5806).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
use fs_core::symlink::*;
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

#[test]
fn symlinkat_creates_link() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 1000);
    let parent = Path {
        mnt: 0,
        dentry: root,
    };
    assert_eq!(
        filename_symlinkat(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            b"/etc/hostname",
            b"link",
            &mut || Ok(parent),
            &mut || 0
        ),
        0
    );
    let d = dentries.d_lookup(root, b"link").unwrap();
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!(inode.i_mode, S_IFLNK | 0o777);
    assert_eq!(inode.i_size, 13);
    assert_eq!(
        &inode.link_target[..inode.link_target_len],
        b"/etc/hostname"
    );
    // Non-owner without DAC: -EACCES.
    assert_eq!(
        filename_symlinkat(
            &reg,
            &Cred::new(2000, 2000),
            &mut inodes,
            &mut dentries,
            b"x",
            b"link2",
            &mut || Ok(parent),
            &mut || 0
        ),
        -13
    );
}

#[test]
fn unlinkat_removes_file() {
    let (_reg, mut inodes, mut dentries, root) = setup();
    let parent = Path {
        mnt: 0,
        dentry: root,
    };
    // Create a regular file via mknod path.
    let i = inodes.new_inode(0).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFREG | 0o644;
    inodes.get_mut(i).unwrap().i_nlink = 1;
    let d = dentries.d_alloc(root, b"victim").unwrap();
    dentries.d_add(d, i);
    assert_eq!(
        filename_unlinkat(
            &mut inodes,
            &mut dentries,
            b"victim",
            &mut || Ok(parent),
            &mut || 0
        ),
        0
    );
    assert_eq!(dentries.d_lookup(root, b"victim"), None);
    assert_eq!(inodes.get(i).unwrap().i_nlink, 0);
    // Missing: -ENOENT.
    assert_eq!(
        filename_unlinkat(
            &mut inodes,
            &mut dentries,
            b"victim",
            &mut || Ok(parent),
            &mut || 0
        ),
        -2
    );
    // Write-gate failure propagates.
    assert_eq!(
        filename_unlinkat(
            &mut inodes,
            &mut dentries,
            b"victim",
            &mut || Ok(parent),
            &mut || -5
        ),
        -5
    );
}

#[test]
fn rmdir_removes_empty_dir() {
    let (_reg, mut inodes, mut dentries, root) = setup();
    let parent = Path {
        mnt: 0,
        dentry: root,
    };
    let i = inodes.new_inode(0).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFDIR | 0o755;
    inodes.get_mut(i).unwrap().i_nlink = 2;
    let d = dentries.d_alloc(root, b"emptydir").unwrap();
    dentries.d_add(d, i);
    assert_eq!(
        filename_rmdir(
            &mut inodes,
            &mut dentries,
            b"emptydir",
            &mut || Ok(parent),
            &mut || 0
        ),
        0
    );
    assert_eq!(dentries.d_lookup(root, b"emptydir"), None);
    assert_eq!(inodes.get(i).unwrap().i_nlink, 0);
}
