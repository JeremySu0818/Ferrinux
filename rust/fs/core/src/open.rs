//! `struct file` + the open path (fs/open.c, fs/namei.c):
//! `alloc_empty_file`, `do_open` (the last step),
//! `vfs_open` / `do_dentry_open`.

use super::dentry::DentryTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::{EEXIST, EFTYPE, EINVAL, EISDIR, ENOENT, ENOMEM, FMODE_CREATED, FMODE_OPENED};

/// `O_*` flags (uapi/asm-generic/fcntl.h).
pub const O_ACCMODE: u32 = 3;
pub const O_RDONLY: u32 = 0;
pub const O_WRONLY: u32 = 1 << 0;
pub const O_RDWR: u32 = 1 << 1;
pub const O_CREAT: u32 = 1 << 6;
pub const O_EXCL: u32 = 1 << 7;
pub const O_NOCTTY: u32 = 1 << 8;
pub const O_TRUNC: u32 = 1 << 9;
pub const O_DIRECT: u32 = 1 << 14;
pub const O_PATH: u32 = 1 << 21;
/// `__O_TMPFILE` (uapi/asm-generic/fcntl.h).
pub const __O_TMPFILE: u32 = 1 << 22;
pub const O_APPEND: u32 = 1 << 10;
pub const O_NONBLOCK: u32 = 1 << 11;
pub const O_NOATIME: u32 = 1 << 18;
pub const __O_REGULAR: u32 = 1 << 30;

/// `struct file` value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct File {
    pub f_path: Path,
    pub f_mode: u32,
    pub f_flags: u32,
    pub f_pos: i64,
    pub f_inode: usize,
    /// `f_op` operations index.
    pub f_op: u32,
    /// `file_can_poll()`: the `f_op` has a `->poll`.
    pub can_poll: bool,
    /// `f_ra.ra_pages` (readahead window).
    pub ra_pages: u32,
    pub count: u32,
    pub allocated: bool,
}

/// The file table.
#[derive(Clone, Debug)]
pub struct FileTable {
    pub files: [Option<File>; 32],
}

impl Default for FileTable {
    fn default() -> Self {
        FileTable {
            files: core::array::from_fn(|_| None),
        }
    }
}

impl FileTable {
    /// `alloc_empty_file()` (fs/file_table.c): allocate
    /// with `f_mode` from `flags` (O_ACCMODE → READ/WRITE).
    pub fn alloc_empty_file(&mut self, flags: u32) -> Result<usize, i32> {
        for (i, slot) in self.files.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(File {
                    f_mode: fmode_from_acc_mode(flags),
                    f_flags: flags,
                    count: 1,
                    allocated: true,
                    ..Default::default()
                });
                return Ok(i);
            }
        }
        Err(-ENOMEM)
    }

    pub fn get(&self, handle: usize) -> Option<&File> {
        self.files.get(handle).and_then(|s| s.as_ref())
    }
    pub fn get_mut(&mut self, handle: usize) -> Option<&mut File> {
        self.files.get_mut(handle).and_then(|s| s.as_mut())
    }
    /// Mutate the file at `handle` in place (the trait form
    /// of `get_mut` for stores whose records live elsewhere).
    pub fn update(&mut self, handle: usize, mut f: impl FnMut(&mut File)) -> bool {
        match self.get_mut(handle) {
            Some(file) => {
                f(file);
                true
            }
            None => false,
        }
    }

    /// `fget()` (fs/file_table.c): take a reference.
    pub fn fget(&mut self, handle: usize) -> bool {
        if let Some(f) = self.get_mut(handle) {
            f.count += 1;
            true
        } else {
            false
        }
    }

    /// `fput()` (fs/file_table.c): drop a reference;
    /// at zero free the file.
    pub fn fput(&mut self, handle: usize) -> bool {
        let Some(f) = self.get_mut(handle) else {
            return false;
        };
        if f.count == 0 {
            return false;
        }
        f.count -= 1;
        if f.count == 0 {
            self.files[handle] = None;
        }
        true
    }
}

/// The file-store surface `do_open`/`vfs_open`/`dentry_open`
/// operate on. `FileTable` keeps records inline; `SlabFileTable`
/// keeps them in SLUB backing behind a handle -> address map.
/// Both preserve the same alloc/get/fget/fput errno contract
/// (`-ENOMEM` on exhaustion, count-to-zero release).
pub trait FileStore {
    fn alloc_empty_file(&mut self, flags: u32) -> Result<usize, i32>;
    fn get(&self, handle: usize) -> Option<File>;
    fn update(&mut self, handle: usize, f: impl FnMut(&mut File)) -> bool;
    fn fget(&mut self, handle: usize) -> bool;
    fn fput(&mut self, handle: usize) -> bool;
}

impl FileStore for FileTable {
    fn alloc_empty_file(&mut self, flags: u32) -> Result<usize, i32> {
        FileTable::alloc_empty_file(self, flags)
    }
    fn get(&self, handle: usize) -> Option<File> {
        FileTable::get(self, handle).copied()
    }
    fn update(&mut self, handle: usize, f: impl FnMut(&mut File)) -> bool {
        FileTable::update(self, handle, f)
    }
    fn fget(&mut self, handle: usize) -> bool {
        FileTable::fget(self, handle)
    }
    fn fput(&mut self, handle: usize) -> bool {
        FileTable::fput(self, handle)
    }
}

