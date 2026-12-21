//! `do_signalfd4` host cells (fs/signalfd.c:267).

use fs_core::dentry::DentryTable;
use fs_core::fcntl::O_CLOEXEC;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::open::{FileTable, O_NONBLOCK, O_RDWR};
use fs_core::signalfd::*;

fn setup() -> (FdTable, FileTable, DentryTable, InodeTable, SignalfdTable) {
    (
        FdTable::default(),
        FileTable::default(),
        DentryTable::default(),
        InodeTable::default(),
        SignalfdTable::default(),
    )
}

#[test]
fn signalfd_create_and_mask_sanitize() {
    let (mut fds, mut files, mut dentries, mut inodes, mut ctxs) = setup();
    // Request SIGKILL, SIGSTOP and SIGUSR1 (10): the
    // uncatchable two are cleared.
    let mask = sigmask(SIGKILL) | sigmask(SIGSTOP) | sigmask(10);
    let fd = do_signalfd4(
        &mut fds,
        &mut files,
        &mut dentries,
        &mut inodes,
        &mut ctxs,
        -1,
        mask,
        O_CLOEXEC | O_NONBLOCK,
    )
    .unwrap();
    assert_eq!(fd, 0);
    assert_eq!(ctxs.ctxs[0].as_ref().unwrap().sigmask, sigmask(10));
    assert!(fds.get(0).unwrap().cloexec);
    assert_eq!(
        files.get(fds.get(0).unwrap().file).unwrap().f_flags,
        O_RDWR | O_NONBLOCK
    );
}

#[test]
fn signalfd_update_and_gates() {
    let (mut fds, mut files, mut dentries, mut inodes, mut ctxs) = setup();
    let fd = do_signalfd4(
        &mut fds,
        &mut files,
        &mut dentries,
        &mut inodes,
        &mut ctxs,
        -1,
        sigmask(12),
        0,
    )
    .unwrap();
    // Update the mask on the same fd.
    assert_eq!(
        do_signalfd4(
            &mut fds,
            &mut files,
            &mut dentries,
            &mut inodes,
            &mut ctxs,
            fd,
            sigmask(13),
            0
        ),
        Ok(fd)
    );
    assert_eq!(ctxs.ctxs[0].as_ref().unwrap().sigmask, sigmask(13));
    // Unknown fd: -EBADF.
    assert_eq!(
        do_signalfd4(
            &mut fds,
            &mut files,
            &mut dentries,
            &mut inodes,
            &mut ctxs,
            42,
            0,
            0
        ),
        Err(-9)
    );
    // A non-signalfd fd: -EINVAL.
    let ino = inodes.new_inode(0).unwrap();
    inodes.get_mut(ino).unwrap().i_mode = 0o100644;
    let d = dentries.d_alloc(0, b"plain").unwrap();
    dentries.d_instantiate(d, ino);
    let f = files.alloc_empty_file(O_RDWR).unwrap();
    files.get_mut(f).unwrap().f_path = Path { mnt: 0, dentry: d };
    fds.install(5, f, false).unwrap();
    assert_eq!(
        do_signalfd4(
            &mut fds,
            &mut files,
            &mut dentries,
            &mut inodes,
            &mut ctxs,
            5,
            0,
            0
        ),
        Err(-22)
    );
    // Bad flag: -EINVAL.
    assert_eq!(
        do_signalfd4(
            &mut fds,
            &mut files,
            &mut dentries,
            &mut inodes,
            &mut ctxs,
            -1,
            0,
            0x10
        ),
        Err(-22)
    );
}
