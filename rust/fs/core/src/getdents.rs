//! `getdents64()` (fs/readdir.c:389),
//! `iterate_dir()` (fs/readdir.c:87) and
//! `filldir64()` (fs/readdir.c:346) on the
//! fs-core tables. Directory children are the
//! hashed dentries whose `parent` is the
//! directory, visited in table order; the
//! cookie is the dentry handle (`f_pos` resumes
//! after it). `security_file_permission` and
//! `fsnotify_file_perm` are recorded as the
//! `MAY_READ` `inode_permission` gate.

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::open::FileTable;
use super::permission::{inode_permission, Cred};
use super::superblock::FileSystemRegistry;
use super::{
    EBADF, EIO, ENOMEM, ENOTDIR, ENOENT, MAY_READ, NIL, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO,
    S_IFLNK, S_IFMT, S_IFREG, S_IFSOCK,
};

/// `DT_*` (uapi/linux/dirent.h).
pub const DT_UNKNOWN: u8 = 0;
pub const DT_FIFO: u8 = 1;
pub const DT_CHR: u8 = 2;
pub const DT_DIR: u8 = 4;
pub const DT_BLK: u8 = 6;
pub const DT_REG: u8 = 8;
pub const DT_LNK: u8 = 10;
pub const DT_SOCK: u8 = 12;
/// `S_DT_MASK` (include/linux/dcache.h).
pub const S_DT_MASK: u32 = 0x0f;
/// `offsetof(linux_dirent64, d_name)`.
pub const DIRENT64_SIZE: usize = 19;
/// `PATH_MAX` (uapi/linux/limits.h).
pub const PATH_MAX: usize = 4096;
/// `MAX_GENTDENT64` (model buffer capacity).
pub const MAX_GENTDENT64: usize = 64;

/// `struct linux_dirent64` value model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dirent64 {
    pub d_ino: u64,
    pub d_off: i64,
    pub d_reclen: u16,
    pub d_type: u8,
    pub d_name: [u8; 256],
    pub name_len: usize,
}

impl Default for Dirent64 {
    fn default() -> Self {
        Dirent64 {
            d_ino: 0,
            d_off: 0,
            d_reclen: 0,
            d_type: 0,
            d_name: [0; 256],
            name_len: 0,
        }
    }
}

/// The `getdents_callback64` fill buffer.
#[derive(Clone, Debug)]
pub struct GetdentsBuf {
    pub entries: [Option<Dirent64>; MAX_GENTDENT64],
    pub n: usize,
    /// Remaining user buffer space (`ctx->count`).
    pub remaining: u32,
    /// Next cookie (`ctx->pos`).
    pub pos: i64,
    pub prev_reclen: u32,
    pub error: i32,
}

impl Default for GetdentsBuf {
    fn default() -> Self {
        GetdentsBuf {
            entries: core::array::from_fn(|_| None),
            n: 0,
            remaining: 0,
            pos: 0,
            prev_reclen: 0,
            error: 0,
        }
    }
}

impl GetdentsBuf {
    pub fn new(count: u32) -> Self {
        GetdentsBuf {
            remaining: count,
            ..Default::default()
        }
    }
}

/// `verify_dirent_name()` (fs/readdir.c:155).
fn verify_dirent_name(name: &[u8]) -> i32 {
    if name.is_empty() || name.len() >= PATH_MAX || name.contains(&b'/') {
        -EIO
    } else {
        0
    }
}

/// `filldir64()` (fs/readdir.c:346): verify the
/// name, align the record, and append it while
/// space remains.
pub fn filldir64(buf: &mut GetdentsBuf, name: &[u8], offset: i64, ino: u64, d_type: u8) -> bool {
    let err = verify_dirent_name(name);
    if err != 0 {
        buf.error = err;
        return false;
    }
    let reclen = DIRENT64_SIZE
        .saturating_add(name.len() + 1)
        .div_ceil(8)
        * 8;
    if (reclen as u32) > buf.remaining {
        return false;
    }
    if buf.n >= buf.entries.len() {
        buf.error = -ENOMEM;
        return false;
    }
    // The previous entry's `d_off` is patched to
    // this entry's offset (the syscall also patches
    // the final one after the loop).
    if buf.prev_reclen != 0 && buf.n > 0 {
        if let Some(prev) = buf.entries.get_mut(buf.n - 1) {
            if let Some(prev) = prev.as_mut() {
                prev.d_off = offset;
            }
        }
    }
    let mut e = Dirent64 {
        d_ino: ino,
        d_off: offset,
        d_reclen: reclen as u16,
        d_type: d_type & (S_DT_MASK as u8),
        ..Default::default()
    };
    e.name_len = name.len();
    e.d_name[..name.len()].copy_from_slice(name);
    buf.entries[buf.n] = Some(e);
    buf.n += 1;
    buf.prev_reclen = reclen as u32;
    buf.remaining -= reclen as u32;
    buf.pos = offset;
    true
}

