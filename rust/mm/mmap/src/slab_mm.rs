// SPDX-License-Identifier: GPL-2.0-only
//! A VMA store backed by SLUB backing memory.
//!
//! `MmStruct` keeps `VmArea` values in a 64-slot inline array. This
//! store keeps only the sorted slot -> object-address map inline;
//! the `VmArea` record itself lives in a [`BackedObjectPool`] slab
//! (48-byte record in a 64-byte object). Insertion maintains
//! `vm_start` order (the `mm->mmap` list order), overlap is
//! rejected, exhaustion is `-ENOMEM`, and `unmap` returns the
//! object to the freelist for reuse. The `do_mmap` validation legs
//! still operate on `MmStruct`; this is the backed-store form of
//! the VMA array.
//!
//! Record layout (48 bytes, little-endian):
//!   0..8   vm_start: u64
//!   8..16  vm_end: u64
//!   16..24 vm_flags: u64
//!   24..32 vm_pgoff: u64
//!   32..40 vm_file: u64
//!   40     allocated: bool

use buddy::BuddyObjModel;
use slub::cache::KmemCache;
use slub::pool::{BackedObjectPool, PoolParts};
use slub::slab::SlabError;

use super::{MAX_VMAS, VM_SPECIAL, VmArea, VmaStore};

/// The record size in backing bytes (one pool object).
pub const VMA_RECORD_LEN: usize = 64;

/// A sorted VMA store whose records live in SLUB backing memory —
/// the page window bytes of the pool's slab (M-B.22; B4a: the
/// `'w`/`'a` lifetimes are the store's borrow of the buddy model —
/// the record model makes memmap and window one object, so the store
/// holds the model for its lifetime and passes it to the pool per
/// operation, see [`BackedObjectPool`]).
pub struct SlabMmStruct<'w, 'a: 'w> {
    /// The model borrow (the sole route to the slab records + bytes).
    model: &'w mut BuddyObjModel<'a>,
    pool: BackedObjectPool,
    /// Sorted by `vm_start`; `None` entries only trail the live prefix.
    slots: [Option<u64>; MAX_VMAS],
    pub task_size: u64,
    pub locked_vm: u64,
    pub mmap_base: u64,
    pub brk: u64,
    pub start_brk: u64,
}

/// The store's owned parts after [`SlabMmStruct::into_parts`] (the
/// model borrow moves in — [`Self::free_mm`] returns it through the
/// pool's buddy return).
pub struct SlabMmStructParts<'w, 'a: 'w> {
    model: &'w mut BuddyObjModel<'a>,
    pool: PoolParts,
    pub slots: [Option<u64>; MAX_VMAS],
    pub task_size: u64,
    pub locked_vm: u64,
    pub mmap_base: u64,
    pub brk: u64,
    pub start_brk: u64,
}

