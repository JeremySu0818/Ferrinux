//! `do_readlinkat` / `vfs_readlink` /
//! `readlink_copy` host cells (fs/stat.c:572;
//! fs/namei.c:6378, 6400).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::readlink::*;
use fs_core::*;

fn world() -> (InodeTable, DentryTable, usize, usize) {
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let link = inodes.new_inode(0).unwrap();
    {
        let o = inodes.get_mut(link).unwrap();
        o.i_mode = S_IFLNK | 0o777;
        o.link_target[..12].copy_from_slice(b"/target/path");
        o.link_target_len = 12;
    }
    let ld = dentries.d_alloc(root, b"link").unwrap();
    dentries.d_instantiate(ld, link);
    let reg = inodes.new_inode(0).unwrap();
    inodes.get_mut(reg).unwrap().i_mode = S_IFREG | 0o644;
    let rd = dentries.d_alloc(root, b"plain").unwrap();
    dentries.d_instantiate(rd, reg);
    (inodes, dentries, ld, rd)
}

#[test]
fn readlink_copy_truncation() {
    let (body, n) = readlink_copy(b"hello world", 5);
    assert_eq!(n, 5);
    assert_eq!(&body[..n], b"hello");
    let (body, n) = readlink_copy(b"hi", 64);
    assert_eq!(n, 2);
    assert_eq!(&body[..n], b"hi");
}

#[test]
fn vfs_readlink_symlink_and_non_symlink() {
    let (inodes, dentries, ld, rd) = world();
    let (body, n) = vfs_readlink(&dentries, &inodes, ld, None).unwrap();
    assert_eq!(n, 12);
    assert_eq!(&body[..n], b"/target/path");
    assert_eq!(vfs_readlink(&dentries, &inodes, rd, None), Err(-22));
    // A ->readlink seam takes precedence.
    let (body, n) =
        vfs_readlink(&dentries, &inodes, rd, Some(&mut || Ok(([b'x'; 256], 1)))).unwrap();
    assert_eq!((n, body[0]), (1, b'x'));
}

#[test]
fn do_readlinkat_gates() {
    let (inodes, dentries, ld, rd) = world();
    let link_path = Path { mnt: 0, dentry: ld };
    let reg_path = Path { mnt: 0, dentry: rd };
    // bufsiz <= 0: -EINVAL.
    assert_eq!(
        do_readlinkat(&dentries, &inodes, 0, &mut || Ok((link_path, false)), None),
        Err(-22)
    );
    // Symlink: the body.
    let (body, n) =
        do_readlinkat(&dentries, &inodes, 64, &mut || Ok((link_path, false)), None).unwrap();
    assert_eq!((n, &body[..n]), (12, &b"/target/path"[..]));
    // Regular file, non-empty name: -EINVAL.
    assert_eq!(
        do_readlinkat(&dentries, &inodes, 64, &mut || Ok((reg_path, false)), None),
        Err(-22)
    );
    // Regular file, empty name: -ENOENT.
    assert_eq!(
        do_readlinkat(&dentries, &inodes, 64, &mut || Ok((reg_path, true)), None),
        Err(-2)
    );
    // Lookup failure propagates.
    assert_eq!(
        do_readlinkat(&dentries, &inodes, 64, &mut || Err(-2), None),
        Err(-2)
    );
}
