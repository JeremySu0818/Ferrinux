//! VFS core value model (fs/inode.c, fs/dcache.c,
//! fs/super.c, fs/mount.c, fs/namei.c; pinned v7.3.9).
//!
//! Fixed-capacity tables of inodes, dentries,
//! superblocks, mounts and files, mirroring the
//! upstream object graph. No `unsafe` code: handles
//! are table indices. The VFS locking/RCU machinery
//! is modeled as single-threaded state transitions.
//!
//! Honest absences: address-space/page cache, writeback,
//! dcache hash/lru lists, mount propagation, namespace
//! locks, `i_op`/`d_op` function-pointer dispatch
//! (modeled as op indices + caller callbacks).

#![no_std]
#![forbid(unsafe_code)]

pub mod access;
pub mod attr_privs;
pub mod chdir;
pub mod chmod;
pub mod chown;
pub mod close;
pub mod close_range;
pub mod copy_file_range;
pub mod create;
pub mod dentry;
pub mod dentry_open;
pub mod dup;
pub mod epoll;
pub mod epoll_ctl;
pub mod eventfd;
pub mod fadvise;
pub mod fallocate;
pub mod fchmodat;
pub mod fcntl;
pub mod fdtable;
pub mod filename_create;
pub mod fsync;
pub mod getdents;
pub mod inode;
pub mod inotify;
pub mod ioctl;
pub mod ksys;
pub mod ksys_lseek;
pub mod link;
pub mod llseek;
pub mod lookup;
pub mod lsm;
pub mod memfd;
pub mod mknod;
pub mod mount;
pub mod notify;
pub mod open;
pub mod path_openat;
pub mod permission;
pub mod pipe;
pub mod poll;
pub mod read_write;
pub mod readlink;
pub mod readv;
pub mod rename;
pub mod rename_at2;
pub mod sendfile;
pub mod signalfd;
pub mod slab_file_table;
pub mod splice;
pub mod stat;
pub mod statfs;
pub mod statx;
pub mod superblock;
pub mod symlink;
pub mod sync_range;
pub mod timerfd;
pub mod truncate;
pub mod utimes;
pub mod xattr;

/// NIL handle (no object).
pub const NIL: usize = usize::MAX;
/// Maximum inodes in the model.
pub const MAX_INODES: usize = 64;
/// Maximum dentries in the model.
pub const MAX_DENTRIES: usize = 128;
/// Maximum superblocks in the model.
pub const MAX_SUPERBLOCKS: usize = 16;
/// Maximum mounts in the model.
pub const MAX_MOUNTS: usize = 16;
/// Maximum open files in the model.
pub const MAX_FILES: usize = 32;
/// Maximum name length stored on a dentry.
pub const NAME_MAX: usize = 255;

/// `S_IFMT` (uapi/linux/stat.h).
pub const S_IFMT: u32 = 0o170000;
pub const S_IFSOCK: u32 = 0o140000;
pub const S_IFLNK: u32 = 0o120000;
pub const S_IFREG: u32 = 0o100000;
pub const S_IFBLK: u32 = 0o060000;
pub const S_IFDIR: u32 = 0o040000;
pub const S_IFCHR: u32 = 0o020000;
pub const S_IFIFO: u32 = 0o010000;

/// `MAY_*` permission masks (include/linux/fs.h).
pub const MAY_EXEC: u32 = 0x0000_0001;
pub const MAY_WRITE: u32 = 0x0000_0002;
pub const MAY_READ: u32 = 0x0000_0004;
pub const MAY_APPEND: u32 = 0x0000_0008;
/// `MAY_CHDIR` (include/linux/fs.h).
pub const MAY_CHDIR: u32 = 0x0000_0040;
pub const MAY_OPEN: u32 = 0x0000_0020;
pub const MAY_NOT_BLOCK: u32 = 0x0000_0080;

