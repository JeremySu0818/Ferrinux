//! `chdir()` / `fchdir()` (fs/open.c:550, 571).
//! The process cwd (`current->fs->pwd`) is a
//! `FsPwd` value; pathname resolution is a
//! caller hook (`filename_lookup`).

use super::dentry::DentryTable;
use super::fdtable::FdTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::FileTable;
use super::permission::{inode_permission, Cred};
use super::superblock::FileSystemRegistry;
use super::{
    EBADF, ENOTDIR, ENOENT, ESTALE, LOOKUP_DIRECTORY, LOOKUP_FOLLOW, LOOKUP_REVAL, MAY_CHDIR,
    MAY_EXEC, NIL, S_IFDIR, S_IFMT,
};

/// `current->fs->pwd` model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FsPwd {
    pub pwd: Option<Path>,
}

/// `path_permission()` leg for a resolved path:
/// `MAY_EXEC | MAY_CHDIR` on its inode.
fn path_permission(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &InodeTable,
    path: Path,
) -> i32 {
    let Some(dentry) = dentries.get(path.dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -ENOENT;
    };
    inode_permission(reg, cred, inode, MAY_EXEC | MAY_CHDIR)
}

/// `chdir()` (fs/open.c:550): lookup with
/// `LOOKUP_FOLLOW | LOOKUP_DIRECTORY`, check
/// permission, set the process cwd. A
/// `-ESTALE` from the lookup/permission leg
/// retries once with `LOOKUP_REVAL`.
pub fn do_chdir(
    fs: &mut FsPwd,
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &InodeTable,
    lookup: &mut dyn FnMut(u32) -> Result<Path, i32>,
) -> i32 {
    let mut lookup_flags = LOOKUP_FOLLOW | LOOKUP_DIRECTORY;
    loop {
        let path = match lookup(lookup_flags) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let err = path_permission(reg, cred, dentries, inodes, path);
        if err == 0 {
            fs.pwd = Some(path);
            return 0;
        }
        if err == -ESTALE && lookup_flags & LOOKUP_REVAL == 0 {
            lookup_flags |= LOOKUP_REVAL;
            continue;
        }
        return err;
    }
}

/// `fchdir()` (fs/open.c:571): the fd must
/// refer to a directory (`d_can_lookup` leg)
/// with `MAY_EXEC | MAY_CHDIR` permission.
#[allow(clippy::too_many_arguments)] // the pinned fchdir context
pub fn do_fchdir(
    fs: &mut FsPwd,
    reg: &FileSystemRegistry,
    cred: &Cred,
    fds: &FdTable,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    fd: usize,
) -> i32 {
    let Some(entry) = fds.get(fd) else {
        return -EBADF;
    };
    if entry.file == NIL || !entry.allocated {
        return -EBADF;
    }
    let Some(f) = files.get(entry.file) else {
        return -EBADF;
    };
    let Some(dentry) = dentries.get(f.f_path.dentry) else {
        return -ENOTDIR;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -ENOTDIR;
    };
    if inode.i_mode & S_IFMT != S_IFDIR {
        return -ENOTDIR;
    }
    let err = inode_permission(reg, cred, inode, MAY_EXEC | MAY_CHDIR);
    if err != 0 {
        return err;
    }
    fs.pwd = Some(f.f_path);
    0
}
