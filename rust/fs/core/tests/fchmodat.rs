//! `do_fchmodat` / `sys_fchmod` host cells
//! (fs/open.c:716, 706).

use fs_core::access::AT_SYMLINK_NOFOLLOW;
use fs_core::dentry::DentryTable;
use fs_core::fchmodat::*;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::open::FileTable;
use fs_core::permission::Cred;
use fs_core::superblock::FileSystemRegistry;
use fs_core::*;

fn world() -> (
    FileSystemRegistry,
    InodeTable,
    DentryTable,
    FileTable,
    usize,
    usize,
) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut files = FileTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(sb).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, dir);
    let file_ino = inodes.new_inode(sb).unwrap();
    inodes.get_mut(file_ino).unwrap().i_mode = S_IFREG | 0o644;
    inodes.get_mut(file_ino).unwrap().i_uid = 1000;
    let file_d = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(file_d, file_ino);
    let f = files.alloc_empty_file(0).unwrap();
    files.get_mut(f).unwrap().f_path = Path {
        mnt: 0,
        dentry: file_d,
    };
    (reg, inodes, dentries, files, root, f)
}

#[test]
fn fchmodat_lookup_flags_and_bad_flag() {
    let (reg, mut inodes, dentries, _files, _root, f) = world();
    let cred = Cred::new(1000, 1000);
    // Bad flag: -EINVAL.
    assert_eq!(
        do_fchmodat(
            &reg,
            &cred,
            &dentries,
            &mut inodes,
            0o600,
            0x8000,
            &mut |_| panic!("no lookup")
        ),
        -22
    );
    // Without NOFOLLOW the lookup gets LOOKUP_FOLLOW.
    let target = {
        let d = dentries
            .dentries
            .iter()
            .position(|s| {
                s.as_ref()
                    .is_some_and(|x| x.name_len == 1 && x.name[0] == b'f')
            })
            .unwrap();
        Path { mnt: 0, dentry: d }
    };
    let mut seen = 0;
    let ret = do_fchmodat(
        &reg,
        &cred,
        &dentries,
        &mut inodes,
        0o600,
        0,
        &mut |flags| {
            seen = flags;
            Ok(target)
        },
    );
    assert_eq!(ret, 0);
    assert_eq!(seen, LOOKUP_FOLLOW);
    let d = dentries.get(target.dentry).unwrap();
    assert_eq!(inodes.get(d.d_inode).unwrap().i_mode, S_IFREG | 0o600);
    // AT_SYMLINK_NOFOLLOW: lookup_flags 0.
    let ret = do_fchmodat(
        &reg,
        &cred,
        &dentries,
        &mut inodes,
        0o640,
        AT_SYMLINK_NOFOLLOW,
        &mut |flags| {
            assert_eq!(flags, 0);
            Ok(target)
        },
    );
    assert_eq!(ret, 0);
    // Lookup failure propagates.
    assert_eq!(
        do_fchmodat(&reg, &cred, &dentries, &mut inodes, 0o600, 0, &mut |_| Err(
            -2
        )),
        -2
    );
    let _ = f;
}

#[test]
fn fchmod_syscall_leg() {
    let (reg, mut inodes, dentries, files, _root, f) = world();
    let cred = Cred::new(1000, 1000);
    // Unknown fd: -EBADF.
    assert_eq!(
        sys_fchmod(&reg, &cred, &files, &dentries, &mut inodes, 999, 0o600),
        -9
    );
    assert_eq!(
        sys_fchmod(&reg, &cred, &files, &dentries, &mut inodes, f, 0o600),
        0
    );
    let d = files.get(f).unwrap().f_path.dentry;
    assert_eq!(
        inodes.get(dentries.get(d).unwrap().d_inode).unwrap().i_mode,
        S_IFREG | 0o600
    );
    // A stranger cannot chmod: -EPERM.
    assert_eq!(
        sys_fchmod(
            &reg,
            &Cred::new(2000, 2000),
            &files,
            &dentries,
            &mut inodes,
            f,
            0o777
        ),
        -1
    );
}