/// The `d_type` for an inode mode, or `DT_UNKNOWN`
/// for a negative dentry.
fn dentry_type(inodes: &InodeTable, d: &super::dentry::Dentry) -> (u64, u8) {
    if d.d_inode == NIL {
        return (0, DT_UNKNOWN);
    }
    let Some(inode) = inodes.get(d.d_inode) else {
        return (0, DT_UNKNOWN);
    };
    let ty = match inode.i_mode & S_IFMT {
        S_IFIFO => DT_FIFO,
        S_IFCHR => DT_CHR,
        S_IFDIR => DT_DIR,
        S_IFBLK => DT_BLK,
        S_IFREG => DT_REG,
        S_IFLNK => DT_LNK,
        S_IFSOCK => DT_SOCK,
        _ => DT_UNKNOWN,
    };
    (inode.i_ino, ty)
}

/// `iterate_dir()` (fs/readdir.c:87): `-ENOTDIR`
/// without a directory inode, `MAY_READ` gate,
/// dead directory `-ENOENT`, then fill from the
/// hashed children after `f_pos`.
#[allow(clippy::too_many_arguments)] // the pinned iterate_dir context
pub fn iterate_dir(
    reg: &FileSystemRegistry,
    cred: &Cred,
    files: &FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    file: usize,
    buf: &mut GetdentsBuf,
) -> i32 {
    let Some(f) = files.get(file) else {
        return -EBADF;
    };
    let Some(dentry) = dentries.get(f.f_path.dentry) else {
        return -EBADF;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -EBADF;
    };
    if inode.i_mode & S_IFMT != S_IFDIR {
        return -ENOTDIR;
    }
    let err = inode_permission(reg, cred, inode, MAY_READ);
    if err != 0 {
        return err;
    }
    if !inode.allocated {
        return -ENOENT;
    }
    let mut next = f.f_pos as usize;
    for (handle, slot) in dentries.dentries.iter().enumerate() {
        if handle <= next {
            continue;
        }
        let Some(d) = slot.as_ref() else {
            continue;
        };
        if d.parent != f.f_path.dentry || !d.hashed {
            continue;
        }
        next = handle;
        let (ino, ty) = dentry_type(inodes, d);
        if !filldir64(buf, &d.name[..d.name_len], (handle + 1) as i64, ino, ty) {
            break;
        }
    }
    buf.pos = (next + 1) as i64;
    0
}

/// `getdents64()` (fs/readdir.c:389): `-EBADF`
/// for an unknown fd, `iterate_dir`, then patch
/// the last entry's `d_off` and advance `f_pos`.
#[allow(clippy::too_many_arguments)] // the pinned getdents64 context
pub fn do_getdents64(
    reg: &FileSystemRegistry,
    cred: &Cred,
    files: &mut FileTable,
    dentries: &DentryTable,
    inodes: &InodeTable,
    file: usize,
    count: u32,
    buf: &mut GetdentsBuf,
) -> i32 {
    if files.get(file).is_none() {
        return -EBADF;
    }
    buf.remaining = count;
    buf.pos = files.get(file).unwrap().f_pos;
    let err = iterate_dir(reg, cred, files, dentries, inodes, file, buf);
    if err < 0 {
        return err;
    }
    if buf.error != 0 {
        return buf.error;
    }
    if buf.n > 0 {
        // Patch the final `d_off` to the next cookie.
        if let Some(last) = buf.entries.get_mut(buf.n - 1) {
            if let Some(last) = last.as_mut() {
                last.d_off = buf.pos;
            }
        }
        if let Some(f) = files.get_mut(file) {
            f.f_pos = buf.pos;
        }
    }
    count as i32 - buf.remaining as i32
}
