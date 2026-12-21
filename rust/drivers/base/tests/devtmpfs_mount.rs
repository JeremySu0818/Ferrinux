//! `devtmpfs_init` / `devtmpfs_mount` host cells
//! (drivers/base/devtmpfs.c:411-540) on fs-core tables.

use drivers_base::devtmpfs_mount::*;
use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::MountTable;
use fs_core::superblock::FileSystemRegistry;
use fs_core::{NIL, S_IFDIR};

fn fresh() -> (FileSystemRegistry, InodeTable, DentryTable, MountTable) {
    (
        FileSystemRegistry::default(),
        InodeTable::default(),
        DentryTable::default(),
        MountTable::default(),
    )
}

#[test]
fn kern_mount_builds_root_and_mount() {
    let (mut reg, mut inodes, mut dentries, mut mounts) = fresh();
    let (sb, root, mnt) =
        vfs_kern_mount(&mut reg, &mut inodes, &mut dentries, &mut mounts, b"devtmpfs", 0, DEVTMPFS_MFLAGS)
            .unwrap();
    let sb_obj = reg.get(sb).unwrap();
    assert_eq!(sb_obj.s_root, root);
    assert_eq!(&sb_obj.s_type[..sb_obj.s_type_len], b"devtmpfs");
    let root_d = dentries.get(root).unwrap();
    assert!(root_d.d_inode != NIL);
    assert_eq!(root_d.sb, sb);
    let root_i = inodes.get(root_d.d_inode).unwrap();
    assert_eq!(root_i.i_mode & 0o170000, S_IFDIR);
    assert_eq!(root_i.i_nlink, 2);
    let m = mounts.get(mnt).unwrap();
    assert_eq!(m.mnt_sb, sb);
    assert_eq!(m.mnt_root, root);
    assert_eq!(m.mnt_flags, DEVTMPFS_MFLAGS);
    assert_eq!(DEVTMPFS_MFLAGS, 0x0001_000A);
}

#[test]
fn kern_mount_reuses_superblock() {
    let (mut reg, mut inodes, mut dentries, mut mounts) = fresh();
    let (sb1, _, _) =
        vfs_kern_mount(&mut reg, &mut inodes, &mut dentries, &mut mounts, b"devtmpfs", 0, 0).unwrap();
    let (sb2, _, _) =
        vfs_kern_mount(&mut reg, &mut inodes, &mut dentries, &mut mounts, b"devtmpfs", 0, 0).unwrap();
    assert_eq!(sb1, sb2);
    assert_eq!(mounts.allocated_count(), 2);
}

#[test]
fn init_registers_type_and_thread_gate() {
    let (mut reg, mut inodes, mut dentries, mut mounts) = fresh();
    assert_eq!(
        devtmpfs_init(&mut reg, &mut inodes, &mut dentries, &mut mounts, true),
        DevtmpfsInitOutcome::Initialized
    );
    assert_eq!(reg.find_type(b"devtmpfs"), Some(0));
    // Second init: duplicate registration is -EBUSY.
    assert_eq!(
        devtmpfs_init(&mut reg, &mut inodes, &mut dentries, &mut mounts, true),
        DevtmpfsInitOutcome::RegisterFailed(-16)
    );
    // Thread failure unregisters the type (upstream
    // unwind) and surfaces -ENOMEM.
    let (mut reg, mut inodes, mut dentries, mut mounts) = fresh();
    assert_eq!(
        devtmpfs_init(&mut reg, &mut inodes, &mut dentries, &mut mounts, false),
        DevtmpfsInitOutcome::ThreadFailed(-12)
    );
    assert_eq!(reg.find_type(b"devtmpfs"), None);
    // Retry after a thread failure succeeds.
    assert_eq!(
        devtmpfs_init(&mut reg, &mut inodes, &mut dentries, &mut mounts, true),
        DevtmpfsInitOutcome::Initialized
    );
}

#[test]
fn mount_gates_and_bind() {
    let (mut reg, mut inodes, mut dentries, mut mounts) = fresh();
    let mp = dentries.d_alloc(NIL, b"dev").unwrap();
    // Disabled: NIL path, no mount created.
    let p = devtmpfs_mount(false, true, &mut reg, &mut inodes, &mut dentries, &mut mounts, mp).unwrap();
    assert_eq!((p.mnt, p.dentry), (NIL, NIL));
    assert_eq!(mounts.allocated_count(), 0);
    // Thread not running: NIL path, no mount created.
    let p = devtmpfs_mount(true, false, &mut reg, &mut inodes, &mut dentries, &mut mounts, mp).unwrap();
    assert_eq!((p.mnt, p.dentry), (NIL, NIL));
    assert_eq!(mounts.allocated_count(), 0);
    // Enabled: kern-mount + bind onto the mountpoint.
    let p = devtmpfs_mount(true, true, &mut reg, &mut inodes, &mut dentries, &mut mounts, mp).unwrap();
    assert_ne!(p.mnt, NIL);
    assert_eq!(p.dentry, mp);
    let m = mounts.get(p.mnt).unwrap();
    assert_eq!(m.mnt_mountpoint, mp);
    assert_eq!(m.mnt_flags, DEVTMPFS_MFLAGS);
    assert_eq!(mounts.allocated_count(), 2);
}
