//! `vfs_setxattr` / `vfs_getxattr` /
//! `vfs_removexattr` / `vfs_listxattr` host cells
//! (fs/xattr.c).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
use fs_core::xattr::*;
use fs_core::*;

fn world(
    mode: u32,
    uid: u32,
) -> (
    FileSystemRegistry,
    InodeTable,
    DentryTable,
    Vec<XattrStore>,
    usize,
) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let ino = inodes.new_inode(sb).unwrap();
    inodes.get_mut(ino).unwrap().i_mode = mode;
    inodes.get_mut(ino).unwrap().i_uid = uid;
    inodes.get_mut(ino).unwrap().xattr_enabled = true;
    let d = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(d, ino);
    (reg, inodes, dentries, vec![XattrStore::new(ino)], d)
}

#[test]
fn set_get_list_remove() {
    let (reg, inodes, dentries, mut stores, d) = world(S_IFREG | 0o644, 1000);
    let cred = Cred::new(1000, 1000);
    assert_eq!(
        vfs_setxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mut stores,
            d,
            b"user.foo",
            b"bar",
            0
        ),
        0
    );
    // Size query, then copy.
    assert_eq!(
        vfs_getxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &stores,
            d,
            b"user.foo",
            None
        ),
        Ok(3)
    );
    let mut buf = [0u8; 8];
    assert_eq!(
        vfs_getxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &stores,
            d,
            b"user.foo",
            Some(&mut buf)
        ),
        Ok(3)
    );
    assert_eq!(&buf[..3], b"bar");
    // Too-small buffer: -ERANGE.
    let mut small = [0u8; 2];
    assert_eq!(
        vfs_getxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &stores,
            d,
            b"user.foo",
            Some(&mut small)
        ),
        Err(-34)
    );
    // Missing attribute: -ENODATA.
    assert_eq!(
        vfs_getxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &stores,
            d,
            b"user.missing",
            None
        ),
        Err(-61)
    );
    // XATTR_CREATE on an existing name: -EEXIST; REPLACE on a missing one: -ENODATA.
    assert_eq!(
        vfs_setxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mut stores,
            d,
            b"user.foo",
            b"x",
            XATTR_CREATE
        ),
        -17
    );
    assert_eq!(
        vfs_setxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mut stores,
            d,
            b"user.nope",
            b"x",
            XATTR_REPLACE
        ),
        -61
    );
    // List: names NUL-terminated.
    assert_eq!(
        vfs_listxattr(&reg, &cred, &dentries, &inodes, &stores, d, None),
        Ok(9)
    ); // "user.foo\0"
    let mut list = [0u8; 16];
    assert_eq!(
        vfs_listxattr(&reg, &cred, &dentries, &inodes, &stores, d, Some(&mut list)),
        Ok(9)
    );
    assert_eq!(&list[..9], b"user.foo\0");
    // Remove.
    assert_eq!(
        vfs_removexattr(&reg, &cred, &dentries, &inodes, &mut stores, d, b"user.foo"),
        0
    );
    assert_eq!(
        vfs_getxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &stores,
            d,
            b"user.foo",
            None
        ),
        Err(-61)
    );
}

#[test]
fn xattr_namespace_and_type_gates() {
    let (reg, inodes, dentries, mut stores, d) = world(S_IFREG | 0o644, 1000);
    let cred = Cred::new(1000, 1000);
    // security.* / system.* resolve out of the generic handler.
    assert_eq!(
        vfs_setxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mut stores,
            d,
            b"security.selinux",
            b"x",
            0
        ),
        -95
    );
    // trusted.* needs CAP_SYS_ADMIN.
    assert_eq!(
        vfs_setxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mut stores,
            d,
            b"trusted.foo",
            b"x",
            0
        ),
        -1
    );
    assert_eq!(
        vfs_setxattr(
            &reg,
            &Cred::new(1000, 1000).with_cap(CAP_SYS_ADMIN),
            &dentries,
            &inodes,
            &mut stores,
            d,
            b"trusted.foo",
            b"x",
            0
        ),
        -95
    );
    // user.* on a FIFO: -ENODATA (write → -EPERM).
    let (reg, inodes, dentries, mut stores, d) = world(S_IFIFO | 0o644, 1000);
    assert_eq!(
        vfs_setxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mut stores,
            d,
            b"user.foo",
            b"x",
            0
        ),
        -1
    );
    // Bare "user." with no suffix: -EINVAL.
    let (reg, inodes, dentries, mut stores, d) = world(S_IFREG | 0o644, 1000);
    assert_eq!(
        vfs_setxattr(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mut stores,
            d,
            b"user.",
            b"x",
            0
        ),
        -22
    );
    // xattr disabled on the inode: -EOPNOTSUPP.
    let mut inodes2 = inodes.clone();
    inodes2
        .get_mut(dentries.get(d).unwrap().d_inode)
        .unwrap()
        .xattr_enabled = false;
    assert_eq!(
        vfs_setxattr(
            &reg,
            &cred,
            &dentries,
            &inodes2,
            &mut stores,
            d,
            b"user.foo",
            b"x",
            0
        ),
        -95
    );
}
