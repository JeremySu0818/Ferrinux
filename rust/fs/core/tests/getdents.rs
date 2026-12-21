//! `getdents64` / `iterate_dir` / `filldir64`
//! host cells (fs/readdir.c:87, 346, 389).

use fs_core::dentry::DentryTable;
use fs_core::getdents::*;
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
) {
    let mut reg = FileSystemRegistry::default();
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut files = FileTable::default();
    let sb = reg.sget(b"ramfs", 0, |_| {}).unwrap();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(sb).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    inodes.get_mut(dir).unwrap().i_uid = 1000;
    dentries.d_instantiate(root, dir);
    let mk =
        |inodes: &mut InodeTable, dentries: &mut DentryTable, name: &[u8], mode: u32, ino: u64| {
            let i = inodes.new_inode(sb).unwrap();
            inodes.get_mut(i).unwrap().i_mode = mode;
            inodes.get_mut(i).unwrap().i_ino = ino;
            let d = dentries.d_alloc(root, name).unwrap();
            dentries.d_add(d, i);
            d
        };
    mk(&mut inodes, &mut dentries, b"a.txt", S_IFREG | 0o644, 11);
    mk(&mut inodes, &mut dentries, b"sub", S_IFDIR | 0o755, 12);
    mk(&mut inodes, &mut dentries, b"link", S_IFLNK | 0o777, 13);
    let f = files.alloc_empty_file(0).unwrap();
    files.get_mut(f).unwrap().f_path = Path {
        mnt: 0,
        dentry: root,
    };
    (reg, inodes, dentries, files, f)
}

#[test]
fn filldir64_encoding() {
    let mut buf = GetdentsBuf::new(4096);
    assert!(filldir64(&mut buf, b"a.txt", 1, 11, DT_REG));
    let e = buf.entries[0].as_ref().unwrap();
    assert_eq!(e.d_ino, 11);
    assert_eq!(e.d_reclen, 32); // ALIGN(19 + 5 + 1, 8)
    assert_eq!(e.d_type, DT_REG);
    assert_eq!(&e.d_name[..e.name_len], b"a.txt");
    assert!(filldir64(&mut buf, b"sub", 2, 12, DT_DIR));
    // The first entry's d_off was patched to the
    // second entry's offset.
    assert_eq!(buf.entries[0].as_ref().unwrap().d_off, 2);
    // d_type is masked with S_DT_MASK.
    assert!(filldir64(&mut buf, b"x", 3, 1, 0xff));
    assert_eq!(buf.entries[2].as_ref().unwrap().d_type, 0x0f);
    // A name with a slash: -EIO.
    let mut buf = GetdentsBuf::new(4096);
    assert!(!filldir64(&mut buf, b"a/b", 1, 1, DT_REG));
    assert_eq!(buf.error, -5);
    // No room: returns false without an error.
    let mut buf = GetdentsBuf::new(24);
    assert!(filldir64(&mut buf, b"a", 1, 1, DT_REG));
    assert!(!filldir64(&mut buf, b"bb", 2, 2, DT_REG));
    assert_eq!(buf.error, 0);
}

#[test]
fn getdents64_walk_and_resume() {
    let (reg, inodes, dentries, mut files, f) = world();
    let cred = Cred::new(1000, 1000);
    let mut buf = GetdentsBuf::new(4096);
    assert_eq!(
        do_getdents64(&reg, &cred, &mut files, &dentries, &inodes, f, 4096, &mut buf),
        80
    ); // 32 + 24 + 24
    assert_eq!(buf.n, 3);
    assert_eq!(buf.entries[0].as_ref().unwrap().d_type, DT_REG);
    assert_eq!(buf.entries[1].as_ref().unwrap().d_type, DT_DIR);
    assert_eq!(buf.entries[2].as_ref().unwrap().d_type, DT_LNK);
    assert_eq!(buf.entries[2].as_ref().unwrap().d_ino, 13);
    // f_pos advanced past the last entry.
    assert_eq!(files.get(f).unwrap().f_pos, buf.pos);
    // A second call finds nothing left.
    let mut buf = GetdentsBuf::new(4096);
    assert_eq!(
        do_getdents64(&reg, &cred, &mut files, &dentries, &inodes, f, 4096, &mut buf),
        0
    );
    assert_eq!(buf.n, 0);
    // Unknown fd: -EBADF.
    let mut buf = GetdentsBuf::new(4096);
    assert_eq!(
        do_getdents64(&reg, &cred, &mut files, &dentries, &inodes, 999, 4096, &mut buf),
        -9
    );
}

#[test]
fn getdents64_gates() {
    let (reg, mut inodes, mut dentries, mut files, f) = world();
    let cred = Cred::new(1000, 1000);
    // A regular file is not a directory: -ENOTDIR.
    let file_ino = inodes.new_inode(0).unwrap();
    inodes.get_mut(file_ino).unwrap().i_mode = S_IFREG | 0o644;
    let d = dentries.d_alloc(0, b"plain").unwrap();
    dentries.d_instantiate(d, file_ino);
    let f2 = files.alloc_empty_file(0).unwrap();
    files.get_mut(f2).unwrap().f_path = Path { mnt: 0, dentry: d };
    let mut buf = GetdentsBuf::new(4096);
    assert_eq!(
        do_getdents64(&reg, &cred, &mut files, &dentries, &inodes, f2, 4096, &mut buf),
        -20
    );
    // Unreadable directory: -EACCES.
    let dir_ino = dentries
        .get(files.get(f).unwrap().f_path.dentry)
        .unwrap()
        .d_inode;
    inodes.get_mut(dir_ino).unwrap().i_mode = S_IFDIR;
    let mut buf = GetdentsBuf::new(4096);
    assert_eq!(
        do_getdents64(
            &reg,
            &Cred::new(2000, 2000),
            &mut files,
            &dentries,
            &inodes,
            f,
            4096,
            &mut buf
        ),
        -13
    );
}
