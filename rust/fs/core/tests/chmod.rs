//! `chmod_common` / `vfs_fchmod` / `may_setattr` /
//! `setattr_prepare` host cells
//! (fs/open.c:667, 700; fs/attr.c:161, 372).

use fs_core::chmod::*;
use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::open::{FileTable, O_RDWR};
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

fn add_file(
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
    let d = dentries.d_alloc(parent, b"f").unwrap();
    dentries.d_add(d, i);
    d
}

#[test]
fn chmod_common_owner_and_type_bits() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 1000);
    let d = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let path = Path { mnt: 0, dentry: d };
    assert_eq!(
        chmod_common(&reg, &cred, &dentries, &mut inodes, path, 0o600),
        0
    );
    assert_eq!(
        inodes.get(dentries.get(d).unwrap().d_inode).unwrap().i_mode,
        S_IFREG | 0o600
    );
    // Stranger: -EPERM (setattr_prepare owner rule).
    assert_eq!(
        chmod_common(
            &reg,
            &Cred::new(2000, 2000),
            &dentries,
            &mut inodes,
            path,
            0o777
        ),
        -1
    );
    // CAP_FOWNER allows it.
    assert_eq!(
        chmod_common(
            &reg,
            &Cred::new(2000, 2000).with_cap(CAP_FOWNER),
            &dentries,
            &mut inodes,
            path,
            0o777
        ),
        0
    );
    // Symlink: -EOPNOTSUPP.
    let d = add_file(&mut inodes, &mut dentries, root, S_IFLNK | 0o777, 1000);
    assert_eq!(
        chmod_common(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            Path { mnt: 0, dentry: d },
            0o644
        ),
        -95
    );
    // Immutable: -EPERM (may_setattr).
    let d = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    inodes
        .get_mut(dentries.get(d).unwrap().d_inode)
        .unwrap()
        .i_flags |= S_IMMUTABLE;
    assert_eq!(
        chmod_common(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            Path { mnt: 0, dentry: d },
            0o600
        ),
        -1
    );
}

#[test]
fn setattr_prepare_setgid_and_chown() {
    let mut inodes = InodeTable::default();
    let i = inodes.new_inode(0).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFREG | 0o644;
    inodes.get_mut(i).unwrap().i_uid = 1000;
    inodes.get_mut(i).unwrap().i_gid = 100;
    let inode = *inodes.get(i).unwrap();
    let cred = Cred::new(1000, 1000);
    // Setgid bit kept when the caller is in the group.
    let mut attr = Iattr {
        ia_valid: ATTR_MODE,
        ia_mode: S_IFREG | 0o2755,
        ..Default::default()
    };
    assert_eq!(setattr_prepare(&Cred::new(1000, 100), &inode, &mut attr), 0);
    assert!(attr.ia_mode & S_ISGID != 0);
    // Setgid cleared for a non-member owner.
    let mut attr = Iattr {
        ia_valid: ATTR_MODE,
        ia_mode: S_IFREG | 0o2755,
        ..Default::default()
    };
    let mut cred2 = Cred::new(1000, 2000);
    cred2.groups[0] = 2000;
    cred2.ngroups = 1;
    assert_eq!(setattr_prepare(&cred2, &inode, &mut attr), 0);
    assert_eq!(attr.ia_mode & S_ISGID, 0);
    // chown by a non-owner without CAP_CHOWN: -EPERM.
    let mut attr = Iattr {
        ia_valid: ATTR_UID,
        ia_uid: 2000,
        ..Default::default()
    };
    assert_eq!(
        setattr_prepare(&Cred::new(2000, 2000), &inode, &mut attr),
        -1
    );
    // chgrp by the owner into their own group: ok.
    let mut attr = Iattr {
        ia_valid: ATTR_GID,
        ia_gid: 100,
        ..Default::default()
    };
    assert_eq!(setattr_prepare(&cred, &inode, &mut attr), 0);
}

#[test]
fn vfs_fchmod_through_file() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 1000);
    let d = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(h).unwrap().f_path = Path { mnt: 0, dentry: d };
    assert_eq!(
        vfs_fchmod(&reg, &cred, &files, &dentries, &mut inodes, h, 0o400),
        0
    );
    assert_eq!(
        inodes.get(dentries.get(d).unwrap().d_inode).unwrap().i_mode,
        S_IFREG | 0o400
    );
    assert_eq!(
        vfs_fchmod(&reg, &cred, &files, &dentries, &mut inodes, 31, 0o400),
        -9
    );
}

#[test]
fn may_setattr_touch_rule() {
    let (reg, mut inodes, _d, _root) = setup();
    let i = inodes.new_inode(0).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFREG | 0o600;
    inodes.get_mut(i).unwrap().i_uid = 1000;
    let inode = *inodes.get(i).unwrap();
    // Touch by a stranger without write permission: -EACCES.
    assert_eq!(
        may_setattr(&reg, &Cred::new(2000, 2000), &inode, ATTR_TOUCH),
        -13
    );
    // Touch by the owner: ok.
    assert_eq!(
        may_setattr(&reg, &Cred::new(1000, 1000), &inode, ATTR_TOUCH),
        0
    );
}
