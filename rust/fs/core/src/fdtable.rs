//! `struct files_struct` fd table model
//! (fs/file.c): fd entries point at
//! `struct file` handles and carry the
//! per-fd `FD_CLOEXEC` flag. `RLIMIT_NOFILE`
//! is the table's `nofile` bound.

use super::{EINVAL, EMFILE, MAX_FDS, NIL};

/// `struct fd` value model: the file handle and
/// the close-on-exec flag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FdEntry {
    pub file: usize,
    pub cloexec: bool,
    pub allocated: bool,
}

/// The process fd table.
#[derive(Clone, Debug)]
pub struct FdTable {
    pub fds: [Option<FdEntry>; MAX_FDS],
    /// `RLIMIT_NOFILE` bound for `alloc_fd`.
    pub nofile: u32,
}

impl Default for FdTable {
    fn default() -> Self {
        FdTable {
            fds: core::array::from_fn(|_| None),
            nofile: MAX_FDS as u32,
        }
    }
}

impl FdTable {
    pub fn get(&self, fd: usize) -> Option<&FdEntry> {
        self.fds.get(fd).and_then(|s| s.as_ref())
    }

    pub fn get_mut(&mut self, fd: usize) -> Option<&mut FdEntry> {
        self.fds.get_mut(fd).and_then(|s| s.as_mut())
    }

    /// Borrow the installed handle under exclusive table ownership.
    /// Ordinary fdget excludes path-only files. Raw lookup (dup) does not.
    pub(crate) fn fdget(&self, files: &super::open::FileTable, fd: usize) -> Option<usize> {
        let entry = self.get(fd)?;
        let file = files.get(entry.file)?;
        (entry.allocated && file.f_mode & super::FMODE_PATH == 0).then_some(entry.file)
    }

    /// `alloc_fd()` (fs/file.c): the lowest
    /// free fd at or above `from`, reserved
    /// immediately (a `file == NIL` placeholder, as
    /// upstream leaves `fd[fd] == NULL` until
    /// `fd_install`). `from >= nofile` is
    /// `-EMFILE`, a full table is `-EMFILE`.
    pub fn alloc_fd(&mut self, from: u32) -> Result<usize, i32> {
        for i in from as usize..self.fds.len().min(self.nofile as usize) {
            if self.fds[i].is_none() {
                self.fds[i] = Some(FdEntry {
                    file: NIL,
                    cloexec: false,
                    allocated: true,
                });
                return Ok(i);
            }
        }
        Err(-EMFILE)
    }

    /// Whether `fd` holds an installed file (as
    /// opposed to a reserved placeholder).
    pub fn is_installed(&self, fd: usize) -> bool {
        self.get(fd).is_some_and(|e| e.file != NIL)
    }

    /// Install `file` at `fd` (the `fd_install`
    /// half of `f_dupfd`): fills a reserved slot
    /// or a free one; an installed fd is `-EMFILE`.
    pub fn install(&mut self, fd: usize, file: usize, cloexec: bool) -> Result<usize, i32> {
        if fd >= self.fds.len() {
            return Err(-EINVAL);
        }
        if self.is_installed(fd) {
            return Err(-EMFILE);
        }
        self.fds[fd] = Some(FdEntry {
            file,
            cloexec,
            allocated: true,
        });
        Ok(fd)
    }

    /// Install `file` at `fd`, replacing any
    /// previous entry (the `do_dup2` /
    /// `fd_install` overwrite half; the replaced
    /// file's `filp_close` refcount drop is a
    /// recorded absence).
    pub fn install_replace(&mut self, fd: usize, file: usize, cloexec: bool) -> Result<usize, i32> {
        if fd >= self.fds.len() {
            return Err(-EINVAL);
        }
        self.fds[fd] = Some(FdEntry {
            file,
            cloexec,
            allocated: true,
        });
        Ok(fd)
    }

    /// `get_close_on_exec()` (fs/file.c).
    pub fn close_on_exec(&self, fd: usize) -> bool {
        self.get(fd).is_some_and(|e| e.cloexec)
    }

    /// `set_close_on_exec()` (fs/file.c).
    pub fn set_close_on_exec(&mut self, fd: usize, cloexec: bool) -> bool {
        match self.get_mut(fd) {
            Some(e) => {
                e.cloexec = cloexec;
                true
            }
            None => false,
        }
    }
}
