//! `filename_mknodat` / `filename_mkdirat` /
//! `may_mknod` host cells (fs/namei.c:4183, 5281,
//! 5298, 5432).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mknod::*;
use fs_core::mount::Path;
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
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
fn may_mknod_and_dev_codec() {
    assert!(may_mknod(S_IFREG | 0o644).is_ok());
    assert!(may_mknod(0o644).is_ok()); // mode 0 type = regular
    assert!(may_mknod(S_IFCHR | 0o666).is_ok());
    assert!(may_mknod(S_IFBLK | 0o660).is_ok());
    assert!(may_mknod(S_IFIFO | 0o644).is_ok());
    assert!(may_mknod(S_IFSOCK | 0o755).is_ok());
    assert_eq!(may_mknod(S_IFDIR | 0o755), Err(-1));
    assert_eq!(may_mknod(0o170000 | 0o644), Err(-22));
    // new_decode_dev round-trips major/minor.
    let dev = new_encode_dev((8u64 << 20) | 16);
    assert_eq!(dev, new_encode_dev(new_decode_dev(dev)));
    assert_eq!(new_decode_dev(dev), (8u64 << 20) | 16);
    // 0x3f8 encodes major 3, minor 248.
    assert_eq!(new_decode_dev(0x3f8), (3u64 << 20) | 248);
}

#[test]
fn mknodat_creates_each_type() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 1000);
    let parent = Path {
        mnt: 0,
        dentry: root,
    };
    // Regular file via vfs_create.
    assert_eq!(
        filename_mknodat(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            b"regular",
            S_IFREG | 0o644,
            0,
            &mut || Ok(parent),
            &mut || 0
        ),
        0
    );
    let d = dentries.d_lookup(root, b"regular").unwrap();
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!(inode.i_mode, S_IFREG | 0o644);
    assert_eq!(inode.i_nlink, 1);
    // Char device with encoded dev (major 1, minor 5).
    assert_eq!(
        filename_mknodat(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            b"console",
            S_IFCHR | 0o600,
            new_encode_dev((1u64 << 20) | 5),
            &mut || Ok(parent),
            &mut || 0
        ),
        0
    );
    let d = dentries.d_lookup(root, b"console").unwrap();
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!(inode.i_rdev, (1u64 << 20) | 5);
    // FIFO with dev 0.
    assert_eq!(
        filename_mknodat(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            b"fifo",
            S_IFIFO | 0o644,
            0,
            &mut || Ok(parent),
            &mut || 0
        ),
        0
    );
    let d = dentries.d_lookup(root, b"fifo").unwrap();
    assert_eq!(
        inodes.get(dentries.get(d).unwrap().d_inode).unwrap().i_rdev,
        0
    );
    // Directory type rejected by may_mknod.
    assert_eq!(
        filename_mknodat(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            b"dir",
            S_IFDIR | 0o755,
            0,
            &mut || Ok(parent),
            &mut || 0
        ),
        -1
    );
    // Parent resolution failure propagates.
    assert_eq!(
        filename_mknodat(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            b"x",
            S_IFREG | 0o644,
            0,
            &mut || Err(-2),
            &mut || panic!("no write gate")
        ),
        -2
    );
}

#[test]
fn mkdirat_creates_directory() {
    let (_reg, mut inodes, mut dentries, root) = setup();
    let parent = Path {
        mnt: 0,
        dentry: root,
    };
    assert_eq!(
        filename_mkdirat(
            &mut inodes,
            &mut dentries,
            b"subdir",
            0o755,
            &mut || Ok(parent),
            &mut || 0
        ),
        0
    );
    let d = dentries.d_lookup(root, b"subdir").unwrap();
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!(inode.i_mode, S_IFDIR | 0o755);
    assert_eq!(inode.i_nlink, 2);
}
