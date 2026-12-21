//! `notify_change` / `simple_setattr` /
//! `setattr_copy` host cells (fs/attr.c:427;
//! fs/libfs.c:887).

use fs_core::attr_privs::{ATTR_KILL_PRIV, ATTR_KILL_SGID, ATTR_KILL_SUID};
use fs_core::chmod::{Iattr, ATTR_CTIME, ATTR_MODE, ATTR_UID};
use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::notify::*;
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

fn world(mode: u32, uid: u32, gid: u32) -> (FileSystemRegistry, InodeTable, DentryTable, usize) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let ino = inodes.new_inode(sb).unwrap();
    inodes.get_mut(ino).unwrap().i_mode = mode;
    inodes.get_mut(ino).unwrap().i_uid = uid;
    inodes.get_mut(ino).unwrap().i_gid = gid;
    let d = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(d, ino);
    (reg, inodes, dentries, d)
}

#[test]
fn notify_change_mode_and_times() {
    let (reg, mut inodes, dentries, d) = world(S_IFREG | 0o644, 1000, 100);
    let cred = Cred::new(1000, 100);
    let mut attr = Iattr {
        ia_valid: ATTR_MODE | ATTR_CTIME,
        ia_mode: S_IFREG | 0o600,
        ..Default::default()
    };
    assert_eq!(
        notify_change(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            d,
            &mut attr,
            42,
            None,
            &mut || 0
        ),
        0
    );
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!(inode.i_mode, S_IFREG | 0o600);
    assert_eq!(inode.i_ctime, 42);
    // atime/mtime bits were not set: untouched.
    assert_eq!(inode.i_atime, 0);
    assert_eq!(inode.i_mtime, 0);
    // Symlink mode change: -EOPNOTSUPP.
    let (reg, mut inodes, dentries, d) = world(S_IFLNK | 0o777, 1000, 100);
    let mut attr = Iattr {
        ia_valid: ATTR_MODE,
        ia_mode: S_IFLNK | 0o644,
        ..Default::default()
    };
    assert_eq!(
        notify_change(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            d,
            &mut attr,
            42,
            None,
            &mut || 0
        ),
        -95
    );
    // Non-owner mode change: -EPERM.
    let (reg, mut inodes, dentries, d) = world(S_IFREG | 0o644, 1000, 100);
    let mut attr = Iattr {
        ia_valid: ATTR_MODE,
        ia_mode: S_IFREG | 0o600,
        ..Default::default()
    };
    assert_eq!(
        notify_change(
            &reg,
            &Cred::new(2000, 2000),
            &dentries,
            &mut inodes,
            d,
            &mut attr,
            42,
            None,
            &mut || 0
        ),
        -1
    );
}

#[test]
fn notify_change_kill_bits() {
    let (reg, mut inodes, dentries, d) = world(S_IFREG | 0o6755, 1000, 100);
    let cred = Cred::new(1000, 100);
    // Only KILL bits: returns 0 without touching the
    // inode (the mode translation is dropped by the
    // early return only when nothing else applies;
    // here KILL_SUID/SGID translate to ATTR_MODE,
    // so the mode is updated through simple_setattr).
    let mut attr = Iattr {
        ia_valid: ATTR_KILL_SUID | ATTR_KILL_SGID,
        ..Default::default()
    };
    assert_eq!(
        notify_change(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            d,
            &mut attr,
            42,
            None,
            &mut || 0
        ),
        0
    );
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!(inode.i_mode & 0o6000, 0);
    // KILL_PRIV seam error propagates.
    let mut attr = Iattr {
        ia_valid: ATTR_KILL_SUID | ATTR_KILL_PRIV,
        ..Default::default()
    };
    assert_eq!(
        notify_change(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            d,
            &mut attr,
            42,
            None,
            &mut || -5
        ),
        -5
    );
}

#[test]
fn simple_setattr_uid_gate() {
    let (reg, mut inodes, dentries, d) = world(S_IFREG | 0o644, 1000, 100);
    let inode_handle = dentries.get(d).unwrap().d_inode;
    // Non-owner without CAP_CHOWN: -EPERM.
    let mut attr = Iattr {
        ia_valid: ATTR_UID,
        ia_uid: 2000,
        ..Default::default()
    };
    assert_eq!(
        simple_setattr(&Cred::new(2000, 2000), &mut inodes, inode_handle, &mut attr),
        -1
    );
    // Owner keeping the uid: ok.
    let mut attr = Iattr {
        ia_valid: ATTR_UID,
        ia_uid: 1000,
        ..Default::default()
    };
    assert_eq!(
        simple_setattr(&Cred::new(1000, 1000), &mut inodes, inode_handle, &mut attr),
        0
    );
    let _ = reg;
}
