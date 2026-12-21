//! `filename_linkat` / `vfs_link` / `may_linkat`
//! host cells (fs/namei.c:1323, 1366, 5880, 5954).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::link::*;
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
    obj.i_nlink = 1;
    let d = dentries.d_alloc(parent, b"src").unwrap();
    dentries.d_add(d, i);
    d
}

#[test]
fn may_linkat_rules() {
    let (reg, mut inodes, _d, _root) = setup();
    let cred = Cred::new(2000, 2000);
    // Unprotected: always allowed.
    let i = inodes.new_inode(0).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFREG;
    inodes.get_mut(i).unwrap().i_uid = 1000;
    assert_eq!(may_linkat(&reg, &cred, inodes.get(i).unwrap(), false), 0);
    // Protected: unreadable source, stranger: -EPERM.
    assert_eq!(may_linkat(&reg, &cred, inodes.get(i).unwrap(), true), -1);
    // Protected: owner may link.
    assert_eq!(
        may_linkat(&reg, &Cred::new(1000, 1000), inodes.get(i).unwrap(), true),
        0
    );
    // Protected: safe (readable+writable) source: allowed.
    inodes.get_mut(i).unwrap().i_mode = S_IFREG | 0o666;
    assert_eq!(may_linkat(&reg, &cred, inodes.get(i).unwrap(), true), 0);
    // Setuid source is unsafe.
    inodes.get_mut(i).unwrap().i_mode = S_IFREG | 0o4755;
    assert_eq!(may_linkat(&reg, &cred, inodes.get(i).unwrap(), true), -1);
}

#[test]
fn vfs_link_creates_hardlink() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 1000);
    let old = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let new = dentries.d_alloc(root, b"hard").unwrap();
    assert_eq!(
        vfs_link(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            old,
            new,
            0,
            &mut || 0
        ),
        0
    );
    let src = dentries.get(old).unwrap().d_inode;
    assert_eq!(inodes.get(src).unwrap().i_nlink, 2);
    assert_eq!(dentries.get(new).unwrap().d_inode, src);
    // Directory source: -EPERM.
    let dir_entry = add_file(&mut inodes, &mut dentries, root, S_IFDIR | 0o755, 1000);
    let new2 = dentries.d_alloc(root, b"hard2").unwrap();
    assert_eq!(
        vfs_link(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            dir_entry,
            new2,
            0,
            &mut || panic!("no link")
        ),
        -1
    );
    // Link-count limit: -EMLINK.
    let new3 = dentries.d_alloc(root, b"hard3").unwrap();
    assert_eq!(
        vfs_link(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            old,
            new3,
            2,
            &mut || panic!("no link")
        ),
        -31
    );
}

#[test]
fn filename_linkat_flow() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 1000);
    let old = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let parent = Path {
        mnt: 0,
        dentry: root,
    };
    assert_eq!(
        filename_linkat(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            b"linked",
            0,
            false,
            &mut || Ok(Path {
                mnt: 0,
                dentry: old
            }),
            &mut || Ok(parent),
            &mut || 0,
            &mut || 0
        ),
        0
    );
    assert!(dentries.d_lookup(root, b"linked").is_some());
    // Bad flag: -EINVAL.
    assert_eq!(
        filename_linkat(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            b"x",
            0x8000,
            false,
            &mut || panic!("no lookup"),
            &mut || panic!("no parentat"),
            &mut || panic!("no write"),
            &mut || panic!("no link")
        ),
        -22
    );
    // Cross-mount: -EXDEV.
    assert_eq!(
        filename_linkat(
            &reg,
            &cred,
            &mut inodes,
            &mut dentries,
            b"y",
            0,
            false,
            &mut || Ok(Path {
                mnt: 1,
                dentry: old
            }),
            &mut || Ok(parent),
            &mut || 0,
            &mut || panic!("no link")
        ),
        -18
    );
}
