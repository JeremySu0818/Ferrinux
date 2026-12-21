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
    EBADF, ENAMETOOLONG, ENOENT, ENOTDIR, ERANGE, ESTALE, LOOKUP_DIRECTORY, LOOKUP_FOLLOW,
    LOOKUP_REVAL, MAY_CHDIR, MAY_EXEC, NIL, S_IFDIR, S_IFMT,
};

/// `current->fs->pwd` model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FsPwd {
    pub pwd: Option<Path>,
}

/// `getcwd()` (fs/d_path.c:414): walk from the
/// process cwd up the dentry parent chain to
/// the root, building the absolute path. The
/// returned length includes the terminating
/// `'\0'`; `size` below it is `-ERANGE`.
pub fn do_getcwd(
    fs: &FsPwd,
    dentries: &DentryTable,
    buf: &mut [u8],
    size: usize,
) -> Result<usize, i32> {
    let Some(pwd) = fs.pwd else {
        return Err(-ENOENT);
    };
    // Collect names from pwd up to the root
    // (parent == NIL or parent == self).
    let mut names: [[u8; 256]; 32] = [[0; 256]; 32];
    let mut lens: [usize; 32] = [0; 32];
    let mut n = 0usize;
    let mut cur = pwd.dentry;
    loop {
        let Some(d) = dentries.get(cur) else {
            return Err(-ENOENT);
        };
        if d.d_inode == NIL {
            return Err(-ENOENT); // d_unlinked
        }
        if d.parent == cur || d.parent == NIL {
            break;
        }
        if n >= 32 {
            return Err(-ENAMETOOLONG);
        }
        names[n][..d.name_len].copy_from_slice(&d.name[..d.name_len]);
        lens[n] = d.name_len;
        n += 1;
        cur = d.parent;
    }
    // One '/' per name + the names + NUL.
    let mut total: usize = 1; // NUL
    for &l in &lens[..n] {
        total += l + 1; // '/' + name
    }
    if n == 0 {
        total += 1; // the root '/'
    }
    if total > size {
        return Err(-ERANGE);
    }
    if total > buf.len() {
        return Err(-ERANGE);
    }
    let mut pos = 0usize;
    if n == 0 {
        buf[pos] = b'/';
        pos += 1;
    }
    for i in (0..n).rev() {
        buf[pos] = b'/';
        pos += 1;
        buf[pos..pos + lens[i]].copy_from_slice(&names[i][..lens[i]]);
        pos += lens[i];
    }
    buf[pos] = 0;
    pos += 1;
    Ok(pos)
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
