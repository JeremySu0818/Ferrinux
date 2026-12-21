//! `path_openat` / `do_file_open` host cells
//! (fs/namei.c:4985-5090).

use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::mount::Path;
use fs_core::open::{FileTable, OpenOps, __O_TMPFILE, O_PATH, O_RDONLY};
use fs_core::path_openat::*;
use fs_core::*;

fn setup() -> (InodeTable, DentryTable, usize) {
    let mut inodes = InodeTable::default();
    let mut dentries = DentryTable::default();
    let root = dentries.d_alloc(NIL, b"/").unwrap();
    let dir = inodes.new_inode(0).unwrap();
    inodes.get_mut(dir).unwrap().i_mode = S_IFDIR | 0o755;
    dentries.d_instantiate(root, dir);
    let file = dentries.d_alloc(root, b"f").unwrap();
    let fi = inodes.new_inode(0).unwrap();
    inodes.get_mut(fi).unwrap().i_mode = S_IFREG | 0o644;
    dentries.d_add(file, fi);
    (inodes, dentries, file)
}

/// `path_openat` with happy-path `do_open` callbacks.
fn run(
    files: &mut FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    op: &OpenFlags,
    flags: u32,
    walk: &mut dyn FnMut() -> Result<Path, i32>,
    special: &mut dyn FnMut(usize, SpecialKind) -> i32,
) -> Result<usize, i32> {
    let mut ops = OpenOps {
        complete_walk: &mut || 0,
        may_open: &mut |_| 0,
        open_file: &mut || 0,
        truncate: &mut || 0,
        post_open: &mut |_| 0,
    };
    path_openat(files, dentries, inodes, op, flags, walk, special, &mut ops)
}

#[test]
fn path_openat_happy() {
    let (inodes, dentries, file) = setup();
    let mut files = FileTable::default();
    let op = OpenFlags {
        open_flag: O_RDONLY,
        acc_mode: MAY_READ,
        ..Default::default()
    };
    let h = run(
        &mut files,
        &dentries,
        &inodes,
        &op,
        0,
        &mut || {
            Ok(Path {
                mnt: 0,
                dentry: file,
            })
        },
        &mut |_, _| panic!("no special"),
    )
    .unwrap();
    assert!(files.get(h).is_some());
    assert_eq!(files.get(h).unwrap().f_path.dentry, file);
}

#[test]
fn path_openat_walk_error_and_stale_remap() {
    let (inodes, dentries, _file) = setup();
    let mut files = FileTable::default();
    let op = OpenFlags {
        open_flag: O_RDONLY,
        acc_mode: MAY_READ,
        ..Default::default()
    };
    // Walk error passes through.
    assert_eq!(
        run(
            &mut files,
            &dentries,
            &inodes,
            &op,
            0,
            &mut || Err(-2),
            &mut |_, _| panic!("no special"),
        ),
        Err(-2)
    );
    assert_eq!(files.files.iter().filter(|s| s.is_some()).count(), 0);
    // -EOPENSTALE with LOOKUP_RCU becomes -ECHILD.
    assert_eq!(
        run(
            &mut files,
            &dentries,
            &inodes,
            &op,
            LOOKUP_RCU,
            &mut || Err(-EOPENSTALE),
            &mut |_, _| panic!("no special"),
        ),
        Err(-ECHILD)
    );
    // Without LOOKUP_RCU it becomes -ESTALE.
    assert_eq!(
        run(
            &mut files,
            &dentries,
            &inodes,
            &op,
            0,
            &mut || Err(-EOPENSTALE),
            &mut |_, _| panic!("no special"),
        ),
        Err(-ESTALE)
    );
}

#[test]
fn path_openat_special_dispatch() {
    let (inodes, dentries, _file) = setup();
    let mut files = FileTable::default();
    let op = OpenFlags {
        open_flag: __O_TMPFILE,
        acc_mode: MAY_WRITE,
        ..Default::default()
    };
    let h = run(
        &mut files,
        &dentries,
        &inodes,
        &op,
        0,
        &mut || panic!("no walk"),
        &mut |_f, kind| {
            assert_eq!(kind, SpecialKind::Tmpfile);
            0
        },
    );
    // The special handler returned 0 without FMODE_OPENED.
    assert_eq!(h, Err(-EINVAL));
    assert_eq!(files.files.iter().filter(|s| s.is_some()).count(), 0);
    // O_PATH dispatches to the OPath arm.
    let op = OpenFlags {
        open_flag: O_PATH,
        acc_mode: 0,
        ..Default::default()
    };
    let mut files = FileTable::default();
    assert_eq!(
        run(
            &mut files,
            &dentries,
            &inodes,
            &op,
            0,
            &mut || panic!("no walk"),
            &mut |_f, kind| {
                assert_eq!(kind, SpecialKind::OPath);
                0
            },
        ),
        Err(-EINVAL)
    );
}

#[test]
fn do_file_open_retry_ladder() {
    let op = OpenFlags::default();
    // RCU ok: single attempt.
    let mut calls = 0;
    let r = do_file_open(&op, |flags| {
        calls += 1;
        assert_eq!(flags, LOOKUP_RCU);
        Ok(7)
    });
    assert_eq!((r, calls), (Ok(7), 1));
    // -ECHILD: retry plain.
    let mut calls = Vec::new();
    let r = do_file_open(&op, |flags| {
        calls.push(flags);
        if flags & LOOKUP_RCU != 0 {
            Err(-ECHILD)
        } else {
            Ok(9)
        }
    });
    assert_eq!(r, Ok(9));
    assert_eq!(calls, vec![LOOKUP_RCU, 0]);
    // -ESTALE: retry with REVAL.
    let mut calls = Vec::new();
    let r = do_file_open(&op, |flags| {
        calls.push(flags);
        if flags & LOOKUP_RCU != 0 {
            Err(-ESTALE)
        } else {
            Ok(11)
        }
    });
    assert_eq!(r, Ok(11));
    assert_eq!(calls, vec![LOOKUP_RCU, LOOKUP_REVAL]);
    // Other errors: no retry.
    let mut calls = 0;
    assert_eq!(
        do_file_open(&op, |_| {
            calls += 1;
            Err(-2)
        }),
        Err(-2)
    );
    assert_eq!(calls, 1);
}

#[test]
fn do_o_path_and_do_tmpfile() {
    let mut files = FileTable::default();
    let h = files.alloc_empty_file(O_PATH).unwrap();
    // Lookup fails: error passes through.
    assert_eq!(
        do_o_path(&mut files, h, || Err(-2), || panic!("no open")),
        -2
    );
    // Lookup ok: f_path set, open runs.
    assert_eq!(
        do_o_path(&mut files, h, || Ok(Path { mnt: 3, dentry: 5 }), || 0),
        0
    );
    assert_eq!(files.get(h).unwrap().f_path, Path { mnt: 3, dentry: 5 });
    // do_tmpfile: lookup error, write-gate error, happy path.
    assert_eq!(do_tmpfile(h, || Err(-22), || 0, |_| 0), -22);
    assert_eq!(
        do_tmpfile(h, || Ok(Path { mnt: 0, dentry: 0 }), || -5, |_| 0),
        -5
    );
    assert_eq!(
        do_tmpfile(
            h,
            || Ok(Path { mnt: 0, dentry: 0 }),
            || 0,
            |f| {
                assert_eq!(f, h);
                0
            }
        ),
        0
    );
}
