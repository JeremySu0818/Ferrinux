//! `vfs_statfs` / `statfs_by_dentry` /
//! `user_statfs` / `fd_statfs` / `vfs_get_fsid`
//! host cells (fs/statfs.c).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::{MountTable, Path};
use fs_core::open::FileTable;
use fs_core::statfs::*;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

struct World {
    reg: FileSystemRegistry,
    dentries: DentryTable,
    mounts: MountTable,
    files: FileTable,
    sb: usize,
    mnt: usize,
    root: usize,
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
    World {
        reg,
        dentries,
        mounts,
        files,
        sb,
        mnt,
        root,
    }
}

fn ramfs_statfs(buf: &mut Kstatfs) -> i32 {
    buf.f_type = 0x858458f6; // TMPFS_MAGIC
    buf.f_bsize = 4096;
    buf.f_blocks = 1_000_000;
    buf.f_bfree = 900_000;
    buf.f_bavail = 800_000;
    buf.f_files = 100_000;
    buf.f_ffree = 90_000;
    buf.f_fsid = [0x1122_3344, 0x5566_7788];
    buf.f_namelen = 255;
    0
}

#[test]
fn statfs_by_dentry_frsize_default_and_enosys() {
    let w = world();
    // No s_op->statfs hook: -ENOSYS.
    assert_eq!(statfs_by_dentry(&w.dentries, w.root, None), Err(-38));
    // Hook leaving f_frsize 0 defaults it to f_bsize.
    let buf = statfs_by_dentry(&w.dentries, w.root, Some(&mut ramfs_statfs)).unwrap();
    assert_eq!(buf.f_frsize, 4096);
    assert_eq!(buf.f_blocks, 1_000_000);
    // Hook error propagates.
    assert_eq!(
        statfs_by_dentry(&w.dentries, w.root, Some(&mut |_| -5)),
        Err(-5)
    );
    // Unknown dentry: -ENOENT.
    assert_eq!(
        statfs_by_dentry(&w.dentries, 999, Some(&mut ramfs_statfs)),
        Err(-2)
    );
}

#[test]
fn vfs_statfs_flag_stamping() {
    let mut w = world();
    let path = Path {
        mnt: w.mnt,
        dentry: w.root,
    };
    // Plain mount: ST_VALID only.
    let buf = vfs_statfs(
        &w.mounts,
        &w.reg,
        &w.dentries,
        path,
        Some(&mut ramfs_statfs),
    )
    .unwrap();
    assert_eq!(buf.f_flags, i64::from(ST_VALID));
    // Mount flags + sb flags stamp through.
    w.mounts.get_mut(w.mnt).unwrap().mnt_flags = MNT_READONLY | MNT_NOSUID | MNT_RELATIME;
    w.reg.get_mut(w.sb).unwrap().s_flags = SB_RDONLY | SB_SYNCHRONOUS | SB_MANDLOCK;
    let buf = vfs_statfs(
        &w.mounts,
        &w.reg,
        &w.dentries,
        path,
        Some(&mut ramfs_statfs),
    )
    .unwrap();
    assert_eq!(
        buf.f_flags,
        i64::from(ST_VALID | ST_RDONLY | ST_NOSUID | ST_RELATIME | ST_SYNCHRONOUS | ST_MANDLOCK)
    );
    // fsid leg.
    assert_eq!(
        vfs_get_fsid(&w.dentries, w.root, Some(&mut ramfs_statfs)),
        Ok([0x1122_3344, 0x5566_7788])
    );
}

#[test]
fn user_and_fd_statfs() {
    let mut w = world();
    let path = Path {
        mnt: w.mnt,
        dentry: w.root,
    };
    // user_statfs passes LOOKUP_FOLLOW | LOOKUP_AUTOMOUNT.
    let buf = user_statfs(
        &w.mounts,
        &w.reg,
        &w.dentries,
        &mut |flags| {
            assert_eq!(flags, LOOKUP_FOLLOW | LOOKUP_AUTOMOUNT);
            Ok(path)
        },
        Some(&mut ramfs_statfs),
    )
    .unwrap();
    assert_eq!(buf.f_blocks, 1_000_000);
    // Lookup failure propagates.
    assert_eq!(
        user_statfs(
            &w.mounts,
            &w.reg,
            &w.dentries,
            &mut |_| Err(-2),
            Some(&mut ramfs_statfs)
        ),
        Err(-2)
    );
    // fd_statfs: unknown fd -EBADF; known fd stamps flags.
    assert_eq!(
        fd_statfs(
            &w.files,
            &w.mounts,
            &w.reg,
            &w.dentries,
            999,
            Some(&mut ramfs_statfs)
        ),
        Err(-9)
    );
    let f = w.files.alloc_empty_file(0).unwrap();
    w.files.get_mut(f).unwrap().f_path = path;
    let buf = fd_statfs(
        &w.files,
        &w.mounts,
        &w.reg,
        &w.dentries,
        f,
        Some(&mut ramfs_statfs),
    )
    .unwrap();
    assert_eq!(buf.f_flags, i64::from(ST_VALID));
}