impl<'w, 'a: 'w> SlabMmStruct<'w, 'a> {
    /// Claim the backing slab for a 64-byte-stride cache.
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
            // The MmStruct::default values.
            task_size: 0x0000_8000_0000_0000,
            locked_vm: 0,
            mmap_base: 0x0000_7fff_ffff_0000,
            brk: 0,
            start_brk: 0,
        })
    }

    /// Split into the owned [`SlabMmStructParts`] (the model borrow
    /// moves into the parts — the pool rule: the buddy return runs
    /// through [`SlabMmStructParts::free_mm`]).
    pub fn into_parts(self) -> SlabMmStructParts<'w, 'a> {
        SlabMmStructParts {
            model: self.model,
            pool: self.pool.into_parts(),
            slots: self.slots,
            task_size: self.task_size,
            locked_vm: self.locked_vm,
            mmap_base: self.mmap_base,
            brk: self.brk,
            start_brk: self.start_brk,
        }
    }

    /// `mm->map_count`.
    pub fn map_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    /// The record at `slot`, deserialised from backing.
    pub fn get(&self, slot: usize) -> Option<VmArea> {
        let addr = match self.slots.get(slot) {
            Some(Some(a)) => *a,
            _ => return None,
        };
        self.read_record(addr).ok()
    }

    /// Mutate the record at `slot` in place (read-modify-write).
    pub fn update(&mut self, slot: usize, mut f: impl FnMut(&mut VmArea)) -> bool {
        let Some(addr) = self.slots.get(slot).and_then(|s| *s) else {
            return false;
        };
        let Ok(mut vma) = self.read_record(addr) else {
            return false;
        };
        f(&mut vma);
        self.write_record(addr, &vma).is_ok()
    }

    /// Insert `vma` in `vm_start` order. `-EINVAL` for an empty
    /// range, `-EEXIST` for overlap with a live VMA, `-ENOMEM`
    /// when the slot map or the pool is exhausted. On failure no
    /// state changes.
    pub fn insert(&mut self, vma: VmArea) -> Result<usize, i32> {
        if vma.vm_start >= vma.vm_end {
            return Err(-22); // -EINVAL
        }
        let mut pos = self.map_count();
        for (i, slot) in self.slots.iter().enumerate() {
            let Some(addr) = slot else { continue };
            let Ok(other) = self.read_record(*addr) else {
                return Err(-12); // -ENOMEM (unreachable: live slot)
            };
            if vma.vm_start < other.vm_end && other.vm_start < vma.vm_end {
                return Err(-17); // -EEXIST (overlap)
            }
            if other.vm_start > vma.vm_start {
                pos = i;
                break;
            }
        }
        if pos >= MAX_VMAS {
            return Err(-12); // -ENOMEM
        }
        let addr = self.pool.alloc(&mut *self.model).map_err(|_| -12)?;
        if self.write_record(addr, &vma).is_err() {
            let _ = self.pool.free(&mut *self.model, addr);
            return Err(-12);
        }
        // Shift the sorted tail right and place the address.
        for j in (pos + 1..=self.map_count()).rev() {
            self.slots[j] = self.slots[j - 1];
        }
        self.slots[pos] = Some(addr);
        Ok(pos)
    }

    /// `find_vma()`: the first VMA with `vm_end > addr`.
    pub fn find_vma(&self, addr: u64) -> Option<VmArea> {
        for slot in self.slots.iter().flatten() {
            if let Ok(vma) = self.read_record(*slot) {
                if vma.vm_end > addr {
                    return Some(vma);
                }
            }
        }
        None
    }

    /// `find_vma_intersection()`: the slot of the first VMA
    /// overlapping `[start, end)`.
    pub fn find_vma_intersection(&self, start: u64, end: u64) -> Option<usize> {
        self.slots.iter().enumerate().find_map(|(i, slot)| {
            let addr = (*slot)?;
            let vma = self.read_record(addr).ok()?;
            (vma.vm_start < end && start < vma.vm_end).then_some(i)
        })
    }

    /// Remove the VMA at `slot` and return its object to the
    /// freelist (recyclable by the next `insert`).
    pub fn unmap(&mut self, slot: usize) -> bool {
        let Some(addr) = self.slots.get(slot).and_then(|s| *s) else {
            return false;
        };
        if self.pool.free(&mut *self.model, addr).is_err() {
            return false;
        }
        for j in slot..self.map_count() - 1 {
            self.slots[j] = self.slots[j + 1];
        }
        self.slots[self.map_count() - 1] = None;
        true
    }

    /// Replace the record at slot `idx` (the `VmaStore` write).
    pub fn set(&mut self, idx: usize, vma: VmArea) -> bool {
        match self.slots.get(idx).copied().flatten() {
            Some(addr) => self.write_record(addr, &vma).is_ok(),
            None => false,
        }
    }

    /// Remove the slot at `idx`, freeing its backing object.
    pub fn remove_at(&mut self, idx: usize) -> bool {
        self.unmap(idx)
    }

    /// Split the VMA at slot `idx` at `addr`: trim the left
    /// record and insert the right clone (the sorted `insert`
    /// places it at `idx + 1`).
    pub fn split_vma(&mut self, idx: usize, addr: u64) -> Result<usize, i32> {
        let Some(v) = self.get(idx) else {
            return Err(-22);
        };
        if addr <= v.vm_start || addr >= v.vm_end {
            return Err(-22);
        }
        if self.map_count() >= MAX_VMAS {
            return Err(-12);
        }
        let mut right = v;
        right.vm_start = addr;
        right.vm_pgoff += (addr - v.vm_start) >> 12;
        self.set(idx, VmArea { vm_end: addr, ..v });
        self.insert(right)
    }

    fn read_record(&self, addr: u64) -> Result<VmArea, SlabError> {
        let mut buf = [0u8; VMA_RECORD_LEN];
        self.pool.read_object(&*self.model, addr, &mut buf)?;
        Ok(deserialize(&buf))
    }

    fn write_record(&mut self, addr: u64, vma: &VmArea) -> Result<(), SlabError> {
        self.pool
            .write_object(&mut *self.model, addr, &serialize(vma))
    }
}

