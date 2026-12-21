//! `do_dentry_open` (fs/open.c:934) and
//! `handle_truncate` (fs/namei.c:4292) on the
//! fs-core tables. `security_file_open` runs after
//! `f_op` installation and before `->open`;
//! `security_file_truncate` runs after
//! `get_write_access` and before `do_truncate`.
//! `fsnotify_open_perm_and_set_mode`, `break_lease`,
//! `file_ra_state_init` and the page-cache half of
//! `do_truncate` (`truncate_inode_pages`) are 0 /
//! recorded absences; `notify_change`'s setsize is
//! modeled as the `i_size` update.

use super::dentry::DentryTable;
use super::inode::{Inode, InodeTable};
use super::open::{
    File, FileTable, __O_REGULAR, O_CREAT, O_DIRECT, O_EXCL, O_NOCTTY, O_PATH, O_TRUNC,
};
use super::{
    EINVAL, ENODEV, ENOENT, ENOMEM, FMODE_ATOMIC_POS, FMODE_CAN_ODIRECT, FMODE_CAN_READ,
    FMODE_CAN_WRITE, FMODE_LSEEK, FMODE_OPENED, FMODE_PATH, FMODE_PREAD, FMODE_PWRITE, FMODE_READ,
    FMODE_WRITE, FMODE_WRITER, NIL, S_IFBLK, S_IFCHR, S_IFIFO, S_IFMT, S_IFSOCK,
};

/// The `->open` hook signature (`struct file_operations`).
pub type OpenHook<'a> = &'a mut dyn FnMut(&Inode, &mut File) -> i32;

/// `struct file_operations` presence model: which
/// callbacks the operations table provides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fops {
    pub open: bool,
    pub read: bool,
    pub write: bool,
    pub llseek: bool,
    pub direct_io: bool,
}

/// `special_file()` (include/linux/fs.h:3199).
pub fn special_file(mode: u32) -> bool {
    matches!(mode & S_IFMT, S_IFCHR | S_IFBLK | S_IFIFO | S_IFSOCK)
}

/// `get_write_access()` (fs/internal.h): take a write
/// hold on the inode; `-ENOMEM` if it is not live.
pub fn get_write_access(inodes: &mut InodeTable, handle: usize) -> i32 {
    let Some(inode) = inodes.get_mut(handle) else {
        return -ENOMEM;
    };
    if !inode.allocated {
        return -ENOMEM;
    }
    inode.write_access += 1;
    0
}

/// `put_write_access()` (fs/internal.h).
pub fn put_write_access(inodes: &mut InodeTable, handle: usize) {
    if let Some(inode) = inodes.get_mut(handle) {
        inode.write_access = inode.write_access.saturating_sub(1);
    }
}

/// `do_dentry_open()` (fs/open.c:934): bind the file
/// to its inode, take read/write access, install
/// `f_op`, run `security_file_open`, run `->open`, and
/// set the FMODE result bits. `fops` is the inode's
/// `i_fop` table; `open` is the `->open` hook when
/// present. `cred`/`lsm` feed `security_file_open`;
/// `None` hooks allow.
#[allow(clippy::too_many_arguments)] // the pinned do_dentry_open context
pub fn do_dentry_open(
    files: &mut FileTable,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    file: usize,
    fops: Option<Fops>,
    fops_index: u32,
    open: Option<OpenHook<'_>>,
    cred: &super::permission::Cred,
    lsm: Option<&mut super::lsm::LsmHooks<'_>>,
) -> i32 {
    let Some(path) = files.get(file).map(|f| f.f_path) else {
        return -ENOENT;
    };
    let Some(dentry) = dentries.get(path.dentry) else {
        return -ENOENT;
    };
    let Some(inode_handle) = (dentry.d_inode != NIL).then_some(dentry.d_inode) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(inode_handle) else {
        return -ENOENT;
    };
    let inode_mode = inode.i_mode;
    let regular_or_dir = inode.is_reg() || inode.is_dir();
    let Some(f) = files.get_mut(file) else {
        return -ENOENT;
    };
    f.f_inode = inode_handle;
    let mut took_write = false;
    if f.f_flags & O_PATH != 0 {
        // O_PATH: path-only file, empty fops.
        f.f_mode = FMODE_PATH | FMODE_OPENED | super::FMODE_NONOTIFY;
        f.f_op = 0;
        return 0;
    }
    if f.f_mode & (FMODE_READ | FMODE_WRITE) == FMODE_READ {
        if let Some(inode) = inodes.get_mut(inode_handle) {
            inode.readcount += 1;
        }
    } else if f.f_mode & FMODE_WRITE != 0 && !special_file(inode_mode) {
        if get_write_access(inodes, inode_handle) != 0 {
            cleanup_file(files, file);
            return -ENOMEM;
        }
        took_write = true;
        files.get_mut(file).unwrap().f_mode |= FMODE_WRITER;
    }
    if regular_or_dir {
        files.get_mut(file).unwrap().f_mode |= FMODE_ATOMIC_POS;
    }
    let Some(fops) = fops else {
        // No `i_fop`: -ENODEV, cleanup.
        cleanup_all(files, inodes, file, inode_handle, took_write);
        return -ENODEV;
    };
    files.get_mut(file).unwrap().f_op = fops_index;
    // `security_file_open(f)`: after `f_op` installation,
    // before `->open`; a denial runs the same cleanup
    // (write access / readcount dropped) as a `->open`
    // failure.
    let f_flags = files.get(file).unwrap().f_flags;
    let error =
        super::lsm::security_file_open(lsm, cred, f_flags, inodes.get(inode_handle).unwrap());
    if error != 0 {
        cleanup_all(files, inodes, file, inode_handle, took_write);
        return error;
    }
    files.get_mut(file).unwrap().f_mode |= FMODE_LSEEK | FMODE_PREAD | FMODE_PWRITE;
    if let Some(open) = open {
        let err = open(
            inodes.get(inode_handle).unwrap(),
            files.get_mut(file).unwrap(),
        );
        if err != 0 {
            cleanup_all(files, inodes, file, inode_handle, took_write);
            return if err > 0 { -EINVAL } else { err };
        }
    }
    let Some(f) = files.get_mut(file) else {
        return -ENOENT;
    };
    f.f_mode |= FMODE_OPENED;
    if f.f_mode & FMODE_READ != 0 && fops.read {
        f.f_mode |= FMODE_CAN_READ;
    }
    if f.f_mode & FMODE_WRITE != 0 && fops.write {
        f.f_mode |= FMODE_CAN_WRITE;
    }
    if !fops.llseek {
        f.f_mode &= !FMODE_LSEEK;
    }
    if fops.direct_io {
        f.f_mode |= FMODE_CAN_ODIRECT;
    }
    f.f_flags &= !(O_CREAT | O_EXCL | O_NOCTTY | O_TRUNC | __O_REGULAR);
    let f_flags = f.f_flags;
    let f_mode = f.f_mode;
    if f_flags & O_DIRECT != 0 && f_mode & FMODE_CAN_ODIRECT == 0 {
        // Already opened. The caller owns teardown via fput.
        return -EINVAL;
    }
    0
}

