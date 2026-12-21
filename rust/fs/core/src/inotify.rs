//! `do_inotify_init()` (fs/notify/inotify/inotify_user.c:685),
//! `inotify_add_watch()` (fs/notify/inotify/inotify_user.c:717)
//! and `inotify_rm_watch()` (fs/notify/inotify/inotify_user.c:781).
//! The `fsnotify_group` registry carries the watches
//! (wd idr, mask, flags); path resolution is a
//! caller seam returning the inode handle.

use super::dentry::DentryTable;
use super::fcntl::O_CLOEXEC;
use super::fdtable::FdTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::{FileTable, O_NONBLOCK, O_RDONLY};
use super::{
    EBADF, EEXIST, EINVAL, ENFILE, ENOMEM, FMODE_CAN_READ, FMODE_READ, LOOKUP_DIRECTORY,
    LOOKUP_FOLLOW, NIL, S_IFDIR, S_IFMT,
};

/// `IN_*` event bits (uapi/linux/inotify.h).
pub const IN_ACCESS: u32 = 0x0000_0001;
pub const IN_MODIFY: u32 = 0x0000_0002;
pub const IN_ATTRIB: u32 = 0x0000_0004;
pub const IN_CLOSE_WRITE: u32 = 0x0000_0008;
pub const IN_CLOSE_NOWRITE: u32 = 0x0000_0010;
pub const IN_OPEN: u32 = 0x0000_0020;
pub const IN_MOVED_FROM: u32 = 0x0000_0040;
pub const IN_MOVED_TO: u32 = 0x0000_0080;
pub const IN_CREATE: u32 = 0x0000_0100;
pub const IN_DELETE: u32 = 0x0000_0200;
pub const IN_DELETE_SELF: u32 = 0x0000_0400;
pub const IN_MOVE_SELF: u32 = 0x0000_0800;
pub const IN_UNMOUNT: u32 = 0x0000_2000;
pub const IN_Q_OVERFLOW: u32 = 0x0000_4000;
pub const IN_IGNORED: u32 = 0x0000_8000;
pub const IN_EXCL_UNLINK: u32 = 0x0400_0000;
pub const IN_ONLYDIR: u32 = 0x0100_0000;
pub const IN_DONT_FOLLOW: u32 = 0x0200_0000;
pub const IN_MASK_CREATE: u32 = 0x1000_0000;
pub const IN_MASK_ADD: u32 = 0x2000_0000;
pub const IN_ISDIR: u32 = 0x4000_0000;
pub const IN_ONESHOT: u32 = 0x8000_0000;
/// `IN_ALL_EVENTS` (uapi/linux/inotify.h).
pub const IN_ALL_EVENTS: u32 = IN_ACCESS
    | IN_MODIFY
    | IN_ATTRIB
    | IN_CLOSE_WRITE
    | IN_CLOSE_NOWRITE
    | IN_OPEN
    | IN_MOVED_FROM
    | IN_MOVED_TO
    | IN_DELETE
    | IN_CREATE
    | IN_DELETE_SELF
    | IN_MOVE_SELF;
/// `ALL_INOTIFY_BITS` (include/linux/inotify.h).
pub const ALL_INOTIFY_BITS: u32 = IN_ALL_EVENTS
    | IN_UNMOUNT
    | IN_Q_OVERFLOW
    | IN_IGNORED
    | IN_ONLYDIR
    | IN_DONT_FOLLOW
    | IN_EXCL_UNLINK
    | IN_MASK_ADD
    | IN_MASK_CREATE
    | IN_ISDIR
    | IN_ONESHOT;
/// The `inotify_fops` operations index (the
/// `f_op` identity check in `inotify_add_watch`).
pub const INOTIFY_FOPS: u32 = 3;

/// `IN_CLOEXEC` / `IN_NONBLOCK` alias the `O_*`
/// constants (uapi/linux/inotify.h).
pub const IN_CLOEXEC: u32 = O_CLOEXEC;
pub const IN_NONBLOCK: u32 = O_NONBLOCK;
/// `FS_UNMOUNT` / `FS_EVENT_ON_CHILD`
/// (include/linux/fsnotify_backend.h).
pub const FS_UNMOUNT: u32 = 0x0000_2000;
pub const FS_EVENT_ON_CHILD: u32 = 0x0800_0000;
/// `INOTIFY_MARK_FLAGS` model bits.
pub const MARK_FLAG_EXCL_UNLINK: u32 = 1;
pub const MARK_FLAG_IN_ONESHOT: u32 = 2;

