// SPDX-License-Identifier: GPL-2.0-only
//! A `struct file` store backed by SLUB backing memory.
//!
//! The fixed `FileTable` (open.rs) keeps `File` values in a
//! 32-slot inline array. This table keeps only the handle ->
//! object-address map inline; the `File` record itself lives in a
//! [`BackedObjectPool`] slab (one 64-byte record per object, laid
//! out explicitly below). `alloc_empty_file` therefore allocates
//! real backed storage, `fput` returns the object to the freelist
//! for reuse, and allocation failure is the pool's failure — not
//! a silently-full array. The `do_open`/`vfs_open` helpers still
//! take the inline `FileTable`; this store is the migrated form
//! for the alloc/get/fget/fput surface, with the same errno
//! contract (`-ENOMEM` on exhaustion).
//!
//! Record layout (64 bytes, little-endian):
//!   0..16  f_path (mnt: u64, dentry: u64)
//!   16..24 f_pos: i64
//!   24..32 f_inode: u64
//!   32..36 f_mode: u32
//!   36..40 f_flags: u32
//!   40..44 f_op: u32
//!   44..48 ra_pages: u32
//!   48..52 count: u32
//!   52     can_poll: bool
//!   53     allocated: bool
//!   54..64 padding (zero)

use buddy::BuddyObjModel;
use slub::cache::KmemCache;
use slub::pool::{BackedObjectPool, PoolParts};
use slub::slab::SlabError;

use super::mount::Path;
use super::open::{File, FileStore, fmode_from_acc_mode};
use super::{ENOMEM, MAX_FILES};

/// The record size in backing bytes (one pool object).
pub const FILE_RECORD_LEN: usize = 64;

/// A file table whose `File` records live in SLUB backing memory —
/// the page window bytes of the pool's slab (M-B.22; B4a: the
/// `'w`/`'a` lifetimes are the table's borrow of the buddy model —
/// see [`BackedObjectPool`]).
pub struct SlabFileTable<'w, 'a: 'w> {
    /// The model borrow (the sole route to the slab records + bytes).
    model: &'w mut BuddyObjModel<'a>,
    pool: BackedObjectPool,
    /// Handle -> object address (the fd-table shape).
    slots: [Option<u64>; MAX_FILES],
}

/// The file table's owned parts after [`SlabFileTable::into_parts`]
/// (the model borrow moves in — [`Self::free_table`] returns it
/// through the pool's buddy return).
pub struct SlabFileTableParts<'w, 'a: 'w> {
    model: &'w mut BuddyObjModel<'a>,
    pool: PoolParts,
    pub slots: [Option<u64>; MAX_FILES],
}

impl<'w, 'a: 'w> SlabFileTable<'w, 'a> {
    /// Claim the backing slab for a 64-byte-stride cache and start
    /// with no open files.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        model: &'w mut BuddyObjModel<'a>,
        zonelist: &[usize],
        cache_id: u32,
        cache: &KmemCache,
        gfp: u32,
        gfp_allowed_mask: u32,
        alloc_flags: u32,
        node: i32,
    ) -> Result<Self, SlabError> {
        Ok(Self {
            pool: BackedObjectPool::new(
                &mut *model,
                zonelist,
                cache_id,
                cache,
                gfp,
                gfp_allowed_mask,
                alloc_flags,
                node,
            )?,
            model,
            slots: core::array::from_fn(|_| None),
        })
    }

    /// Split into the owned [`SlabFileTableParts`] (the model borrow
    /// moves into the parts — the buddy return runs through
    /// [`SlabFileTableParts::free_table`]).
    pub fn into_parts(self) -> SlabFileTableParts<'w, 'a> {
        SlabFileTableParts {
            model: self.model,
            pool: self.pool.into_parts(),
            slots: self.slots,
        }
    }

    /// The pool's in-use object count.
    pub fn inuse(&self) -> u32 {
        self.pool.inuse
    }

    /// `alloc_empty_file()` (fs/file_table.c): take a handle slot
    /// and a backed object, initialised with `f_mode` from `flags`.
    pub fn alloc_empty_file(&mut self, flags: u32) -> Result<usize, i32> {
        let Some(slot) = self.slots.iter().position(|s| s.is_none()) else {
            return Err(-ENOMEM);
        };
        let addr = self.pool.alloc(&mut *self.model).map_err(|_| -ENOMEM)?;
        let file = File {
            f_mode: fmode_from_acc_mode(flags),
            f_flags: flags,
            count: 1,
            allocated: true,
            ..Default::default()
        };
        if self.write_record(addr, &file).is_err() {
            // Unreachable: the record fits the 64-byte object.
            let _ = self.pool.free(&mut *self.model, addr);
            return Err(-ENOMEM);
        }
        self.slots[slot] = Some(addr);
        Ok(slot)
    }

    /// The file at `handle`, deserialised from backing.
    pub fn get(&self, handle: usize) -> Option<File> {
        let addr = match self.slots.get(handle) {
            Some(Some(a)) => *a,
            _ => return None,
        };
        self.read_record(addr).ok()
    }

    /// Mutate the file at `handle` in place (read-modify-write of
    /// its backing record). The inline `FileTable::get_mut`
    /// returns a reference; backing storage has no such borrow,
    /// so callers pass a closure.
    pub fn update(&mut self, handle: usize, mut f: impl FnMut(&mut File)) -> bool {
        let Some(addr) = self.slots.get(handle).and_then(|s| *s) else {
            return false;
        };
        let Ok(mut file) = self.read_record(addr) else {
            return false;
        };
        f(&mut file);
        self.write_record(addr, &file).is_ok()
    }

    /// `fget()`: take a reference.
    pub fn fget(&mut self, handle: usize) -> bool {
        self.update(handle, |f| f.count = f.count.saturating_add(1))
    }

    /// `fput()`: drop a reference; at zero the object returns to
    /// the freelist and the handle slot is cleared.
    pub fn fput(&mut self, handle: usize) -> bool {
        let Some(addr) = self.slots.get(handle).and_then(|s| *s) else {
            return false;
        };
        let Ok(mut file) = self.read_record(addr) else {
            return false;
        };
        if file.count == 0 {
            return false;
        }
        file.count -= 1;
        if file.count > 0 {
            return self.write_record(addr, &file).is_ok();
        }
        if self.pool.free(&mut *self.model, addr).is_err() {
            return false;
        }
        self.slots[handle] = None;
        true
    }
}