/// `S_*` `i_flags` bits (include/linux/fs.h).
pub const S_IMMUTABLE: u32 = 1 << 3;
pub const S_APPEND: u32 = 1 << 2;
pub const S_SWAPFILE: u32 = 1 << 8;

/// `S_ISVTX` sticky bit (uapi/linux/stat.h).
pub const S_ISVTX: u32 = 0o1000;
/// `S_IRWXO` other permission bits (uapi/linux/stat.h).
pub const S_IRWXO: u32 = 0o007;
/// `S_IWOTH` other-write bit (uapi/linux/stat.h).
pub const S_IWOTH: u32 = 0o002;
/// `S_ISUID` / `S_ISGID` / `S_IXGRP` (uapi/linux/stat.h).
pub const S_ISUID: u32 = 0o4000;
pub const S_ISGID: u32 = 0o2000;
pub const S_IXGRP: u32 = 0o010;

/// Superblock flags (include/linux/fs/super_types.h).
pub const SB_RDONLY: u32 = 1 << 0;
pub const SB_SYNCHRONOUS: u32 = 1 << 4;
pub const SB_MANDLOCK: u32 = 1 << 6;
pub const SB_I_NODEV: u32 = 0x0000_0004;

/// Mount flags (include/linux/mount.h).
pub const MNT_NODEV: u32 = 0x02;

/// Capability bits (include/uapi/linux/capability.h).
pub const CAP_CHOWN: u32 = 0;
pub const CAP_DAC_OVERRIDE: u32 = 1;
pub const CAP_DAC_READ_SEARCH: u32 = 2;
pub const CAP_FOWNER: u32 = 3;
pub const CAP_FSETID: u32 = 4;
pub const CAP_MKNOD: u32 = 27;
pub const CAP_SYS_ADMIN: u32 = 21;

/// `FMODE_*` (include/linux/fs.h).
pub const FMODE_READ: u32 = 1 << 0;
pub const FMODE_WRITE: u32 = 1 << 1;
pub const FMODE_LSEEK: u32 = 1 << 2;
pub const FMODE_PREAD: u32 = 1 << 3;
pub const FMODE_PWRITE: u32 = 1 << 4;
/// `FMODE_RANDOM` (include/linux/fs.h:140).
pub const FMODE_RANDOM: u32 = 1 << 12;
/// `FMODE_NOREUSE` (include/linux/fs.h:166).
pub const FMODE_NOREUSE: u32 = 1 << 23;
pub const FMODE_EXEC: u32 = 1 << 5;
pub const FMODE_PATH: u32 = 1 << 14;
pub const FMODE_ATOMIC_POS: u32 = 1 << 15;
pub const FMODE_WRITER: u32 = 1 << 16;
pub const FMODE_CAN_READ: u32 = 1 << 17;
pub const FMODE_CAN_WRITE: u32 = 1 << 18;
pub const FMODE_OPENED: u32 = 1 << 19;
pub const FMODE_CREATED: u32 = 1 << 20;
pub const FMODE_NONOTIFY: u32 = 1 << 25;
pub const FMODE_NONOTIFY_PERM: u32 = 1 << 26;
pub const FMODE_NOWAIT: u32 = 1 << 27;
pub const FMODE_CAN_ODIRECT: u32 = 1 << 22;

/// `DCACHE_*` flags (include/linux/dcache.h).
pub const DCACHE_OP_HASH: u32 = 1 << 0;
pub const DCACHE_OP_COMPARE: u32 = 1 << 1;
pub const DCACHE_OP_REVALIDATE: u32 = 1 << 2;
pub const DCACHE_OP_DELETE: u32 = 1 << 3;
pub const DCACHE_OP_PRUNE: u32 = 1 << 4;
pub const DCACHE_DISCONNECTED: u32 = 1 << 5;
pub const DCACHE_REFERENCED: u32 = 1 << 6;
pub const DCACHE_OP_WEAK_REVALIDATE: u32 = 1 << 11;
pub const DCACHE_OP_REAL: u32 = 1 << 23;

