//! `do_fcntl` / `setfl` / fd-table host cells
//! (fs/fcntl.c:39, 447; fs/file.c:1500).

use fs_core::dentry::DentryTable;
use fs_core::fcntl::*;
use fs_core::fdtable::*;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::open::{FileTable, O_APPEND, O_DIRECT, O_NOATIME, O_NONBLOCK};
use fs_core::permission::Cred;
use fs_core::*;

struct World {
    fds: FdTable,
    files: FileTable,
    dentries: DentryTable,
    inodes: InodeTable,
    fd: usize,
}

fn world(mode: u32, flags: u32, inode_flags: u32) -> World {
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let mut files = FileTable::default();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let ino = inodes.new_inode(0).unwrap();
    inodes.get_mut(ino).unwrap().i_mode = mode;
    inodes.get_mut(ino).unwrap().i_uid = 1000;
    inodes.get_mut(ino).unwrap().i_flags = inode_flags;
    let d = dentries.d_alloc(root, b"f").unwrap();
    dentries.d_instantiate(d, ino);
    let f = files.alloc_empty_file(0).unwrap();
    files.get_mut(f).unwrap().f_path = Path { mnt: 0, dentry: d };
    files.get_mut(f).unwrap().f_flags = flags;
    let mut fds = FdTable::default();
    fds.install(0, f, false).unwrap();
    World {
        fds,
        files,
        dentries,
        inodes,
        fd: 0,
    }
}

fn ops<'a>() -> FcntlHelpers<'a> {
    FcntlHelpers {
        getlk: None,
        setlk: None,
        getown: None,
        setown: None,
        getown_ex: None,
        setown_ex: None,
        getowner_uids: None,
        getsig: None,
        setsig: None,
        getlease: None,
        setlease: None,
        notify: None,
        pipe: None,
        memfd: None,
        get_rw_hint: None,
        set_rw_hint: None,
        getdeleg: None,
        setdeleg: None,
        check_flags: None,
        fasync: None,
    }
}

#[test]
fn dupfd_and_close_on_exec() {
    let mut w = world(S_IFREG | 0o644, 0, 0);
    let cred = Cred::new(1000, 1000);
    // F_DUPFD from 5: the new fd is 5, same file.
    let mut o = ops();
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_DUPFD,
            5,
            &mut o
        ),
        5
    );
    assert_eq!(w.fds.get(5).unwrap().file, w.fds.get(0).unwrap().file);
    assert!(!w.fds.get(5).unwrap().cloexec);
    // F_DUPFD_CLOEXEC from 3: cloexec set.
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_DUPFD_CLOEXEC,
            3,
            &mut o
        ),
        3
    );
    assert!(w.fds.get(3).unwrap().cloexec);
    // F_GETFD / F_SETFD.
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            3,
            F_GETFD,
            0,
            &mut o
        ),
        1
    );
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            3,
            F_SETFD,
            0,
            &mut o
        ),
        0
    );
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            3,
            F_GETFD,
            0,
            &mut o
        ),
        0
    );
    // F_DUPFD_QUERY: same file → 1, other fd → 0, missing → -EBADF.
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_DUPFD_QUERY,
            5,
            &mut o
        ),
        1
    );
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_DUPFD_QUERY,
            9,
            &mut o
        ),
        -9
    );
    // from >= nofile: -EINVAL.
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_DUPFD,
            64,
            &mut o
        ),
        -22
    );
    // Unknown source fd: -EBADF.
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            42,
            F_GETFD,
            0,
            &mut o
        ),
        -9
    );
}

#[test]
fn getfl_setfl_mask_and_gates() {
    let mut w = world(S_IFREG | 0o644, O_APPEND, 0);
    let cred = Cred::new(1000, 1000);
    let mut o = ops();
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_GETFL,
            0,
            &mut o
        ),
        O_APPEND as i32
    );
    // O_NONBLOCK toggles within SETFL_MASK; O_CLOEXEC (not in mask) is ignored.
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_SETFL,
            (O_NONBLOCK | O_CLOEXEC) as u64,
            &mut o
        ),
        0
    );
    assert_eq!(
        w.files.get(w.fds.get(w.fd).unwrap().file).unwrap().f_flags,
        O_NONBLOCK
    );
    // O_DIRECT on a regular file without FMODE_CAN_ODIRECT: -EINVAL.
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_SETFL,
            O_DIRECT as u64,
            &mut o
        ),
        -22
    );
    // O_NOATIME by a non-owner: -EPERM.
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &Cred::new(2000, 2000),
            w.fd,
            F_SETFL,
            O_NOATIME as u64,
            &mut o
        ),
        -1
    );
    // Append-only file: clearing O_APPEND is -EPERM.
    let mut w = world(S_IFREG | 0o644, O_APPEND, S_APPEND);
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_SETFL,
            0,
            &mut o
        ),
        -1
    );
    // Unknown command: -EINVAL.
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            0xdead,
            0,
            &mut o
        ),
        -22
    );
}

#[test]
fn helper_seam_and_created_query() {
    let mut w = world(S_IFREG | 0o644, 0, 0);
    let cred = Cred::new(1000, 1000);
    let file = w.fds.get(w.fd).unwrap().file;
    w.files.get_mut(file).unwrap().f_mode |= FMODE_CREATED;
    let mut o = ops();
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_CREATED_QUERY,
            0,
            &mut o
        ),
        1
    );
    // F_GETLK without a seam: -EINVAL.
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_GETLK,
            0,
            &mut o
        ),
        -22
    );
    // With a seam: its result flows through.
    let mut o = FcntlHelpers {
        getlk: Some(&mut |cmd, _| if cmd == F_GETLK { 0 } else { -22 }),
        ..ops()
    };
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_GETLK,
            0,
            &mut o
        ),
        0
    );
    assert_eq!(
        do_fcntl(
            &mut w.fds,
            &mut w.files,
            &w.dentries,
            &w.inodes,
            &cred,
            w.fd,
            F_OFD_GETLK,
            0,
            &mut o
        ),
        -22
    );
}
