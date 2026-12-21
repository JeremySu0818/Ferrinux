//! `do_pipe_flags` host cells (fs/pipe.c:1065).

use fs_core::dentry::DentryTable;
use fs_core::fcntl::O_CLOEXEC;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::open::{FileTable, O_DIRECT, O_NONBLOCK, O_RDONLY, O_WRONLY};
use fs_core::pipe::*;
use fs_core::*;

#[test]
fn pipe_flags_and_ends() {
    let mut fds = FdTable::default();
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    let [r, w] = do_pipe_flags(
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        O_CLOEXEC | O_NONBLOCK | O_DIRECT,
    )
    .unwrap();
    assert_eq!((r, w), (0, 1));
    assert!(fds.get(r).unwrap().cloexec);
    assert!(fds.get(w).unwrap().cloexec);
    let rf = fds.get(r).unwrap().file;
    let wf = fds.get(w).unwrap().file;
    // Both ends share one FIFO inode.
    assert_eq!(
        dentries
            .get(files.get(rf).unwrap().f_path.dentry)
            .unwrap()
            .d_inode,
        dentries
            .get(files.get(wf).unwrap().f_path.dentry)
            .unwrap()
            .d_inode
    );
    assert_eq!(
        inodes
            .get(
                dentries
                    .get(files.get(rf).unwrap().f_path.dentry)
                    .unwrap()
                    .d_inode
            )
            .unwrap()
            .i_mode
            & S_IFMT,
        S_IFIFO
    );
    // Read end: O_RDONLY|O_NONBLOCK; write end:
    // O_WRONLY|O_NONBLOCK|O_DIRECT.
    assert_eq!(files.get(rf).unwrap().f_flags, O_RDONLY | O_NONBLOCK);
    assert_eq!(
        files.get(wf).unwrap().f_flags,
        O_WRONLY | O_NONBLOCK | O_DIRECT
    );
    assert_eq!(files.get(rf).unwrap().f_mode & FMODE_READ, FMODE_READ);
    assert_eq!(files.get(wf).unwrap().f_mode & FMODE_WRITE, FMODE_WRITE);
    // A second pipe takes the next fds.
    let [r2, w2] = do_pipe_flags(&mut fds, &mut dentries, &mut inodes, &mut files, 0).unwrap();
    assert_eq!((r2, w2), (2, 3));
    assert!(!fds.get(r2).unwrap().cloexec);
}

#[test]
fn pipe_flag_gate() {
    let mut fds = FdTable::default();
    let mut dentries = DentryTable::default();
    let mut inodes = InodeTable::default();
    let mut files = FileTable::default();
    // Unknown flag: -EINVAL.
    assert_eq!(
        do_pipe_flags(&mut fds, &mut dentries, &mut inodes, &mut files, 0x100),
        Err(-22)
    );
    // O_NOTIFICATION_PIPE (== O_EXCL) is accepted.
    assert!(do_pipe_flags(
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        O_NOTIFICATION_PIPE
    )
    .is_ok());
}
