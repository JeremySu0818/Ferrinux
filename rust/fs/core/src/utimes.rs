//! `vfs_utimes()` (fs/utimes.c:20) and
//! `do_utimes_path()` (fs/utimes.c:83) on the
//! fs-core tables. Timestamps are whole seconds;
//! the attribute set is handed to `notify_change`.
//! `UTIME_NOW` / `UTIME_OMIT` sentinels follow
//! include/linux/stat.h.

use super::access::AT_SYMLINK_NOFOLLOW;
use super::chmod::{
    Iattr, ATTR_ATIME, ATTR_ATIME_SET, ATTR_CTIME, ATTR_MTIME, ATTR_MTIME_SET, ATTR_TIMES_SET,
    ATTR_TOUCH,
};
use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::FileTable;
use super::permission::Cred;
use super::superblock::FileSystemRegistry;
use super::{EBADF, EINVAL, ENOENT};

/// `UTIME_NOW` (include/linux/stat.h).
pub const UTIME_NOW: i64 = (1i64 << 30) - 1;
/// `UTIME_OMIT` (include/linux/stat.h).
pub const UTIME_OMIT: i64 = (1i64 << 30) - 2;

/// A `timespec64` pair: `(atime_sec, atime_nsec,
/// mtime_sec, mtime_nsec)`. `None` models
/// `times == NULL` (touch).
pub type Times = (i64, i64, i64, i64);

/// `vfs_utimes()` (fs/utimes.c:20): validate the
/// nanosecond fields, build the attribute set,
/// run the permission gates, apply the times.
pub fn vfs_utimes(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    path: Path,
    times: Option<Times>,
) -> i32 {
    let Some(dentry) = dentries.get(path.dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -ENOENT;
    };
    let inode = *inode;
    let mut times = times;
    if let Some((_a_sec, a_nsec, _m_sec, m_nsec)) = times {
        if !nsec_valid(a_nsec) || !nsec_valid(m_nsec) {
            return -EINVAL;
        }
        if a_nsec == UTIME_NOW && m_nsec == UTIME_NOW {
            times = None; // both UTIME_NOW -> touch
        }
    }
    let mut attr = Iattr {
        ia_valid: ATTR_CTIME | ATTR_MTIME | ATTR_ATIME,
        ..Default::default()
    };
    if let Some((a_sec, a_nsec, m_sec, m_nsec)) = times {
        if a_nsec == UTIME_OMIT {
            attr.ia_valid &= !ATTR_ATIME;
        } else if a_nsec != UTIME_NOW {
            attr.ia_atime = a_sec;
            attr.ia_valid |= ATTR_ATIME_SET;
        }
        if m_nsec == UTIME_OMIT {
            attr.ia_valid &= !ATTR_MTIME;
        } else if m_nsec != UTIME_NOW {
            attr.ia_mtime = m_sec;
            attr.ia_valid |= ATTR_MTIME_SET;
        }
        attr.ia_valid |= ATTR_TIMES_SET;
    } else {
        attr.ia_valid |= ATTR_TOUCH;
    }
    // `notify_change` with `current_time()` as
    // `now`; the model has no clock, so a touch
    // advances both stamps to one tick past the
    // newer of the two.
    let now = inode.i_atime.max(inode.i_mtime).saturating_add(1);
    super::notify::notify_change(
        reg,
        cred,
        dentries,
        inodes,
        path.dentry,
        &mut attr,
        now,
        None,
        &mut || 0,
    )
}

/// `nsec_valid()` (include/linux/timekeeping.h):
/// `nsec >= 0 && nsec < NSEC_PER_SEC`, plus the
/// `UTIME_NOW` / `UTIME_OMIT` sentinels.
fn nsec_valid(nsec: i64) -> bool {
    (0..1_000_000_000).contains(&nsec) || nsec == UTIME_NOW || nsec == UTIME_OMIT
}

/// `do_futimens()` (fs/utimes.c): the fd form —
/// resolve the file's path and run `vfs_utimes`.
pub fn do_futimens(
    reg: &FileSystemRegistry,
    cred: &Cred,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    file: usize,
    times: Option<Times>,
) -> i32 {
    let Some(f) = files.get(file) else {
        return -EBADF;
    };
    vfs_utimes(reg, cred, dentries, inodes, f.f_path, times)
}

/// `do_utimes_path()` (fs/utimes.c:83): flag
/// validation, lookup, then `vfs_utimes`.
pub fn do_utimes_path(
    reg: &FileSystemRegistry,
    cred: &Cred,
    dentries: &DentryTable,
    inodes: &mut InodeTable,
    times: Option<Times>,
    flag: u32,
    lookup: &mut dyn FnMut() -> Result<Path, i32>,
) -> i32 {
    if flag & !(AT_SYMLINK_NOFOLLOW | super::link::AT_EMPTY_PATH) != 0 {
        return -EINVAL;
    }
    let path = match lookup() {
        Ok(p) => p,
        Err(e) => return e,
    };
    vfs_utimes(reg, cred, dentries, inodes, path, times)
}