fn cleanup_file(files: &mut FileTable, file: usize) {
    if let Some(f) = files.get_mut(file) {
        f.f_path.mnt = NIL;
        f.f_path.dentry = NIL;
        f.f_inode = NIL;
    }
}

fn cleanup_all(
    files: &mut FileTable,
    inodes: &mut InodeTable,
    file: usize,
    inode_handle: usize,
    took_write: bool,
) {
    if took_write {
        put_write_access(inodes, inode_handle);
    } else if files.get(file).unwrap().f_mode & (FMODE_READ | FMODE_WRITE) == FMODE_READ {
        inodes.get_mut(inode_handle).unwrap().readcount -= 1;
    }
    cleanup_file(files, file);
}

/// `do_truncate()` (fs/open.c:39): negative length
/// is `-EINVAL`; the privilege-drop mask comes from
/// `dentry_needs_remove_privs`, then `notify_change`
/// with `ATTR_SIZE | ATTR_CTIME`. The
/// `truncate_inode_pages` page-cache half is a
/// recorded absence.
#[allow(clippy::too_many_arguments)] // the pinned do_truncate context
pub fn do_truncate(
    reg: &super::superblock::FileSystemRegistry,
    cred: &super::permission::Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    dentry: usize,
    length: i64,
) -> i32 {
    if length < 0 {
        return -EINVAL;
    }
    let Some(d) = dentries.get(dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(d.d_inode) else {
        return -ENOENT;
    };
    let inode = *inode;
    let mask = super::attr_privs::dentry_needs_remove_privs(cred, &inode, &mut || 0);
    if mask < 0 {
        return mask;
    }
    let mut attr = super::chmod::Iattr {
        ia_valid: super::chmod::ATTR_SIZE | super::chmod::ATTR_CTIME | mask as u32,
        ia_size: length,
        ..Default::default()
    };
    super::notify::notify_change(
        reg,
        cred,
        dentries,
        inodes,
        dentry,
        &mut attr,
        inode.i_ctime, // no model clock: restamp with the current value
        None,
        &mut || 0,
    )
}

/// `handle_truncate()` (fs/namei.c:4292): write access,
/// `security_file_truncate`, `do_truncate(..., 0, ...)`,
/// drop the access (always, including on an LSM denial).
pub fn handle_truncate(
    reg: &super::superblock::FileSystemRegistry,
    cred: &super::permission::Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    files: &FileTable,
    file: usize,
    lsm: Option<&mut super::lsm::LsmHooks<'_>>,
) -> i32 {
    let Some(f) = files.get(file) else {
        return -ENOENT;
    };
    let path = f.f_path;
    let Some(dentry) = dentries.get(path.dentry) else {
        return -ENOENT;
    };
    if dentry.d_inode == NIL {
        return -ENOENT;
    }
    let inode_handle = dentry.d_inode;
    let error = get_write_access(inodes, inode_handle);
    if error != 0 {
        return error;
    }
    let error = super::lsm::security_file_truncate(lsm, cred);
    let error = if error != 0 {
        error
    } else {
        do_truncate(reg, cred, dentries, inodes, path.dentry, 0)
    };
    put_write_access(inodes, inode_handle);
    error
}
