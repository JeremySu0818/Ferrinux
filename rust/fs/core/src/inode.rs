//! `struct inode` (fs/inode.c, include/linux/fs.h):
//! allocation, reference counting, iget/clear_inode.

use super::{
    ENOMEM, I_ALLOCATED, I_CLEAR, I_DIRTY, I_FREEING, I_NEW, MAX_INODES,
};

/// `struct inode` value model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inode {
    pub i_mode: u32,
    pub i_uid: u32,
    pub i_gid: u32,
    pub i_rdev: u64,
    pub i_size: i64,
    pub i_nlink: u32,
    pub i_ino: u64,
    pub i_generation: u32,
    /// `i_blocks` (512-byte units).
    pub i_blocks: u64,
    /// `i_atime` / `i_mtime` / `i_ctime` seconds
    /// (nanosecond parts modeled as 0).
    pub i_atime: i64,
    pub i_mtime: i64,
    pub i_ctime: i64,
    /// Symlink target (`S_IFLNK` inodes).
    pub link_target: [u8; 256],
    pub link_target_len: usize,
    pub i_state: u32,
    /// `i_flags` (`S_APPEND`, `S_IMMUTABLE`, ...).
    pub i_flags: u32,
    /// `IS_SWAPFILE` model.
    pub is_swapfile: bool,
    /// `IS_POSIXACL(inode)` model.
    pub has_posix_acl: bool,
    /// `IOP_XATTR` model: the inode's filesystem
    /// supports extended attributes.
    pub xattr_enabled: bool,
    /// Owning superblock handle.
    pub i_sb: usize,
    /// `i_op` operations index.
    pub i_op: u32,
    /// `i_fop` operations index.
    pub i_fop: u32,
    /// `i_private` tag.
    pub i_private: u64,
    /// Reference count (`i_count`).
    pub count: u32,
    /// Open-for-write holders (`get_write_access`).
    pub write_access: u32,
    /// `i_readcount` (read-only opens).
    pub readcount: u32,
    pub allocated: bool,
}

impl Default for Inode {
    fn default() -> Self {
        Inode {
            i_mode: 0,
            i_uid: 0,
            i_gid: 0,
            i_rdev: 0,
            i_size: 0,
            i_nlink: 0,
            i_ino: 0,
            i_generation: 0,
            i_blocks: 0,
            i_atime: 0,
            i_mtime: 0,
            i_ctime: 0,
            link_target: [0; 256],
            link_target_len: 0,
            i_state: 0,
            i_flags: 0,
            is_swapfile: false,
            has_posix_acl: false,
            xattr_enabled: false,
            i_sb: 0,
            i_op: 0,
            i_fop: 0,
            i_private: 0,
            count: 0,
            write_access: 0,
            readcount: 0,
            allocated: false,
        }
    }
}

impl Inode {
    pub fn is_dir(&self) -> bool {
        self.i_mode & super::S_IFMT == super::S_IFDIR
    }
    pub fn is_reg(&self) -> bool {
        self.i_mode & super::S_IFMT == super::S_IFREG
    }
    pub fn is_chrdev(&self) -> bool {
        self.i_mode & super::S_IFMT == super::S_IFCHR
    }
    pub fn is_blkdev(&self) -> bool {
        self.i_mode & super::S_IFMT == super::S_IFBLK
    }
    pub fn is_symlink(&self) -> bool {
        self.i_mode & super::S_IFMT == super::S_IFLNK
    }
    pub fn is_append(&self) -> bool {
        self.i_flags & super::S_APPEND != 0
    }
    pub fn is_immutable(&self) -> bool {
        self.i_flags & super::S_IMMUTABLE != 0
    }
    pub fn mark_dirty(&mut self) {
        self.i_state |= I_DIRTY;
    }
    pub fn is_dirty(&self) -> bool {
        self.i_state & I_DIRTY != 0
    }
}

/// The inode table (the hash/lru lists are modeled as
/// the table itself).
#[derive(Clone, Debug)]
pub struct InodeTable {
    pub inodes: [Option<Inode>; MAX_INODES],
    pub next_ino: u64,
}