/// Callback bundle for `do_open`.
pub struct OpenOps<'a> {
    pub complete_walk: &'a mut dyn FnMut() -> i32,
    pub may_open: &'a mut dyn FnMut(u32) -> i32,
    pub open_file: &'a mut dyn FnMut() -> i32,
    /// `security_file_post_open(file, op->acc_mode)`:
    /// receives the *original* `acc_mode`, before the
    /// `FMODE_CREATED` zeroing.
    pub post_open: &'a mut dyn FnMut(u32) -> i32,
    pub truncate: &'a mut dyn FnMut() -> i32,
}

/// `do_open()` (fs/namei.c:4788): the last step of
/// open(). `ops.complete_walk` models the path
/// resolution; `ops.may_open` models permission
/// checks (receives `acc_mode`); `ops.open_file`
/// models `vfs_open`'s `do_dentry_open`;
/// `ops.post_open` models `security_file_post_open`
/// (after `vfs_open` success, before truncate);
/// `ops.truncate` models `handle_truncate`.
#[allow(clippy::too_many_arguments)] // the pinned do_open context
pub fn do_open<S: FileStore>(
    files: &mut S,
    dentries: &DentryTable,
    inodes: &InodeTable,
    file: usize,
    path: Path,
    open_flag: u32,
    acc_mode: u32,
    ops: &mut OpenOps<'_>,
) -> i32 {
    let Some(f) = files.get(file) else {
        return -ENOENT;
    };
    let f_mode = f.f_mode;
    // Re-opening an already-open file: -EINVAL.
    if f_mode & FMODE_OPENED != 0 {
        return -EINVAL;
    }
    let mut open_flag = open_flag;
    if f_mode & (FMODE_OPENED | FMODE_CREATED) == 0 {
        let werr = (ops.complete_walk)();
        if werr != 0 {
            return werr;
        }
    }
    let Some(dentry) = dentries.get(path.dentry) else {
        return -ENOENT;
    };
    let Some(inode) = inodes.get(dentry.d_inode) else {
        return -ENOENT;
    };
    if open_flag & O_CREAT != 0 {
        if open_flag & O_EXCL != 0 && f_mode & FMODE_CREATED == 0 {
            return -EEXIST;
        }
        if inode.is_dir() {
            return -EISDIR;
        }
    }
    if open_flag & __O_REGULAR != 0 && !inode.is_reg() {
        return -EFTYPE;
    }
    let mut do_truncate = false;
    // Upstream passes `op->acc_mode` (the original) to
    // `security_file_post_open`, not the `FMODE_CREATED`
    // zeroed local.
    let orig_acc_mode = acc_mode;
    let mut acc_mode = acc_mode;
    if f_mode & FMODE_CREATED != 0 {
        open_flag &= !O_TRUNC;
        acc_mode = 0;
    } else if inode.is_reg() && open_flag & O_TRUNC != 0 {
        do_truncate = true;
    }
    let mut error = (ops.may_open)(acc_mode);
    if error == 0 && f_mode & FMODE_OPENED == 0 {
        // `vfs_open` binds the resolved path before
        // `do_dentry_open`.
        files.update(file, |f| f.f_path = path);
        error = (ops.open_file)();
        if error == 0 {
            // `do_dentry_open` sets FMODE_OPENED on success.
            files.update(file, |f| f.f_mode |= FMODE_OPENED);
        }
    }
    if error == 0 {
        // `security_file_post_open`: only after `vfs_open`
        // success; a denial skips the truncate below.
        error = (ops.post_open)(orig_acc_mode);
    }
    if error == 0 && do_truncate {
        error = (ops.truncate)();
    }
    if error > 0 {
        error = -EINVAL;
    }
    let _ = open_flag;
    error
}

/// `do_open` LOOKUP_DIRECTORY guard: a directory-only
/// open requires a directory inode.
pub fn lookup_directory_check(inode: &super::inode::Inode) -> i32 {
    if inode.is_dir() {
        0
    } else {
        -20 // -ENOTDIR
    }
}

/// `vfs_open()` (fs/open.c:1096): set `f_path` and run
/// `do_dentry_open`; on success mark `FMODE_OPENED`.
pub fn vfs_open<S: FileStore>(
    files: &mut S,
    file: usize,
    path: Path,
    do_dentry_open: impl FnOnce() -> i32,
) -> i32 {
    if files.get(file).is_none() {
        return -ENOENT;
    }
    files.update(file, |f| f.f_path = path);
    let ret = do_dentry_open();
    if ret == 0 {
        files.update(file, |f| f.f_mode |= FMODE_OPENED);
    }
    ret
}

/// `dentry_open()` (fs/open.c:1114): allocate + open,
/// freeing the file on error.
pub fn dentry_open<S: FileStore>(
    files: &mut S,
    path: Path,
    flags: u32,
    do_dentry_open: impl FnOnce() -> i32,
) -> Result<usize, i32> {
    let handle = files.alloc_empty_file(flags)?;
    let ret = vfs_open(files, handle, path, do_dentry_open);
    if ret != 0 {
        files.fput(handle);
        return Err(ret);
    }
    Ok(handle)
}

/// `alloc_empty_file` mode derivation (fs/file_table.c):
/// O_ACCMODE 0 → READ, 1 → WRITE, 2 → READ|WRITE, 3 → neither.
pub fn fmode_from_acc_mode(acc: u32) -> u32 {
    acc.wrapping_add(1) & O_ACCMODE
}