/// `struct inotify_inode_mark` value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InotifyWatch {
    pub inode: usize,
    pub wd: i32,
    pub mask: u32,
    pub flags: u32,
    pub allocated: bool,
}

/// `struct fsnotify_group` value model.
#[derive(Clone, Debug)]
pub struct InotifyGroup {
    pub watches: [Option<InotifyWatch>; 16],
    /// The next wd (the idr starts at 1).
    pub next_wd: i32,
    pub allocated: bool,
}

impl Default for InotifyGroup {
    fn default() -> Self {
        InotifyGroup {
            watches: core::array::from_fn(|_| None),
            next_wd: 1,
            allocated: false,
        }
    }
}

/// The inotify group registry.
#[derive(Clone, Debug)]
pub struct InotifyTable {
    pub groups: [Option<InotifyGroup>; 16],
}

impl Default for InotifyTable {
    fn default() -> Self {
        InotifyTable {
            groups: core::array::from_fn(|_| None),
        }
    }
}

impl InotifyTable {
    pub fn alloc_group(&mut self) -> Result<usize, i32> {
        for (i, slot) in self.groups.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(InotifyGroup {
                    allocated: true,
                    ..Default::default()
                });
                return Ok(i);
            }
        }
        Err(-ENOMEM)
    }
}

/// `inotify_arg_to_mask()` (fs/notify/inotify/inotify_user.c:99).
pub fn inotify_arg_to_mask(inode: &super::inode::Inode, arg: u32) -> u32 {
    let mut mask = FS_UNMOUNT;
    if inode.i_mode & S_IFMT == S_IFDIR {
        mask |= FS_EVENT_ON_CHILD;
    }
    mask | (arg & IN_ALL_EVENTS)
}

/// `inotify_arg_to_flags()` (fs/notify/inotify/inotify_user.c:120).
pub fn inotify_arg_to_flags(arg: u32) -> u32 {
    let mut flags = 0;
    if arg & IN_EXCL_UNLINK != 0 {
        flags |= MARK_FLAG_EXCL_UNLINK;
    }
    if arg & IN_ONESHOT != 0 {
        flags |= MARK_FLAG_IN_ONESHOT;
    }
    flags
}

/// `do_inotify_init()` (fs/notify/inotify/inotify_user.c:685):
/// `IN_CLOEXEC | IN_NONBLOCK` only; an `O_RDONLY`
/// file over an anon inode.
#[allow(clippy::too_many_arguments)] // the pinned do_inotify_init context
pub fn do_inotify_init(
    fds: &mut FdTable,
    dentries: &mut DentryTable,
    inodes: &mut InodeTable,
    files: &mut FileTable,
    groups: &mut InotifyTable,
    flags: u32,
) -> Result<usize, i32> {
    if flags & !(IN_CLOEXEC | IN_NONBLOCK) != 0 {
        return Err(-EINVAL);
    }
    let group = groups.alloc_group()?;
    let ino = inodes.new_inode(0).map_err(|_| -ENFILE)?;
    inodes.get_mut(ino).unwrap().i_private = group as u64;
    inodes.get_mut(ino).unwrap().i_fop = INOTIFY_FOPS;
    let d = dentries.d_alloc(NIL, b"inotify").map_err(|_| -ENFILE)?;
    dentries.d_instantiate(d, ino);
    let f = files.alloc_empty_file(O_RDONLY | flags)?;
    {
        let f = files.get_mut(f).unwrap();
        f.f_path = Path {
            mnt: NIL,
            dentry: d,
        };
        f.f_mode = FMODE_READ | FMODE_CAN_READ;
    }
    let fd = fds.alloc_fd(0)?;
    fds.install(fd, f, flags & IN_CLOEXEC != 0)?;
    Ok(fd)
}

