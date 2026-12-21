//! VFS core host cells (fs/inode.c, fs/dcache.c,
//! fs/super.c, fs/mount.c, fs/namei.c).

use fs_core::create::*;
use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::lookup::*;
use fs_core::mount::{MountTable, Path};
use fs_core::superblock::*;
use fs_core::*;

fn mk_sb(reg: &mut FileSystemRegistry, fs_type: &[u8]) -> usize {
    reg.sget(fs_type, 0, |sb| {
        sb.s_blocksize = 4096;
        sb.s_blocksize_bits = 12;
    })
    .unwrap()
}

#[test]
fn register_unregister_filesystem() {
    let mut reg = FileSystemRegistry::default();
    let mut fs_type = FileSystemType {
        name_len: 8,
        ..Default::default()
    };
    fs_type.name[..8].copy_from_slice(b"devtmpfs");
    assert_eq!(reg.register_filesystem(fs_type), 0);
    assert_eq!(reg.find_type(b"devtmpfs"), Some(0));
    assert!(reg.unregister_filesystem(b"devtmpfs"));
    assert_eq!(reg.find_type(b"devtmpfs"), None);
    assert!(!reg.unregister_filesystem(b"devtmpfs"));
    // Re-registration after removal succeeds.
    assert_eq!(reg.register_filesystem(fs_type), 0);
}

#[test]
fn inode_alloc_iget_iput() {
    let mut inodes = InodeTable::default();
    let h = inodes.alloc_inode(0).unwrap();
    assert_eq!(inodes.get(h).unwrap().count, 1);
    assert!(inodes.ihold(h));
    assert_eq!(inodes.get(h).unwrap().count, 2);
    assert!(inodes.iput(h));
    assert_eq!(inodes.get(h).unwrap().count, 1);
    assert!(inodes.iput(h));
    assert_eq!(inodes.get(h), None);
    // iget_locked finds existing, allocates otherwise.
    let h2 = inodes.iget_locked(0, 42).unwrap();
    assert_eq!(inodes.get(h2).unwrap().i_ino, 42);
    let h3 = inodes.iget_locked(0, 42).unwrap();
    assert_eq!(h3, h2);
    assert_eq!(inodes.get(h2).unwrap().count, 2);
    assert_eq!(inodes.allocated_count(), 1);
}

#[test]
fn dentry_lifecycle() {
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(0).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, dir);
    assert!(!dentries.get(root).unwrap().is_negative());
    let child = dentries.d_alloc(root, b"foo").unwrap();
    assert!(dentries.get(child).unwrap().is_negative());
    dentries.d_add(child, inodes.new_inode(0).unwrap());
    assert!(dentries.get(child).unwrap().hashed);
    assert_eq!(dentries.d_lookup(root, b"foo"), Some(child));
    assert_eq!(dentries.d_lookup(root, b"bar"), None);
    assert_eq!(dentries.dget(child), Some(child));
    assert!(dentries.dput(child));
    assert!(dentries.dput(child));
    dentries.d_drop(child);
    assert!(!dentries.get(child).unwrap().hashed);
}

#[test]
fn sget_reuses_superblock() {
    let mut reg = FileSystemRegistry::default();
    let fs_type = FileSystemType {
        name_len: 8,
        ..Default::default()
    };
    let mut t = fs_type;
    t.name[..8].copy_from_slice(b"devtmpfs");
    assert_eq!(reg.register_filesystem(t), 0);
    assert_eq!(reg.register_filesystem(t), -16); // duplicate
    let sb1 = mk_sb(&mut reg, b"devtmpfs");
    let sb2 = mk_sb(&mut reg, b"devtmpfs");
    assert_eq!(sb1, sb2);
    assert!(reg.sput(sb1));
    // Count reached zero: the superblock is torn down.
    assert!(reg.superblocks[sb1].is_none());
}

#[test]
fn mount_nodev_and_bind() {
    let mut mounts = MountTable::default();
    let sb = 0usize;
    let m = mounts.mount_nodev(sb, 5, MS_RDONLY).unwrap();
    assert_eq!(mounts.get(m).unwrap().mnt_sb, sb);
    assert_eq!(mounts.get(m).unwrap().mnt_root, 5);
    assert!(mounts.get(m).unwrap().mnt_flags & MS_RDONLY != 0);
    let bound = mounts.mount_bind(m, 7, 9).unwrap();
    let b = mounts.get(bound).unwrap();
    assert_eq!(b.mnt_parent, 7);
    assert_eq!(b.mnt_mountpoint, 9);
    assert_eq!(b.mnt_root, 5);
    assert_eq!(mounts.find_by_id(mounts.get(m).unwrap().mnt_id), Some(m));
    assert!(mounts.mntget(m));
    assert!(mounts.mntput(m));
}

