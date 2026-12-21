//! `vfs_getattr` / `vfs_fstat` / `generic_fillattr`
//! host cells (fs/stat.c:82, 181, 280).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::{MountTable, Path};
use fs_core::open::{FileTable, O_RDONLY};
use fs_core::stat::*;
use fs_core::superblock::FileSystemRegistry;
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
    let sb = reg
        .sget(b"ramfs", 0, |sb| {
            sb.s_blocksize = 4096;
            sb.s_dev = 0x803;
        })
        .unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let root_inode = inodes.new_inode(sb).unwrap();
    inodes.get_mut(root_inode).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, root_inode);
    let mnt = mounts.mount_nodev(sb, root, 0).unwrap();
    (reg, inodes, dentries, mounts, mnt)
}

fn add_file(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    parent: usize,
    sb: usize,
) -> usize {
    let i = inodes.new_inode(sb).unwrap();
    let obj = inodes.get_mut(i).unwrap();
    obj.i_mode = S_IFREG | 0o644;
    obj.i_uid = 1000;
    obj.i_gid = 100;
    obj.i_ino = 42;
    obj.i_size = 1234;
    obj.i_nlink = 1;
    obj.i_blocks = 8;
    obj.i_generation = 7;
    obj.i_atime = 100;
    obj.i_mtime = 200;
    obj.i_ctime = 300;
    let d = dentries.d_alloc(parent, b"f").unwrap();
    dentries.d_instantiate(d, i);
    d
}

#[test]
fn generic_fillattr_maps_inode() {
    let (_reg, mut inodes, mut dentries, _m, mnt) = setup();
    let sb = 0;
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let d = add_file(&mut inodes, &mut dentries, root, sb);
    let inode = *inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    let stat = generic_fillattr(&inode, 0x803, 4096, STATX_BASIC_STATS);
    assert_eq!(stat.dev, 0x803);
    assert_eq!(stat.ino, 42);
    assert_eq!(stat.mode, S_IFREG | 0o644);
    assert_eq!((stat.uid, stat.gid), (1000, 100));
    assert_eq!(stat.size, 1234);
    assert_eq!((stat.atime, stat.mtime, stat.ctime), (100, 200, 300));
    assert_eq!(stat.blksize, 4096);
    assert_eq!(stat.blocks, 8);
    // CHANGE_COOKIE only when requested.
    assert_eq!(stat.result_mask & STATX_CHANGE_COOKIE, 0);
    let stat = generic_fillattr(&inode, 0x803, 4096, STATX_CHANGE_COOKIE);
    assert!(stat.result_mask & STATX_CHANGE_COOKIE != 0);
    assert_eq!(stat.change_cookie, 7);
    let _ = mnt;
}

#[test]
fn vfs_getattr_masks_and_hook() {
    let (mut reg, mut inodes, mut dentries, _m, mnt) = setup();
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let d = add_file(&mut inodes, &mut dentries, root, 0);
    let stat = vfs_getattr(
        &reg,
        &dentries,
        &inodes,
        Path { mnt, dentry: d },
        STATX_BASIC_STATS,
        None,
    )
    .unwrap();
    assert_eq!(stat.result_mask & STATX_BASIC_STATS, STATX_BASIC_STATS);
    assert!(stat.attributes_mask & STATX_ATTR_DAX != 0);
    assert_eq!(stat.size, 1234);
    // SB_NOATIME suppresses STATX_ATIME in the mask.
    reg.get_mut(0).unwrap().s_flags |= SB_NOATIME;
    let stat = vfs_getattr(
        &reg,
        &dentries,
        &inodes,
        Path { mnt, dentry: d },
        STATX_BASIC_STATS,
        None,
    )
    .unwrap();
    assert_eq!(stat.result_mask & STATX_ATIME, 0);
    // Custom getattr hook overrides.
    let stat = vfs_getattr(
        &reg,
        &dentries,
        &inodes,
        Path { mnt, dentry: d },
        STATX_BASIC_STATS,
        Some(&mut |_inode| {
            Ok(Kstat {
                size: 999,
                ..Default::default()
            })
        }),
    )
    .unwrap();
    assert_eq!(stat.size, 999);
    // Missing dentry: -ENOENT.
    assert_eq!(
        vfs_getattr(
            &reg,
            &dentries,
            &inodes,
            Path { mnt, dentry: 31 },
            STATX_BASIC_STATS,
            None
        ),
        Err(-2)
    );
}

#[test]
fn vfs_fstat_through_file() {
    let (reg, mut inodes, mut dentries, _m, mnt) = setup();
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let d = add_file(&mut inodes, &mut dentries, root, 0);
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDONLY).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt, dentry: d };
    let stat = vfs_fstat(&files, &reg, &dentries, &inodes, h).unwrap();
    assert_eq!(stat.ino, 42);
    assert_eq!(stat.size, 1234);
    assert_eq!(vfs_fstat(&files, &reg, &dentries, &inodes, 31), Err(-9));
}
