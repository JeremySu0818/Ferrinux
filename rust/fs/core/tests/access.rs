//! `do_faccessat` host cells (fs/open.c:463).

use fs_core::access::*;
use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::{MountTable, Path};
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

fn setup() -> (
    FileSystemRegistry,
    InodeTable,
    DentryTable,
    MountTable,
    usize,
) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut mounts = MountTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let root_inode = inodes.new_inode(sb).unwrap();
    inodes.get_mut(root_inode).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, root_inode);
    let mnt = mounts.mount_nodev(sb, root, 0).unwrap();
    (reg, inodes, dentries, mounts, mnt)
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
fn faccessat_permission_and_gates() {
    let (reg, mut inodes, mut dentries, mut mounts, mnt) = setup();
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let d = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o644, 1000);
    let cred = Cred::new(2000, 2000);
    let path = Path { mnt, dentry: d };
    // Readable by others: R_OK passes.
    assert_eq!(
        do_faccessat(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mounts,
            0o4,
            0,
            &mut || Ok(path)
        ),
        0
    );
    // Not writable by others: W_OK denied.
    assert_eq!(
        do_faccessat(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mounts,
            0o2,
            0,
            &mut || Ok(path)
        ),
        -13
    );
    // Invalid mode bits: -EINVAL.
    assert_eq!(
        do_faccessat(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mounts,
            0o10,
            0,
            &mut || Ok(path)
        ),
        -22
    );
    // Invalid flags: -EINVAL.
    assert_eq!(
        do_faccessat(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mounts,
            0o4,
            0x8000,
            &mut || Ok(path)
        ),
        -22
    );
    // Lookup failure propagates.
    assert_eq!(
        do_faccessat(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mounts,
            0o4,
            0,
            &mut || Err(-2)
        ),
        -2
    );
    // MAY_EXEC on a regular file on a noexec mount: -EACCES.
    let mnt_noexec = mounts.mount_nodev(0, root, MS_NOEXEC).unwrap();
    assert_eq!(
        do_faccessat(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mounts,
            0o1,
            0,
            &mut || Ok(Path {
                mnt: mnt_noexec,
                dentry: d
            })
        ),
        -13
    );
    // Read-only mount + world-writable regular file: -EROFS.
    inodes
        .get_mut(dentries.get(d).unwrap().d_inode)
        .unwrap()
        .i_mode = S_IFREG | 0o666;
    let mnt_ro = mounts.mount_nodev(0, root, MS_RDONLY).unwrap();
    assert_eq!(
        do_faccessat(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mounts,
            0o2,
            0,
            &mut || Ok(Path {
                mnt: mnt_ro,
                dentry: d
            })
        ),
        -30
    );
}

#[test]
fn faccessat_eaccess_uses_real_creds() {
    let (reg, mut inodes, mut dentries, mounts, mnt) = setup();
    let root = dentries.dentries.iter().position(|d| d.is_some()).unwrap();
    let d = add_file(&mut inodes, &mut dentries, root, S_IFREG | 0o600, 1000);
    // fsuid 2000 (no access) but real uid 1000 (owner).
    let mut cred = Cred::new(1000, 1000);
    cred.fsuid = 2000;
    let path = Path { mnt, dentry: d };
    assert_eq!(
        do_faccessat(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mounts,
            0o4,
            0,
            &mut || Ok(path)
        ),
        -13
    );
    assert_eq!(
        do_faccessat(
            &reg,
            &cred,
            &dentries,
            &inodes,
            &mounts,
            0o4,
            AT_EACCESS,
            &mut || Ok(path)
        ),
        0
    );
}
