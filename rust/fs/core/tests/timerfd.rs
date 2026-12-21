//! `timerfd_create` host cells (fs/timerfd.c:424).

use fs_core::dentry::DentryTable;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::open::{FileTable, O_NONBLOCK, O_RDWR};
use fs_core::permission::Cred;
use fs_core::timerfd::*;

fn setup() -> (FdTable, DentryTable, InodeTable, FileTable, TimerfdTable) {
    (
        FdTable::default(),
        DentryTable::default(),
        InodeTable::default(),
        FileTable::default(),
        TimerfdTable::default(),
    )
}

#[test]
fn timerfd_creation_and_clock_gates() {
    let (mut fds, mut dentries, mut inodes, mut files, mut ctxs) = setup();
    let user = Cred::new(1000, 1000);
    // MONOTONIC ok; file flags carry O_NONBLOCK.
    let fd = timerfd_create(
        &user,
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        &mut ctxs,
        CLOCK_MONOTONIC,
        O_NONBLOCK,
    )
    .unwrap();
    assert_eq!(fd, 0);
    assert_eq!(
        files.get(fds.get(0).unwrap().file).unwrap().f_flags,
        O_RDWR | O_NONBLOCK
    );
    assert_eq!(ctxs.ctxs[0].as_ref().unwrap().clockid, CLOCK_MONOTONIC);
    // Unknown clockid: -EINVAL.
    assert_eq!(
        timerfd_create(
            &user,
            &mut fds,
            &mut dentries,
            &mut inodes,
            &mut files,
            &mut ctxs,
            42,
            0
        ),
        Err(-22)
    );
    // Alarm clocks need CAP_WAKE_ALARM.
    assert_eq!(
        timerfd_create(
            &user,
            &mut fds,
            &mut dentries,
            &mut inodes,
            &mut files,
            &mut ctxs,
            CLOCK_REALTIME_ALARM,
            0
        ),
        Err(-1)
    );
    let privileged = Cred::new(1000, 1000).with_cap(CAP_WAKE_ALARM);
    assert!(timerfd_create(
        &privileged,
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        &mut ctxs,
        CLOCK_BOOTTIME_ALARM,
        0
    )
    .is_ok());
}

#[test]
fn timerfd_flag_gate() {
    let (mut fds, mut dentries, mut inodes, mut files, mut ctxs) = setup();
    let user = Cred::new(1000, 1000);
    // TFD_TIMER_ABSTIME is a settime flag, not a create flag.
    assert_eq!(
        timerfd_create(
            &user,
            &mut fds,
            &mut dentries,
            &mut inodes,
            &mut files,
            &mut ctxs,
            CLOCK_MONOTONIC,
            0x1
        ),
        Err(-22)
    );
    assert!(fds.get(0).is_none());
}