/// `I_DIRTY` (include/linux/fs.h): sync + datasync + pages.
pub const I_DIRTY: u32 = (1 << 0) | (1 << 1) | (1 << 2);
/// `I_*` inode state bits (include/linux/fs.h).
pub const I_DIRTY_SYNC: u32 = 1 << 0;
pub const I_DIRTY_DATASYNC: u32 = 1 << 1;
pub const I_DIRTY_PAGES: u32 = 1 << 2;
pub const I_DIRTY_TIME: u32 = 1 << 3;
pub const I_NEW: u32 = 1 << 7;
pub const I_FREEING: u32 = 1 << 8;
pub const I_WILL_FREE: u32 = 1 << 9;
pub const I_SYNC: u32 = 1 << 10;
pub const I_REFERENCED: u32 = 1 << 11;
pub const I_CLEAR: u32 = 1 << 12;
pub const I_DONTCACHE: u32 = 1 << 13;
pub const I_READONLY: u32 = 1 << 14;
pub const I_NFS_REVAL: u32 = 1 << 15;
pub const I_PROMOTED: u32 = 1 << 16;
pub const I_DEFERRED_REMOVE: u32 = 1 << 17;
pub const I_SUICIDAL: u32 = 1 << 18;
pub const I_LINKABLE: u32 = 1 << 19;
pub const I_ALLOCATED: u32 = 1 << 20;
pub const I_OBSOLETE: u32 = 1 << 21;
pub const I_DIOCHECK: u32 = 1 << 22;
pub const I_REVALIDATE: u32 = 1 << 23;
pub const I_SYNCING: u32 = 1 << 24;

/// `MS_*` superblock/mount flags (include/uapi/linux/mount.h).
pub const MS_RDONLY: u32 = 1;
pub const MS_NOSUID: u32 = 1 << 1;
pub const MS_NODEV: u32 = 1 << 2;
pub const MS_NOEXEC: u32 = 1 << 3;
pub const MS_SYNCHRONOUS: u32 = 1 << 4;
pub const MS_REMOUNT: u32 = 1 << 5;
pub const MS_MGC_VAL: u32 = 1 << 6;
pub const MS_MGC_MASK: u32 = 0x1f << 6;
pub const MS_BIND: u32 = 1 << 12;
pub const MS_MOVE: u32 = 1 << 13;
pub const MS_REC: u32 = 1 << 14;
pub const MS_VERBOSE: u32 = 1 << 15;
pub const MS_SILENT: u32 = 1 << 16;
pub const MS_DIRSYNC: u32 = 1 << 17;
pub const MS_LAZY: u32 = 1 << 18;
pub const MS_ACTIVE: u32 = 1 << 19;
pub const MS_NOUSER: u32 = 1 << 20;
pub const MS_REMOVED: u32 = 1 << 21;
pub const MS_UNMOUNTABLE: u32 = 1 << 22;
pub const MS_NODIRATIME: u32 = 1 << 23;
pub const MS_RBIND: u32 = 1 << 24;
pub const MS_UNBINDABLE: u32 = 1 << 25;
pub const MS_PRIVATE: u32 = 1 << 26;
pub const MS_SLAVE: u32 = 1 << 27;
pub const MS_SHARED: u32 = 1 << 28;
pub const MS_RELATIME: u32 = 1 << 29;
pub const MS_STRICTATIME: u32 = 1 << 30;