/// Resolve the inotify group for an fd; `-EBADF`
/// for an unknown fd, `-EINVAL` for a non-inotify
/// file (the `f_op` check is modeled by the
/// group index tagging the inode).
fn group_for_fd(
    fds: &FdTable,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    fd: i32,
) -> Result<usize, i32> {
    if fd < 0 {
        return Err(-EBADF);
    }
    let Some(entry) = fds.get(fd as usize) else {
        return Err(-EBADF);
    };
    let Some(f) = files.get(entry.file) else {
        return Err(-EBADF);
    };
    let Some(d) = dentries.get(f.f_path.dentry) else {
        return Err(-EINVAL);
    };
    let Some(inode) = inodes.get(d.d_inode) else {
        return Err(-EINVAL);
    };
    if inode.i_fop != INOTIFY_FOPS || inode.i_private >= 16 {
        return Err(-EINVAL);
    }
    Ok(inode.i_private as usize)
}

/// `inotify_add_watch()` (fs/notify/inotify/inotify_user.c:717):
/// mask validation, fd/inotify checks, the lookup
/// seam, then watch create/update.
#[allow(clippy::too_many_arguments)] // the pinned inotify_add_watch context
pub fn inotify_add_watch(
    fds: &FdTable,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    groups: &mut InotifyTable,
    fd: i32,
    lookup: &mut dyn FnMut(u32) -> Result<usize, i32>,
    mask: u32,
) -> Result<i32, i32> {
    if mask & !ALL_INOTIFY_BITS != 0 || mask & ALL_INOTIFY_BITS == 0 {
        return Err(-EINVAL);
    }
    let group = group_for_fd(fds, files, dentries, inodes, fd)?;
    if mask & IN_MASK_ADD != 0 && mask & IN_MASK_CREATE != 0 {
        return Err(-EINVAL);
    }
    let mut lookup_flags = 0;
    if mask & IN_DONT_FOLLOW == 0 {
        lookup_flags |= LOOKUP_FOLLOW;
    }
    if mask & IN_ONLYDIR != 0 {
        lookup_flags |= LOOKUP_DIRECTORY;
    }
    let inode_handle = lookup(lookup_flags)?;
    let Some(inode) = inodes.get(inode_handle) else {
        return Err(-EINVAL);
    };
    let inode = *inode;
    let Some(g) = groups.groups.get_mut(group).and_then(|s| s.as_mut()) else {
        return Err(-EINVAL);
    };
    let existing = g
        .watches
        .iter()
        .position(|w| w.as_ref().is_some_and(|w| w.inode == inode_handle));
    if let Some(i) = existing {
        if mask & IN_MASK_CREATE != 0 {
            return Err(-EEXIST);
        }
        if mask & IN_MASK_ADD == 0 {
            g.watches[i].as_mut().unwrap().mask = 0;
            g.watches[i].as_mut().unwrap().flags &= !(MARK_FLAG_EXCL_UNLINK | MARK_FLAG_IN_ONESHOT);
        }
        let w = g.watches[i].as_mut().unwrap();
        w.mask |= inotify_arg_to_mask(&inode, mask);
        w.flags |= inotify_arg_to_flags(mask);
        return Ok(w.wd);
    }
    for slot in g.watches.iter_mut() {
        if slot.is_none() {
            let wd = g.next_wd;
            g.next_wd += 1;
            *slot = Some(InotifyWatch {
                inode: inode_handle,
                wd,
                mask: inotify_arg_to_mask(&inode, mask),
                flags: inotify_arg_to_flags(mask),
                allocated: true,
            });
            return Ok(wd);
        }
    }
    Err(-ENOMEM)
}

/// `inotify_rm_watch()` (fs/notify/inotify/inotify_user.c:781):
/// remove the watch by wd; missing → `-EINVAL`.
pub fn inotify_rm_watch(
    fds: &FdTable,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    groups: &mut InotifyTable,
    fd: i32,
    wd: i32,
) -> i32 {
    let Ok(group) = group_for_fd(fds, files, dentries, inodes, fd) else {
        return -EBADF;
    };
    let Some(g) = groups.groups.get_mut(group).and_then(|s| s.as_mut()) else {
        return -EINVAL;
    };
    match g
        .watches
        .iter()
        .position(|w| w.as_ref().is_some_and(|w| w.wd == wd))
    {
        Some(i) => {
            g.watches[i] = None;
            0
        }
        None => -EINVAL,
    }
}
