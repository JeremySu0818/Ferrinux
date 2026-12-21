//! `path_openat` / `do_file_open` (fs/namei.c:4985-5090):
//! the open driver above `do_open`, with the
//! RCU → plain → reval retry ladder. The path walk
//! (`link_path_walk` + `open_last_lookups`) is a
//! callback returning the resolved `Path`;
//! `do_tmpfile` / `do_o_path` are separate functions
//! with lookup / write-gate seams.

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::{do_open, FileTable, OpenOps, __O_TMPFILE, O_PATH};
use super::{ECHILD, EINVAL, ENOMEM, EOPENSTALE, ESTALE, FMODE_OPENED, LOOKUP_RCU, LOOKUP_REVAL};

/// `struct open_flags` (fs/namei.c) value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenFlags {
    pub open_flag: u32,
    pub acc_mode: u32,
    pub lookup_flags: u32,
    pub mode: u32,
}

/// The special open shapes dispatched by `path_openat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecialKind {
    Tmpfile,
    OPath,
}

/// `path_openat()` (fs/namei.c:4985): allocate the
/// file, dispatch `__O_TMPFILE` / `O_PATH` to
/// `special`, otherwise walk + `do_open`; a success
/// without `FMODE_OPENED` is `-EINVAL`; errors are
/// `fput`'d and `-EOPENSTALE` is remapped to
/// `-ECHILD` (RCU) or `-ESTALE`.
#[allow(clippy::too_many_arguments)] // the pinned path_openat context
pub fn path_openat(
    files: &mut FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    op: &OpenFlags,
    flags: u32,
    walk: &mut dyn FnMut() -> Result<Path, i32>,
    special: &mut dyn FnMut(usize, SpecialKind) -> i32,
    do_open_ops: &mut OpenOps<'_>,
) -> Result<usize, i32> {
    let file = match files.alloc_empty_file(op.open_flag) {
        Ok(h) => h,
        Err(_) => return Err(-ENOMEM),
    };
    let error = if op.open_flag & __O_TMPFILE != 0 {
        special(file, SpecialKind::Tmpfile)
    } else if op.open_flag & O_PATH != 0 {
        special(file, SpecialKind::OPath)
    } else {
        match walk() {
            Err(e) => e,
            Ok(path) => do_open(
                files,
                dentries,
                inodes,
                file,
                path,
                op.open_flag,
                op.acc_mode,
                do_open_ops,
            ),
        }
    };
    if error != 0 {
        files.fput(file);
        return Err(if error == -EOPENSTALE {
            if flags & LOOKUP_RCU != 0 {
                -ECHILD
            } else {
                -ESTALE
            }
        } else {
            error
        });
    }
    let opened = files
        .get(file)
        .is_some_and(|f| f.f_mode & FMODE_OPENED != 0);
    if !opened {
        files.fput(file);
        return Err(-EINVAL);
    }
    Ok(file)
}

/// `do_file_open()` (fs/namei.c:5060): RCU attempt,
/// `-ECHILD` → plain retry, `-ESTALE` → `LOOKUP_REVAL`
/// retry. `attempt` performs one `path_openat` round.
pub fn do_file_open(
    op: &OpenFlags,
    mut attempt: impl FnMut(u32) -> Result<usize, i32>,
) -> Result<usize, i32> {
    let flags = op.lookup_flags;
    let result = attempt(flags | LOOKUP_RCU);
    if result == Err(-ECHILD) {
        return attempt(flags);
    }
    if result == Err(-ESTALE) {
        return attempt(flags | LOOKUP_REVAL);
    }
    result
}

/// `do_o_path()` (fs/namei.c:4976): resolve the path
/// and `vfs_open` it.
pub fn do_o_path(
    files: &mut FileTable,
    file: usize,
    lookup: impl FnOnce() -> Result<Path, i32>,
    do_dentry_open: impl FnOnce() -> i32,
) -> i32 {
    match lookup() {
        Ok(path) => {
            if let Some(f) = files.get_mut(file) {
                f.f_path = path;
            }
            do_dentry_open()
        }
        Err(e) => e,
    }
}

/// `do_tmpfile()` (fs/namei.c:4952): resolve the
/// directory, take the write gate, `vfs_tmpfile`.
pub fn do_tmpfile(
    file: usize,
    lookup: impl FnOnce() -> Result<Path, i32>,
    want_write: impl FnOnce() -> i32,
    vfs_tmpfile: impl FnOnce(usize) -> i32,
) -> i32 {
    if let Err(e) = lookup() {
        return e;
    }
    let err = want_write();
    if err != 0 {
        return err;
    }
    vfs_tmpfile(file)
}