impl Default for InodeTable {
    fn default() -> Self {
        InodeTable {
            inodes: core::array::from_fn(|_| None),
            next_ino: 1,
        }
    }
}

impl InodeTable {
    /// `alloc_inode()` (fs/inode.c): take a free slot,
    /// mark it `I_NEW` + allocated, count 1.
    pub fn alloc_inode(&mut self, sb: usize) -> Result<usize, i32> {
        for (i, slot) in self.inodes.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(Inode {
                    i_sb: sb,
                    i_state: I_NEW | I_ALLOCATED,
                    count: 1,
                    allocated: true,
                    ..Default::default()
                });
                return Ok(i);
            }
        }
        Err(-ENOMEM)
    }

    pub fn get(&self, handle: usize) -> Option<&Inode> {
        self.inodes.get(handle).and_then(|s| s.as_ref())
    }
    pub fn get_mut(&mut self, handle: usize) -> Option<&mut Inode> {
        self.inodes.get_mut(handle).and_then(|s| s.as_mut())
    }

    /// `ihold()` (fs/inode.c): bump the reference count.
    pub fn ihold(&mut self, handle: usize) -> bool {
        if let Some(inode) = self.get_mut(handle) {
            inode.count += 1;
            true
        } else {
            false
        }
    }

    /// `iget_locked()` (fs/inode.c): find an existing
    /// inode by number in `sb`, holding it; else
    /// allocate a new one with `i_ino` set.
    pub fn iget_locked(&mut self, sb: usize, ino: u64) -> Result<usize, i32> {
        for (i, slot) in self.inodes.iter().enumerate() {
            if let Some(inode) = slot {
                if inode.allocated && inode.i_sb == sb && inode.i_ino == ino {
                    self.ihold(i);
                    return Ok(i);
                }
            }
        }
        let handle = self.alloc_inode(sb)?;
        self.inodes[handle].as_mut().unwrap().i_ino = ino;
        Ok(handle)
    }

    /// `iput()` (fs/inode.c): drop a reference; at zero
    /// run `clear_inode` (I_CLEAR, count stays, slot
    /// freed when not dirty — the dirty path is a
    /// recorded writeback seam).
    pub fn iput(&mut self, handle: usize) -> bool {
        let Some(inode) = self.get_mut(handle) else {
            return false;
        };
        if inode.count == 0 {
            return false;
        }
        inode.count -= 1;
        if inode.count != 0 {
            return true;
        }
        if inode.i_state & I_DIRTY == 0 {
            self.inodes[handle] = None;
        } else {
            inode.i_state |= I_CLEAR | I_FREEING;
            self.inodes[handle] = None;
        }
        true
    }

    /// `new_inode()` (fs/inode.c): allocate with a
    /// fresh `i_ino` from the sb counter.
    pub fn new_inode(&mut self, sb: usize) -> Result<usize, i32> {
        let handle = self.alloc_inode(sb)?;
        let ino = self.next_ino;
        self.next_ino += 1;
        self.inodes[handle].as_mut().unwrap().i_ino = ino;
        Ok(handle)
    }

    /// `clear_inode()` (fs/inode.c): mark the inode
    /// clean and freeable.
    pub fn clear_inode(&mut self, handle: usize) {
        if let Some(inode) = self.get_mut(handle) {
            inode.i_state |= I_CLEAR | I_FREEING;
            inode.i_state &= !I_DIRTY;
        }
    }

    /// `inode_inc_iversion` / generation bump helper:
    /// `i_generation` increments on metadata change.
    pub fn bump_generation(&mut self, handle: usize) {
        if let Some(inode) = self.get_mut(handle) {
            inode.i_generation = inode.i_generation.wrapping_add(1);
        }
    }

    pub fn allocated_count(&self) -> usize {
        self.inodes.iter().filter(|s| s.is_some()).count()
    }
}

/// `init_special_inode()` (fs/inode.c): set mode, rdev
/// and the generic file operations for a device inode.
pub fn init_special_inode(inode: &mut Inode, mode: u32, rdev: u64) {
    inode.i_mode = mode;
    inode.i_rdev = rdev;
}
