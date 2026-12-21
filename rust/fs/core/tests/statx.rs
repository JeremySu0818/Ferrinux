//! `vfs_statx_path` / `vfs_statx` / `vfs_statx_fd`
//! host cells (fs/stat.c:300, 350, 321).

use fs_core::access::AT_SYMLINK_NOFOLLOW;
use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::{MountTable, Path};
use fs_core::open::FileTable;
use fs_core::stat::{STATX_ATTR_MOUNT_ROOT, STATX_BASIC_STATS, STATX_MNT_ID, STATX_MNT_ID_UNIQUE};
use fs_core::statx::*;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

struct World {
    reg: FileSystemRegistry,
    inodes: InodeTable,
    dentries: DentryTable,
    mounts: MountTable,
    files: FileTable,
    mnt: usize,
    root: usize,
    file: usize,
}

fn world() -> World {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut mounts = MountTable::default();
    let files = FileTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(sb).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, dir);
    let mnt = mounts.alloc_vfsmnt().unwrap();
    mounts.get_mut(mnt).unwrap().mnt_root = root;
    mounts.get_mut(mnt).unwrap().mnt_sb = sb;
    let file_ino = inodes.new_inode(sb).unwrap();
    inodes.get_mut(file_ino).unwrap().i_mode = S_IFREG | 0o644;
    inodes.get_mut(file_ino).unwrap().i_uid = 1000;
    let file = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(file, file_ino);
    World {
        reg,
        inodes,
        dentries,
        mounts,
        files,
        mnt,
        root,
        file,
    }
}

#[test]
fn statx_path_mnt_id_and_mount_root() {
    let w = world();
    let path = Path {
        mnt: w.mnt,
        dentry: w.file,
    };
    let stat = vfs_statx_path(
        &w.mounts,
        &w.reg,
        &w.dentries,
        &w.inodes,
        path,
        0,
        STATX_BASIC_STATS,
        None,
    )
    .unwrap();
    // Plain request: mnt_id is the xa id (1), not unique.
    assert_eq!(stat.mnt_id, 1);
    assert_ne!(stat.result_mask & STATX_MNT_ID, 0);
    assert_eq!(stat.result_mask & STATX_MNT_ID_UNIQUE, 0);
    // Non-root dentry: no MOUNT_ROOT attribute, but the mask advertises it.
    assert_eq!(stat.attributes & STATX_ATTR_MOUNT_ROOT, 0);
    assert_ne!(stat.attributes_mask & STATX_ATTR_MOUNT_ROOT, 0);
    // Root dentry: MOUNT_ROOT set.
    let root_path = Path {
        mnt: w.mnt,
        dentry: w.root,
    };
    let stat = vfs_statx_path(
        &w.mounts,
        &w.reg,
        &w.dentries,
        &w.inodes,
        root_path,
        0,
        STATX_BASIC_STATS,
        None,
    )
    .unwrap();
    assert_ne!(stat.attributes & STATX_ATTR_MOUNT_ROOT, 0);
    // Unique request: the global counter value.
    let stat = vfs_statx_path(
        &w.mounts,
        &w.reg,
        &w.dentries,
        &w.inodes,
        path,
        0,
        STATX_MNT_ID_UNIQUE,
        None,
    )
    .unwrap();
    assert_eq!(stat.mnt_id, 1); // first allocation: counter starts at 1
    assert_ne!(stat.result_mask & STATX_MNT_ID_UNIQUE, 0);
    // Second mount gets unique id 2.
    let mut mounts = w.mounts.clone();
    let m2 = mounts.alloc_vfsmnt().unwrap();
    assert_eq!(mounts.get(m2).unwrap().mnt_id_unique, 2);
}

#[test]
fn statx_flags_and_lookup() {
    let w = world();
    let path = Path {
        mnt: w.mnt,
        dentry: w.file,
    };
    // Unknown flag: -EINVAL.
    assert_eq!(
        vfs_statx(
            &w.mounts,
            &w.reg,
            &w.dentries,
            &w.inodes,
            0x10000,
            STATX_BASIC_STATS,
            &mut |_| panic!("no lookup"),
            None
        ),
        Err(-22)
    );
    // Lookup failure propagates.
    assert_eq!(
        vfs_statx(
            &w.mounts,
            &w.reg,
            &w.dentries,
            &w.inodes,
            0,
            STATX_BASIC_STATS,
            &mut |_| Err(-2),
            None
        ),
        Err(-2)
    );
    // Lookup receives LOOKUP_FOLLOW | LOOKUP_AUTOMOUNT by default.
    let mut seen = 0;
    let stat = vfs_statx(
        &w.mounts,
        &w.reg,
        &w.dentries,
        &w.inodes,
        0,
        STATX_BASIC_STATS,
        &mut |flags| {
            seen = flags;
            Ok(path)
        },
        None,
    )
    .unwrap();
    assert_eq!(seen, LOOKUP_FOLLOW | LOOKUP_AUTOMOUNT);
    assert_eq!(stat.mnt_id, 1);
    // AT_SYMLINK_NOFOLLOW + AT_NO_AUTOMOUNT: no lookup bits.
    let stat = vfs_statx(
        &w.mounts,
        &w.reg,
        &w.dentries,
        &w.inodes,
        AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT,
        STATX_BASIC_STATS,
        &mut |flags| {
            assert_eq!(flags, 0);
            Ok(path)
        },
        None,
    )
    .unwrap();
    assert_eq!(stat.mnt_id, 1);
}

#[test]
fn statx_fd_legs() {
    let mut w = world();
    let path = Path {
        mnt: w.mnt,
        dentry: w.file,
    };
    let f = w.files.alloc_empty_file(0).unwrap();
    w.files.get_mut(f).unwrap().f_path = path;
    // Bad flag: -EINVAL.
    assert_eq!(
        vfs_statx_fd(
            &w.files,
            &w.mounts,
            &w.reg,
            &w.dentries,
            &w.inodes,
            f,
            0x10000,
            STATX_BASIC_STATS,
            None
        ),
        Err(-22)
    );
    // Unknown fd: -EBADF.
    assert_eq!(
        vfs_statx_fd(
            &w.files,
            &w.mounts,
            &w.reg,
            &w.dentries,
            &w.inodes,
            999,
            0,
            STATX_BASIC_STATS,
            None
        ),
        Err(-9)
    );
    let stat = vfs_statx_fd(
        &w.files,
        &w.mounts,
        &w.reg,
        &w.dentries,
        &w.inodes,
        f,
        0,
        STATX_BASIC_STATS,
        None,
    )
    .unwrap();
    assert_eq!(stat.mnt_id, 1);
    assert_eq!(stat.mode, S_IFREG | 0o644);
}
