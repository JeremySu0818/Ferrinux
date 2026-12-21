//! `memfd_create` / `sanitize_flags` host cells
//! (mm/memfd.c:415, 513).

use fs_core::dentry::DentryTable;
use fs_core::fdtable::FdTable;
use fs_core::inode::InodeTable;
use fs_core::memfd::*;
use fs_core::open::{FileTable, O_RDWR};
use fs_core::truncate::O_LARGEFILE;

fn setup() -> (FdTable, DentryTable, InodeTable, FileTable, MemfdTable) {
    (
        FdTable::default(),
        DentryTable::default(),
        InodeTable::default(),
        FileTable::default(),
        MemfdTable::default(),
    )
}

#[test]
fn sanitize_flags_cases() {
    // Plain flags: MFD_EXEC defaulted in.
    assert_eq!(sanitize_flags(0, 0), Ok(MFD_EXEC));
    // Unknown bit: -EINVAL.
    assert_eq!(sanitize_flags(0x20, 0), Err(-22));
    // Huge-page encoding only with MFD_HUGETLB.
    assert_eq!(sanitize_flags(MFD_HUGE_MASK << MFD_HUGE_SHIFT, 0), Err(-22));
    assert_eq!(
        sanitize_flags(MFD_HUGETLB | (20 << MFD_HUGE_SHIFT), 0),
        Ok(MFD_HUGETLB | (20 << MFD_HUGE_SHIFT) | MFD_EXEC)
    );
    // EXEC + NOEXEC_SEAL: -EINVAL.
    assert_eq!(sanitize_flags(MFD_EXEC | MFD_NOEXEC_SEAL, 0), Err(-22));
    // Noexec scope 1 defaults to NOEXEC_SEAL.
    assert_eq!(sanitize_flags(0, 1), Ok(MFD_NOEXEC_SEAL));
    // Scope 2 without NOEXEC_SEAL: -EACCES.
    assert_eq!(sanitize_flags(MFD_EXEC, 2), Err(-13));
    assert_eq!(sanitize_flags(MFD_NOEXEC_SEAL, 2), Ok(MFD_NOEXEC_SEAL));
}

#[test]
fn memfd_creation() {
    let (mut fds, mut dentries, mut inodes, mut files, mut memfds) = setup();
    let fd = memfd_create(
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        &mut memfds,
        b"test",
        MFD_CLOEXEC,
        0,
    )
    .unwrap();
    assert_eq!(fd, 0);
    assert!(fds.get(0).unwrap().cloexec);
    let entry = memfds.memfds[0].as_ref().unwrap();
    assert_eq!(&entry.name[..entry.name_len], b"memfd:test");
    assert_eq!(entry.flags, MFD_CLOEXEC | MFD_EXEC); // defaulted
    assert_eq!(entry.seals, 0);
    let f = fds.get(0).unwrap().file;
    assert_eq!(files.get(f).unwrap().f_flags, O_RDWR | O_LARGEFILE);
    // NOEXEC_SEAL clears exec bits and sets F_SEAL_EXEC.
    let fd2 = memfd_create(
        &mut fds,
        &mut dentries,
        &mut inodes,
        &mut files,
        &mut memfds,
        b"locked",
        MFD_NOEXEC_SEAL,
        0,
    )
    .unwrap();
    assert_eq!(fd2, 1);
    let entry2 = memfds.memfds[1].as_ref().unwrap();
    assert_eq!(entry2.seals, F_SEAL_EXEC);
    let d = files.get(fds.get(1).unwrap().file).unwrap().f_path.dentry;
    assert_eq!(
        inodes.get(dentries.get(d).unwrap().d_inode).unwrap().i_mode & 0o111,
        0
    );
    // Overlong name: -EINVAL.
    let long = vec![b'x'; 250];
    assert_eq!(
        memfd_create(
            &mut fds,
            &mut dentries,
            &mut inodes,
            &mut files,
            &mut memfds,
            &long,
            0,
            0
        ),
        Err(-22)
    );
}
