//! `chown_common` / `do_fchownat` host cells
//! (fs/open.c:788, 836).

use fs_core::access::AT_SYMLINK_NOFOLLOW;
use fs_core::chown::*;
use fs_core::dentry::DentryTable;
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

fn add_file(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    parent: usize,
    mode: u32,
    uid: u32,
    gid: u32,
) -> usize {
    let i = inodes.new_inode(0).unwrap();
    let obj = inodes.get_mut(i).unwrap();
    obj.i_mode = mode;
    obj.i_uid = uid;
    obj.i_gid = gid;
    let d = dentries.d_alloc(parent, b"f").unwrap();
    dentries.d_add(d, i);
    d
}

#[test]
fn chown_common_owner_and_cap() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 100);
    let d = add_file(
        &mut inodes,
        &mut dentries,
        root,
        S_IFREG | 0o4755,
        1000,
        100,
    );
    let path = Path { mnt: 0, dentry: d };
    // Owner keeping uid, changing gid to their own group: ok.
    assert_eq!(
        chown_common(&reg, &cred, &dentries, &mut inodes, path, -1, 100),
        0
    );
    // Stranger changing uid: -EPERM.
    assert_eq!(
        chown_common(
            &reg,
            &Cred::new(2000, 2000),
            &dentries,
            &mut inodes,
            path,
            2000,
            -1
        ),
        -1
    );
    // CAP_CHOWN (plus CAP_FOWNER, as root has) allows it:
    // the KILL_SUID translation sets ATTR_MODE, and
    // setattr_prepare re-checks mode ownership.
    assert_eq!(
        chown_common(
            &reg,
            &Cred::new(2000, 2000)
                .with_cap(CAP_CHOWN)
                .with_cap(CAP_FOWNER),
            &dentries,
            &mut inodes,
            path,
            2000,
            2000
        ),
        0
    );
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!((inode.i_uid, inode.i_gid), (2000, 2000));
    // Suid bit cleared on a non-directory chown.
    assert_eq!(inode.i_mode & S_ISUID, 0);
}

#[test]
fn chown_sgid_kept_for_group_member() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 100);
    // sgid file, non-group-executable, owned by uid 1000.
    let d = add_file(
        &mut inodes,
        &mut dentries,
        root,
        S_IFREG | 0o2644,
        1000,
        100,
    );
    let path = Path { mnt: 0, dentry: d };
    // The owner changes the uid to themselves (no-op
    // uid) — the sgid bit is retained because the
    // caller is in the file's group.
    assert_eq!(
        chown_common(&reg, &cred, &dentries, &mut inodes, path, 1000, 100),
        0
    );
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!(inode.i_mode & S_ISGID, S_ISGID);
    // A CAP_CHOWN/CAP_FOWNER stranger drops the sgid bit.
    assert_eq!(
        chown_common(
            &reg,
            &Cred::new(2000, 2000)
                .with_cap(CAP_CHOWN)
                .with_cap(CAP_FOWNER),
            &dentries,
            &mut inodes,
            path,
            2000,
            2000
        ),
        0
    );
    let inode = inodes.get(dentries.get(d).unwrap().d_inode).unwrap();
    assert_eq!(inode.i_mode & S_ISGID, 0);
}

#[test]
fn fchownat_flags_and_lookup() {
    let (reg, mut inodes, mut dentries, root) = setup();
    let cred = Cred::new(1000, 100);
    let d = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000, 100);
    let path = Path { mnt: 0, dentry: d };
    // Bad flag: -EINVAL.
    assert_eq!(
        do_fchownat(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            -1,
            -1,
            0x8000,
            &mut || panic!("no lookup")
        ),
        -22
    );
    // Lookup failure propagates.
    assert_eq!(
        do_fchownat(&reg, &cred, &dentries, &mut inodes, -1, -1, 0, &mut || Err(
            -2
        )),
        -2
    );
    // AT_SYMLINK_NOFOLLOW accepted.
    assert_eq!(
        do_fchownat(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            -1,
            100,
            AT_SYMLINK_NOFOLLOW,
            &mut || Ok(path)
        ),
        0
    );
}