impl<'w, 'a: 'w> SlabFileTableParts<'w, 'a> {
    /// The pool's in-use object count (0 after [`Self::free_table`]).
    pub fn inuse(&self) -> u32 {
        self.pool.inuse
    }

    /// Release the backing slab to the buddy (the model borrow
    /// travelled with the parts — [`SlabFileTable::into_parts`]).
    pub fn free_table(self) -> Result<Self, SlabError> {
        let Self { model, pool, slots } = self;
        let pool = pool.free_pool(model)?;
        Ok(Self { model, pool, slots })
    }
}

impl FileStore for SlabFileTable<'_, '_> {
    fn alloc_empty_file(&mut self, flags: u32) -> Result<usize, i32> {
        SlabFileTable::alloc_empty_file(self, flags)
    }
    fn get(&self, handle: usize) -> Option<File> {
        SlabFileTable::get(self, handle)
    }
    fn update(&mut self, handle: usize, f: impl FnMut(&mut File)) -> bool {
        SlabFileTable::update(self, handle, f)
    }
    fn fget(&mut self, handle: usize) -> bool {
        SlabFileTable::fget(self, handle)
    }
    fn fput(&mut self, handle: usize) -> bool {
        SlabFileTable::fput(self, handle)
    }
}

impl SlabFileTable<'_, '_> {
    fn read_record(&self, addr: u64) -> Result<File, SlabError> {
        let mut buf = [0u8; FILE_RECORD_LEN];
        self.pool.read_object(&*self.model, addr, &mut buf)?;
        Ok(deserialize(&buf))
    }

    fn write_record(&mut self, addr: u64, file: &File) -> Result<(), SlabError> {
        self.pool
            .write_object(&mut *self.model, addr, &serialize(file))
    }
}

pub fn serialize(file: &File) -> [u8; FILE_RECORD_LEN] {
    let mut buf = [0u8; FILE_RECORD_LEN];
    buf[0..8].copy_from_slice(&(file.f_path.mnt as u64).to_le_bytes());
    buf[8..16].copy_from_slice(&(file.f_path.dentry as u64).to_le_bytes());
    buf[16..24].copy_from_slice(&file.f_pos.to_le_bytes());
    buf[24..32].copy_from_slice(&(file.f_inode as u64).to_le_bytes());
    buf[32..36].copy_from_slice(&file.f_mode.to_le_bytes());
    buf[36..40].copy_from_slice(&file.f_flags.to_le_bytes());
    buf[40..44].copy_from_slice(&file.f_op.to_le_bytes());
    buf[44..48].copy_from_slice(&file.ra_pages.to_le_bytes());
    buf[48..52].copy_from_slice(&file.count.to_le_bytes());
    buf[52] = file.can_poll as u8;
    buf[53] = file.allocated as u8;
    buf
}

pub fn deserialize(buf: &[u8; FILE_RECORD_LEN]) -> File {
    let u64_at = |o: usize| u64::from_le_bytes(buf[o..o + 8].try_into().unwrap());
    let u32_at = |o: usize| u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
    File {
        f_path: Path {
            mnt: u64_at(0) as usize,
            dentry: u64_at(8) as usize,
        },
        f_pos: i64::from_le_bytes(buf[16..24].try_into().unwrap()),
        f_inode: u64_at(24) as usize,
        f_mode: u32_at(32),
        f_flags: u32_at(36),
        f_op: u32_at(40),
        ra_pages: u32_at(44),
        count: u32_at(48),
        can_poll: buf[52] != 0,
        allocated: buf[53] != 0,
    }
}