pub fn serialize(vma: &VmArea) -> [u8; VMA_RECORD_LEN] {
    let mut buf = [0u8; VMA_RECORD_LEN];
    buf[0..8].copy_from_slice(&vma.vm_start.to_le_bytes());
    buf[8..16].copy_from_slice(&vma.vm_end.to_le_bytes());
    buf[16..24].copy_from_slice(&vma.vm_flags.to_le_bytes());
    buf[24..32].copy_from_slice(&vma.vm_pgoff.to_le_bytes());
    buf[32..40].copy_from_slice(&(vma.vm_file as u64).to_le_bytes());
    buf[40] = vma.allocated as u8;
    buf
}

pub fn deserialize(buf: &[u8; VMA_RECORD_LEN]) -> VmArea {
    let u64_at = |o: usize| u64::from_le_bytes(buf[o..o + 8].try_into().unwrap());
    VmArea {
        vm_start: u64_at(0),
        vm_end: u64_at(8),
        vm_flags: u64_at(16),
        vm_pgoff: u64_at(24),
        vm_file: u64_at(32) as usize,
        allocated: buf[40] != 0,
    }
}

impl<'w, 'a: 'w> SlabMmStructParts<'w, 'a> {
    /// Release the backing slab to the buddy (the model borrow
    /// travelled with the parts — [`SlabMmStruct::into_parts`]).
    pub fn free_mm(self) -> Result<Self, SlabError> {
        let Self {
            model,
            pool,
            slots,
            task_size,
            locked_vm,
            mmap_base,
            brk,
            start_brk,
        } = self;
        let pool = pool.free_pool(model)?;
        Ok(Self {
            model,
            pool,
            slots,
            task_size,
            locked_vm,
            mmap_base,
            brk,
            start_brk,
        })
    }
}

