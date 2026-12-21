//! `do_epoll_ctl` host cells (fs/eventpoll.c:2654).

use fs_core::dentry::DentryTable;
use fs_core::epoll::*;
use fs_core::epoll_ctl::*;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::open::{FileTable, O_RDWR};
use fs_core::poll::{EPOLLIN, EPOLLOUT};

struct World {
    fds: FdTable,
    files: FileTable,
    dentries: DentryTable,
    inodes: InodeTable,
    eps: EpollTable,
    epfd: usize,
    target: usize,
}

fn world() -> World {
    let mut fds = FdTable::default();
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let mut eps = EpollTable::default();
    let epfd = do_epoll_create(
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        &mut eps,
        0,
    )
    .unwrap();
    // A pollable target file.
    let ino = inodes.new_inode(0).unwrap();
    inodes.get_mut(ino).unwrap().i_mode = 0o100644;
    let d = dentries.d_alloc(0, b"t").unwrap();
    dentries.d_instantiate(d, ino);
    let f = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(f).unwrap().f_path = Path { mnt: 0, dentry: d };
    files.get_mut(f).unwrap().can_poll = true;
    let target = fds.alloc_fd(0).unwrap();
    fds.install(target, f, false).unwrap();
    World {
        fds,
        files,
        dentries,
        inodes,
        eps,
        epfd,
        target,
    }
}

#[test]
fn epoll_ctl_add_mod_del() {
    let mut w = world();
    // ADD: events gain ERR|HUP.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_ADD,
            w.target as i32,
            EPOLLIN,
            7
        ),
        0
    );
    let watch = w.eps.eps[0]
        .as_ref()
        .unwrap()
        .watches
        .iter()
        .find(|x| x.is_some())
        .unwrap()
        .as_ref()
        .unwrap();
    assert_eq!(watch.events, EPOLLIN | 0x8 | 0x10);
    assert_eq!(watch.data, 7);
    // Duplicate ADD: -EEXIST.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_ADD,
            w.target as i32,
            EPOLLIN,
            0
        ),
        -17
    );
    // MOD replaces events/data.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_MOD,
            w.target as i32,
            EPOLLOUT,
            9
        ),
        0
    );
    let watch = w.eps.eps[0]
        .as_ref()
        .unwrap()
        .watches
        .iter()
        .find(|x| x.is_some())
        .unwrap()
        .as_ref()
        .unwrap();
    assert_eq!((watch.events, watch.data), (EPOLLOUT | 0x8 | 0x10, 9));
    // DEL removes; a second DEL is -ENOENT.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_DEL,
            w.target as i32,
            0,
            0
        ),
        0
    );
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_DEL,
            w.target as i32,
            0,
            0
        ),
        -2
    );
    // MOD on a missing watch: -ENOENT.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_MOD,
            w.target as i32,
            EPOLLIN,
            0
        ),
        -2
    );
    // Invalid op: -EINVAL.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            99,
            w.target as i32,
            EPOLLIN,
            0
        ),
        -22
    );
}

#[test]
fn epoll_ctl_gates() {
    let mut w = world();
    // Non-pollable target: -EPERM.
    let f2 = w.files.alloc_empty_file(O_RDWR).unwrap();
    let fd2 = w.fds.alloc_fd(0).unwrap();
    w.fds.install(fd2, f2, false).unwrap();
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_ADD,
            fd2 as i32,
            EPOLLIN,
            0
        ),
        -1
    );
    // Self-nesting (epoll into itself): -EINVAL.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_ADD,
            w.epfd as i32,
            EPOLLIN,
            0
        ),
        -22
    );
    // EPOLLEXCLUSIVE on MOD: -EINVAL.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_MOD,
            w.target as i32,
            EPOLLEXCLUSIVE,
            0
        ),
        -22
    );
    // EPOLLEXCLUSIVE with an out-of-set bit on ADD: -EINVAL.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_ADD,
            w.target as i32,
            EPOLLEXCLUSIVE | 0x40,
            0
        ),
        -22
    );
    // EPOLLEXCLUSIVE with only ok bits on ADD: fine.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_ADD,
            w.target as i32,
            EPOLLEXCLUSIVE | EPOLLIN,
            0
        ),
        0
    );
    // A subsequent MOD on an exclusive watch: -EINVAL.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_MOD,
            w.target as i32,
            EPOLLIN,
            0
        ),
        -22
    );
    // Unknown fds: -EBADF.
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            42,
            EPOLL_CTL_ADD,
            w.target as i32,
            EPOLLIN,
            0
        ),
        -9
    );
    assert_eq!(
        do_epoll_ctl(
            &w.fds,
            &w.files,
            &w.dentries,
            &w.inodes,
            &mut w.eps,
            w.epfd as i32,
            EPOLL_CTL_ADD,
            42,
            EPOLLIN,
            0
        ),
        -9
    );
}
