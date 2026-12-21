//! Permission-check host cells (fs/namei.c):
//! `may_open`, `inode_permission`, `generic_permission`.

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::{MountTable, Path};
use fs_core::open::FileTable;
use fs_core::open::{O_APPEND, O_NOATIME, O_RDONLY, O_RDWR, O_TRUNC, O_WRONLY};
use fs_core::permission::*;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

fn world() -> (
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
    sb: usize,
    mode: u32,
    uid: u32,
    gid: u32,
) -> usize {
    let i = inodes.new_inode(sb).unwrap();
    let obj = inodes.get_mut(i).unwrap();
    obj.i_mode = mode;
    obj.i_uid = uid;
    obj.i_gid = gid;
    let d = dentries.d_alloc(NIL, b"f").unwrap();
    dentries.d_instantiate(d, i);
    d
}

#[test]
fn acl_owner_group_other() {
    let mut inodes = InodeTable::default();
    let i = inodes.new_inode(0).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFREG | 0o640;
    inodes.get_mut(i).unwrap().i_uid = 1000;
    inodes.get_mut(i).unwrap().i_gid = 1000;
    let inode = *inodes.get(i).unwrap();
    // Owner: rw, no exec.
    let owner = Cred::new(1000, 1000);
    assert_eq!(
        acl_permission_check(&owner, &inode, MAY_READ | MAY_WRITE),
        0
    );
    assert_eq!(acl_permission_check(&owner, &inode, MAY_EXEC), -13);
    // Group member: group bits are r-- only.
    let member = Cred::new(1001, 1000);
    assert_eq!(acl_permission_check(&member, &inode, MAY_READ), 0);
    assert_eq!(acl_permission_check(&member, &inode, MAY_WRITE), -13);
    assert_eq!(acl_permission_check(&member, &inode, MAY_EXEC), -13);
    // Other: no rights.
    let other = Cred::new(2000, 2000);
    assert_eq!(acl_permission_check(&other, &inode, MAY_READ), -13);
    // Cheap case: world-readable file.
    let mut open = inode;
    open.i_mode = S_IFREG | 0o644;
    assert_eq!(acl_permission_check(&other, &open, MAY_READ), 0);
    assert_eq!(acl_permission_check(&other, &open, MAY_WRITE), -13);
}

#[test]
fn generic_dac_overrides() {
    let mut inodes = InodeTable::default();
    let i = inodes.new_inode(0).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFREG;
    inodes.get_mut(i).unwrap().i_uid = 1000;
    let inode = *inodes.get(i).unwrap();
    let nobody = Cred::new(2000, 2000);
    assert_eq!(generic_permission(&nobody, &inode, MAY_READ), -13);
    let dac = Cred::new(2000, 2000).with_cap(CAP_DAC_OVERRIDE);
    assert_eq!(generic_permission(&dac, &inode, MAY_READ), 0);
    assert_eq!(generic_permission(&dac, &inode, MAY_WRITE), 0);
    // Exec without any exec bit: override does not apply.
    assert_eq!(generic_permission(&dac, &inode, MAY_EXEC), -13);
    let mut execable = inode;
    execable.i_mode = S_IFREG | 0o001;
    assert_eq!(generic_permission(&dac, &execable, MAY_EXEC), 0);
    // Directory read via CAP_DAC_READ_SEARCH.
    let mut dir = inode;
    dir.i_mode = S_IFDIR | 0o700;
    let search = Cred::new(2000, 2000).with_cap(CAP_DAC_READ_SEARCH);
    assert_eq!(generic_permission(&search, &dir, MAY_READ), 0);
    assert_eq!(generic_permission(&search, &dir, MAY_WRITE), -13);
}

#[test]
fn inode_permission_gates() {
    let (mut reg, mut inodes, _d, _m, _mnt) = world();
    let sb = reg.superblocks.iter().position(|s| s.is_some()).unwrap();
    let i = inodes.new_inode(sb).unwrap();
    inodes.get_mut(i).unwrap().i_mode = S_IFREG | 0o644;
    let inode = *inodes.get(i).unwrap();
    let cred = Cred::new(1000, 1000);
    assert_eq!(inode_permission(&reg, &cred, &inode, MAY_READ), 0);
    // Immutable: write is -EPERM.
    let mut imm = inode;
    imm.i_flags |= S_IMMUTABLE;
    assert_eq!(inode_permission(&reg, &cred, &imm, MAY_WRITE), -1);
    // Read-only superblock: write is -EROFS.
    reg.get_mut(sb).unwrap().s_flags |= SB_RDONLY;
    assert_eq!(inode_permission(&reg, &cred, &inode, MAY_WRITE), -30);
    assert_eq!(inode_permission(&reg, &cred, &inode, MAY_READ), 0);
}