impl VmaStore for SlabMmStruct<'_, '_> {
    fn map_count(&self) -> usize {
        SlabMmStruct::map_count(self)
    }
    fn task_size(&self) -> u64 {
        self.task_size
    }
    fn mmap_base(&self) -> u64 {
        self.mmap_base
    }
    fn add_locked_vm(&mut self, delta: i64) {
        if delta >= 0 {
            self.locked_vm = self.locked_vm.saturating_add(delta as u64);
        } else {
            self.locked_vm = self.locked_vm.saturating_sub((-delta) as u64);
        }
    }
    fn find_vma(&self, addr: u64) -> Option<VmArea> {
        SlabMmStruct::find_vma(self, addr)
    }
    fn get(&self, idx: usize) -> Option<VmArea> {
        SlabMmStruct::get(self, idx)
    }
    fn set(&mut self, idx: usize, vma: VmArea) -> bool {
        SlabMmStruct::set(self, idx, vma)
    }
    fn remove_at(&mut self, idx: usize) -> bool {
        SlabMmStruct::remove_at(self, idx)
    }
    fn split_vma(&mut self, idx: usize, addr: u64) -> Result<usize, i32> {
        SlabMmStruct::split_vma(self, idx, addr)
    }
    fn brk(&self) -> u64 {
        self.brk
    }
    fn set_brk(&mut self, brk: u64) {
        self.brk = brk;
    }
    fn start_brk(&self) -> u64 {
        self.start_brk
    }
    fn locked_vm(&self) -> u64 {
        self.locked_vm
    }
    fn find_vma_intersection(&self, start: u64, end: u64) -> Option<usize> {
        SlabMmStruct::find_vma_intersection(self, start, end)
    }
    fn for_each_vma(&self, f: &mut dyn FnMut(&VmArea)) {
        for slot in self.slots.iter().flatten() {
            if let Ok(vma) = self.read_record(*slot) {
                f(&vma);
            }
        }
    }
    fn insert_region(
        &mut self,
        start: u64,
        end: u64,
        flags: u64,
        pgoff: u64,
        file: usize,
    ) -> Result<u64, i32> {
        // Prev merge: the last VMA ending at or before `start`.
        let mut prev: Option<(usize, VmArea)> = None;
        for i in 0..self.map_count() {
            match self.get(i) {
                Some(v) if v.vm_end <= start => prev = Some((i, v)),
                _ => break,
            }
        }
        if let Some((pi, prev)) = prev {
            if prev.vm_end == start
                && prev.vm_flags == flags
                && prev.vm_file == file
                && prev.vm_flags & VM_SPECIAL == 0
                && prev.vm_pgoff + ((prev.vm_end - prev.vm_start) >> 12) == pgoff
            {
                self.update(pi, |v| v.vm_end = end);
                // Next merge: extend into an adjacent following VMA.
                if let Some(next) = self.get(pi + 1) {
                    if next.vm_start == end
                        && next.vm_flags == flags
                        && next.vm_file == file
                        && next.vm_flags & VM_SPECIAL == 0
                        && next.vm_pgoff == pgoff + ((end - start) >> 12)
                    {
                        self.update(pi, |v| v.vm_end = next.vm_end);
                        self.unmap(pi + 1);
                    }
                }
                return Ok(start);
            }
        }
        // Next-only merge (top-down placements insert below a VMA).
        if let Some(ni) =
            (0..self.map_count()).find(|&i| self.get(i).is_some_and(|v| v.vm_start == end))
        {
            let next = self.get(ni).expect("next slot");
            if next.vm_flags == flags
                && next.vm_file == file
                && next.vm_flags & VM_SPECIAL == 0
                && next.vm_pgoff == pgoff + ((end - start) >> 12)
            {
                self.update(ni, |v| {
                    v.vm_start = start;
                    v.vm_pgoff = pgoff;
                });
                return Ok(start);
            }
        }
        self.insert(VmArea {
            vm_start: start,
            vm_end: end,
            vm_flags: flags,
            vm_pgoff: pgoff,
            vm_file: file,
            allocated: true,
        })?;
        Ok(start)
    }
    fn replace_all(&mut self, vmas: &[VmArea]) -> Result<(), i32> {
        if vmas.len() > MAX_VMAS {
            return Err(-12);
        }
        // Reuse existing slot addresses in order (a split needs at
        // most one fresh object, available when map_count < MAX);
        // free only the surplus old addresses after the swap.
        let old = core::mem::replace(&mut self.slots, core::array::from_fn(|_| None));
        let mut new_slots = [None; MAX_VMAS];
        for (i, vma) in vmas.iter().enumerate() {
            match old.get(i).copied().flatten() {
                Some(addr) => {
                    self.write_record(addr, vma).map_err(|_| -12)?;
                    new_slots[i] = Some(addr);
                }
                None => {
                    let addr = self.pool.alloc(&mut *self.model).map_err(|_| -12)?;
                    self.write_record(addr, vma).map_err(|_| -12)?;
                    new_slots[i] = Some(addr);
                }
            }
        }
        self.slots = new_slots;
        for addr in old.iter().skip(vmas.len()).flatten() {
            let _ = self.pool.free(&mut *self.model, *addr);
        }
        Ok(())
    }
}
