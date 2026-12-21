//! `filename_create` / `start_creating_path` /
//! `may_o_create` host cells (fs/namei.c:4321, 5075).

use fs_core::dentry::DentryTable;
use fs_core::filename_create::*;
use fs_core::inode::InodeTable;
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
fn may_o_create_permission() {
    let (reg, inodes, dentries, root) = setup();
    let dir_inode = *inodes.get(dentries.get(root).unwrap().d_inode).unwrap();
    assert_eq!(may_o_create(&reg, &Cred::new(1000, 1000), &dir_inode), 0);
    assert_eq!(may_o_create(&reg, &Cred::new(2000, 2000), &dir_inode), -13);
    // CAP_DAC_OVERRIDE lets a non-owner create.
    assert_eq!(
        may_o_create(
            &reg,
            &Cred::new(2000, 2000).with_cap(CAP_DAC_OVERRIDE),
            &dir_inode
        ),
        0
    );
}

#[test]
fn filename_create_allocates_dentry() {
    let (_reg, _inodes, mut dentries, root) = setup();
    let parent = Path {
        mnt: 0,
        dentry: root,
    };
    let p = filename_create(
        &mut dentries,
        &mut || Ok(parent),
        b"newfile",
        LOOKUP_CREATE | LOOKUP_EXCL,
        false,
        &mut || 0,
    )
    .unwrap();
    assert_eq!(p.mnt, 0);
    assert_eq!(dentries.get(p.dentry).unwrap().name_str(), b"newfile");
    assert_eq!(dentries.get(p.dentry).unwrap().parent, root);
}

#[test]
fn filename_create_suppressed_and_errors() {
    let (_reg, _inodes, mut dentries, root) = setup();
    let parent = Path {
        mnt: 0,
        dentry: root,
    };
    // Trailing slash without LOOKUP_DIRECTORY: creation
    // suppressed, no existing entry -> -ENOENT.
    assert_eq!(
        filename_create(
            &mut dentries,
            &mut || Ok(parent),
            b"sub",
            LOOKUP_CREATE,
            true,
            &mut || 0,
        ),
        Err(-2)
    );
    // With LOOKUP_DIRECTORY the trailing slash is fine.
    assert!(filename_create(
        &mut dentries,
        &mut || Ok(parent),
        b"sub",
        LOOKUP_CREATE | LOOKUP_DIRECTORY,
        true,
        &mut || 0,
    )
    .is_ok());
    // Parent resolution failure passes through.
    assert_eq!(
        filename_create(
            &mut dentries,
            &mut || Err(-2),
            b"x",
            LOOKUP_CREATE,
            false,
            &mut || panic!("no write gate"),
        ),
        Err(-2)
    );
    // Write-gate failure passes through.
    assert_eq!(
        filename_create(
            &mut dentries,
            &mut || Ok(parent),
            b"y",
            LOOKUP_CREATE,
            false,
            &mut || -5,
        ),
        Err(-5)
    );
}

#[test]
fn start_creating_path_splits_name() {
    let (_reg, _inodes, mut dentries, root) = setup();
    let parent = Path {
        mnt: 7,
        dentry: root,
    };
    let p = start_creating_path(
        &mut dentries,
        b"a/b/c",
        LOOKUP_CREATE | LOOKUP_EXCL,
        &mut || Ok(parent),
        &mut || 0,
    )
    .unwrap();
    assert_eq!(p.mnt, 7);
    assert_eq!(dentries.get(p.dentry).unwrap().name_str(), b"c");
    // Bare name: parentat returns the root path.
    let p = start_creating_path(
        &mut dentries,
        b"bare",
        LOOKUP_CREATE,
        &mut || Ok(parent),
        &mut || 0,
    )
    .unwrap();
    assert_eq!(dentries.get(p.dentry).unwrap().name_str(), b"bare");
    // Trailing slash on a non-directory lookup: -ENOENT.
    assert_eq!(
        start_creating_path(
            &mut dentries,
            b"a/b/",
            LOOKUP_CREATE,
            &mut || Ok(parent),
            &mut || 0,
        ),
        Err(-2)
    );
}