/// `LOOKUP_*` flags (include/linux/namei.h, pinned).
pub const LOOKUP_FOLLOW: u32 = 1 << 0;
pub const LOOKUP_DIRECTORY: u32 = 1 << 1;
pub const LOOKUP_AUTOMOUNT: u32 = 1 << 2;
pub const LOOKUP_EMPTY: u32 = 1 << 3;
pub const LOOKUP_LINKAT_EMPTY: u32 = 1 << 4;
pub const LOOKUP_DOWN: u32 = 1 << 5;
pub const LOOKUP_MOUNTPOINT: u32 = 1 << 6;
pub const LOOKUP_REVAL: u32 = 1 << 7;
pub const LOOKUP_RCU: u32 = 1 << 8;
pub const LOOKUP_CACHED: u32 = 1 << 9;
pub const LOOKUP_PARENT: u32 = 1 << 10;
pub const LOOKUP_OPEN: u32 = 1 << 16;
pub const LOOKUP_CREATE: u32 = 1 << 17;
pub const LOOKUP_EXCL: u32 = 1 << 18;
pub const LOOKUP_RENAME_TARGET: u32 = 1 << 19;
pub const LOOKUP_NO_SYMLINKS: u32 = 1 << 24;
pub const LOOKUP_NO_MAGICLINKS: u32 = 1 << 25;
pub const LOOKUP_NO_XDEV: u32 = 1 << 26;
pub const LOOKUP_BENEATH: u32 = 1 << 27;
pub const LOOKUP_IN_ROOT: u32 = 1 << 28;

/// `EINVAL` / `ENOENT` / `ENOMEM` / `EEXIST` / `ENOTDIR`.
pub const EINVAL: i32 = 22;
pub const ENOENT: i32 = 2;
pub const ENOMEM: i32 = 12;
pub const EEXIST: i32 = 17;
pub const ENOTDIR: i32 = 20;
pub const EPERM: i32 = 1;
pub const ENODEV: i32 = 19;
pub const EIO: i32 = 5;
pub const EISDIR: i32 = 21;
pub const EFTYPE: i32 = 134;
pub const ENOTEMPTY: i32 = 39;
pub const ENAMETOOLONG: i32 = 36;
pub const ENOSPC: i32 = 28;
pub const EACCES: i32 = 13;
pub const ELOOP: i32 = 40;
pub const EROFS: i32 = 30;
pub const EAGAIN: i32 = 11;
pub const ECHILD: i32 = 10;
pub const EBADF: i32 = 9;
pub const EBUSY: i32 = 16;
pub const EMLINK: i32 = 31;
pub const EXDEV: i32 = 18;
pub const EOPNOTSUPP: i32 = 95;
pub const ENXIO: i32 = 6;
pub const ESPIPE: i32 = 29;
pub const EPIPE: i32 = 32;
pub const EFAULT: i32 = 14;
pub const EOVERFLOW: i32 = 75;
pub const ESTALE: i32 = 116;
/// `EOPENSTALE` (include/linux/errno.h).
pub const EOPENSTALE: i32 = 518;
/// `ENOSYS` (include/uapi/asm-generic/errno.h).
pub const ENOSYS: i32 = 38;
/// `ENOTTY` (include/uapi/asm-generic/errno.h).
pub const ENOTTY: i32 = 25;
/// `ENOIOCTLCMD` (include/uapi/asm-generic/errno.h).
pub const ENOIOCTLCMD: i32 = 524;
/// `EFBIG` (include/uapi/asm-generic/errno.h).
pub const EFBIG: i32 = 27;
/// `EMFILE` (include/uapi/asm-generic/errno.h).
pub const EMFILE: i32 = 24;
/// `MAX_FDS` (model fd-table capacity).
pub const MAX_FDS: usize = 64;
/// `ETXTBSY` (include/uapi/asm-generic/errno.h).
pub const ETXTBSY: i32 = 26;
/// `ENFILE` (include/uapi/asm-generic/errno.h).
pub const ENFILE: i32 = 23;
/// `EINTR` (include/uapi/asm-generic/errno.h).
pub const EINTR: i32 = 4;
/// `ENODATA` (include/uapi/asm-generic/errno.h).
pub const ENODATA: i32 = 61;
/// `ERANGE` (include/uapi/asm-generic/errno.h).
pub const ERANGE: i32 = 34;