#[test]
fn may_open_type_gates() {
    let (reg, mut inodes, mut dentries, mut mounts, mnt) = world();
    let sb = reg.superblocks.iter().position(|s| s.is_some()).unwrap();
    let cred = Cred::new(1000, 1000);
    // Symlink: -ELOOP.
    let d = add_file(&mut inodes, &mut dentries, sb, S_IFLNK | 0o777, 1000, 1000);
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &cred,
            Path { mnt, dentry: d },
            MAY_READ,
            O_RDONLY
        ),
        -40
    );
    // Directory: write -EISDIR, exec -EACCES, read ok.
    let d = add_file(&mut inodes, &mut dentries, sb, S_IFDIR | 0o755, 1000, 1000);
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &cred,
            Path { mnt, dentry: d },
            MAY_WRITE,
            O_WRONLY
        ),
        -21
    );
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &cred,
            Path { mnt, dentry: d },
            MAY_EXEC,
            O_RDONLY
        ),
        -13
    );
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &cred,
            Path { mnt, dentry: d },
            MAY_READ,
            O_RDONLY
        ),
        0
    );
    // Character device on a NODEV mount: -EACCES.
    let mnt_nodev = mounts.mount_nodev(sb, d, MNT_NODEV).unwrap();
    let d = add_file(&mut inodes, &mut dentries, sb, S_IFCHR | 0o666, 1000, 1000);
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &cred,
            Path {
                mnt: mnt_nodev,
                dentry: d
            },
            MAY_READ,
            O_RDONLY
        ),
        -13
    );
    // Regular file, MAY_EXEC on a noexec mount: -EACCES.
    let mnt_noexec = mounts.mount_nodev(sb, d, MS_NOEXEC).unwrap();
    let d = add_file(&mut inodes, &mut dentries, sb, S_IFREG | 0o755, 1000, 1000);
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &cred,
            Path {
                mnt: mnt_noexec,
                dentry: d
            },
            MAY_EXEC,
            O_RDONLY
        ),
        -13
    );
    // Permission denied through inode_permission.
    let d = add_file(&mut inodes, &mut dentries, sb, S_IFREG | 0o600, 1000, 1000);
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &Cred::new(2000, 2000),
            Path { mnt, dentry: d },
            MAY_READ,
            O_RDONLY
        ),
        -13
    );
}

#[test]
fn may_open_append_and_noatime() {
    let (reg, mut inodes, mut dentries, mounts, mnt) = world();
    let sb = reg.superblocks.iter().position(|s| s.is_some()).unwrap();
    let cred = Cred::new(1000, 1000);
    let d = add_file(&mut inodes, &mut dentries, sb, S_IFREG | 0o644, 1000, 1000);
    let inode_handle = dentries.get(d).unwrap().d_inode;
    inodes.get_mut(inode_handle).unwrap().i_flags |= S_APPEND;
    // Plain write: -EPERM. Append: ok. Append + TRUNC: -EPERM.
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &cred,
            Path { mnt, dentry: d },
            MAY_WRITE,
            O_WRONLY
        ),
        -1
    );
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &cred,
            Path { mnt, dentry: d },
            MAY_WRITE,
            O_WRONLY | O_APPEND
        ),
        0
    );
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &cred,
            Path { mnt, dentry: d },
            MAY_WRITE,
            O_WRONLY | O_APPEND | O_TRUNC
        ),
        -1
    );
    // O_NOATIME by a non-owner: -EPERM; owner ok.
    let d2 = add_file(&mut inodes, &mut dentries, sb, S_IFREG | 0o644, 1000, 1000);
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &Cred::new(2000, 2000),
            Path { mnt, dentry: d2 },
            MAY_READ,
            O_RDONLY | O_NOATIME
        ),
        -1
    );
    assert_eq!(
        may_open(
            &reg,
            &mounts,
            &dentries,
            &inodes,
            &cred,
            Path { mnt, dentry: d2 },
            MAY_READ,
            O_RDONLY | O_NOATIME
        ),
        0
    );
    assert!(inode_owner_or_capable(
        &cred,
        inodes.get(inode_handle).unwrap()
    ));
}

#[test]
fn may_open_drives_do_open() {
    use fs_core::open::{do_open, OpenOps};
    let (reg, mut inodes, mut dentries, mounts, mnt) = world();
    let sb = reg.superblocks.iter().position(|s| s.is_some()).unwrap();
    let d = add_file(&mut inodes, &mut dentries, sb, S_IFREG | 0o600, 1000, 1000);
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_RDONLY).unwrap();
    let path = Path { mnt, dentry: d };
    let cred = Cred::new(2000, 2000);
    // Non-owner read: the real may_open denies through do_open.
    assert_eq!(
        do_open(
            &mut files,
            &dentries,
            &inodes,
            h,
            path,
            O_RDONLY,
            MAY_READ,
            &mut OpenOps {
                complete_walk: &mut || 0,
                may_open: &mut |acc| {
                    may_open(
                        &reg, &mounts, &dentries, &inodes, &cred, path, acc, O_RDONLY,
                    )
                },
                open_file: &mut || panic!("denied before open"),
                truncate: &mut || panic!("no truncate"),
                post_open: &mut |_| 0,
            },
        ),
        -13
    );
    let cred = Cred::new(1000, 1000);
    assert_eq!(
        do_open(
            &mut files,
            &dentries,
            &inodes,
            h,
            path,
            O_RDONLY,
            MAY_READ,
            &mut OpenOps {
                complete_walk: &mut || 0,
                may_open: &mut |acc| {
                    may_open(
                        &reg, &mounts, &dentries, &inodes, &cred, path, acc, O_RDONLY,
                    )
                },
                open_file: &mut || 0,
                truncate: &mut || panic!("no truncate"),
                post_open: &mut |_| 0,
            },
        ),
        0
    );
    let _ = O_RDWR;
}