#[test]
fn lookup_and_walk() {
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(0).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, dir);
    let sub = dentries.d_alloc(root, b"dev").unwrap();
    let sub_inode = inodes.new_inode(0).unwrap();
    inodes.get_mut(sub_inode).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_add(sub, sub_inode);
    assert_eq!(
        vfs_lookup(&dentries, &inodes, root, b"dev"),
        Ok(LookupResult::Found(sub))
    );
    assert_eq!(
        vfs_lookup(&dentries, &inodes, root, b"nope"),
        Ok(LookupResult::Absent)
    );
    let mounts = MountTable::default();
    assert_eq!(
        walk_component(&dentries, &inodes, &mounts, 0, root, b"dev", 0),
        Ok((0, sub))
    );
    assert_eq!(
        walk_component(&dentries, &inodes, &mounts, 0, root, b"..", 0),
        Ok((0, root))
    );
    assert_eq!(
        walk_component(&dentries, &inodes, &mounts, 0, sub, b"..", 0),
        Ok((0, root))
    );
    assert_eq!(
        walk_component(&dentries, &inodes, &mounts, 0, root, b"nope", 0),
        Err(-ENOENT)
    );
}

#[test]
fn dentry_name_max_255() {
    // NAME_MAX is 255 (uapi/linux/limits.h): a 255-byte
    // name must be accepted, 256 rejected.
    let mut dentries = DentryTable::default();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let long = vec![b'a'; 255];
    let d = dentries.d_alloc(root, &long).unwrap();
    assert_eq!(dentries.get(d).unwrap().name_str().len(), 255);
    let too_long = vec![b'a'; 256];
    assert_eq!(dentries.d_alloc(root, &too_long), Err(-36));
}

#[test]
fn rmdir_nonempty_is_enotempty() {
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(0).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, dir);
    let sub = dentries.d_alloc(root, b"sub").unwrap();
    let sub_inode = inodes.new_inode(0).unwrap();
    inodes.get_mut(sub_inode).unwrap().i_mode = S_IFDIR | 0o755;
    inodes.get_mut(sub_inode).unwrap().i_nlink = 2;
    dentries.d_add(sub, sub_inode);
    // A hashed child entry blocks removal with -ENOTEMPTY (39).
    let child = dentries.d_alloc(sub, b"file").unwrap();
    let child_inode = inodes.new_inode(0).unwrap();
    dentries.d_add(child, child_inode);
    assert_eq!(vfs_rmdir(&mut inodes, &mut dentries, root, sub), -39);
}

#[test]
fn mkdir_mknod_unlink_rmdir() {
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(0).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, dir);
    // mkdir
    let child = dentries.d_alloc(root, b"dev").unwrap();
    assert_eq!(
        vfs_mkdir(
            &mut inodes,
            &mut dentries,
            root,
            child,
            0o755,
            |inodes, _| { inodes.new_inode(0) }
        ),
        0
    );
    assert!(inodes
        .get(dentries.get(child).unwrap().d_inode)
        .unwrap()
        .is_dir());
    // Existing entry: -EEXIST.
    let dup = dentries.d_alloc(root, b"dev").unwrap();
    assert_eq!(
        vfs_mkdir(&mut inodes, &mut dentries, root, dup, 0o755, |inodes, _| {
            inodes.new_inode(0)
        }),
        -17
    );
    // mknod char device.
    let tty = dentries.d_alloc(root, b"tty0").unwrap();
    assert_eq!(
        vfs_mknod(
            &mut inodes,
            &mut dentries,
            root,
            tty,
            S_IFCHR | 0o600,
            0x104,
            |inodes, _| { inodes.new_inode(0) }
        ),
        0
    );
    let tty_inode = inodes.get(dentries.get(tty).unwrap().d_inode).unwrap();
    assert!(tty_inode.is_chrdev());
    assert_eq!(tty_inode.i_rdev, 0x104);
    // Directory type via mknod: -EISDIR.
    let bad = dentries.d_alloc(root, b"bad").unwrap();
    assert_eq!(
        vfs_mknod(
            &mut inodes,
            &mut dentries,
            root,
            bad,
            S_IFDIR | 0o755,
            0,
            |inodes, _| { inodes.new_inode(0) }
        ),
        -21
    );
    // unlink decrements nlink (the caller iputs).
    assert_eq!(vfs_unlink(&mut inodes, &mut dentries, root, tty), 0);
    assert_eq!(
        inodes
            .get(dentries.get(tty).unwrap().d_inode)
            .unwrap()
            .i_nlink,
        0
    );
    // rmdir on the now-unhashed directory.
    assert_eq!(vfs_rmdir(&mut inodes, &mut dentries, root, child), 0);
    assert_eq!(mknod_capable(false), -EPERM);
    assert_eq!(mknod_capable(true), 0);
    let _ = Path::default();
}
