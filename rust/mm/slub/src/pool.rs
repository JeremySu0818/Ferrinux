// SPDX-License-Identifier: GPL-2.0-only
//! A backed object pool: one slab, claimed through `allocate_slab`
//! with its bytes in the buddy model's page window (M-B.22 — the
//! slab's bytes ARE its page block, slub.c:3495), with its freelist
//! chain stored in object memory at `s->offset`.
//!
//! This is the allocator service that bounded fixed stores migrate
//! onto. It models the sleeping slow path only (`___slab_alloc` with
//! `allow_spin`): the buddy allocation and the freelist head pop may
//! block, so IRQ/NOLOCK contexts must use the sheaf fast paths
//! (`alloc_from_pcs`/`free_to_pcs`), never this pool. All operations
//! take `&mut self` AND the model — the exclusive borrows are the
//! model's exclusion guarantee (see
//! `docs/inventory/slub-locking-audit.md`); there is no SMP, IRQ or
//! RCU claim. B4a: the slab metadata lives in the buddy memmap
//! record ([`crate::slabmem`]) — the pool owns NO side table and
//! holds NO window borrow; the model (memmap + window as one object)
//! is the sole byte route, and passing it `&mut` per operation is
//! the type-system exclusion (the pre-B4a design held the window
//! piece out of the model for the pool's lifetime — the record model
//! makes the memmap inseparable from the window, so the exclusion
//! moved to the whole model).
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`):
//! `allocate_slab`/`build_slab_freelist` (mm/slub.c), `get_from_partial`'s
//! head pop and `__slab_free`'s head push.

use buddy::BuddyObjModel;

use crate::cache::KmemCache;
use crate::slab::{
    allocate_slab, build_slab_freelist, free_slab, object_address, object_index, SlabError,
    SlabObjIter, SlabVmstat,
};

/// One slab of backed objects with a freelist in object memory. The
/// pool mirrors the freelist head/inuse counters (the flow's working
/// set); the authoritative record state lives in the memmap
/// ( [`crate::slabmem`] accessors take the model per call).
#[derive(Debug)]
pub struct BackedObjectPool {
    pub vmstat: SlabVmstat,
    pub cache_id: u32,
    pub cache: KmemCache,
    pub base_pfn: u64,
    /// Freelist head as an object index (-1 = empty).
    pub free_head: i32,
    pub inuse: u32,
}

/// The pool's owned state (post [`PoolParts::free_pool`]: a released
/// pool — base_pfn 0, empty freelist).
#[derive(Debug)]
pub struct PoolParts {
    pub vmstat: SlabVmstat,
    pub cache_id: u32,
    pub cache: KmemCache,
    pub base_pfn: u64,
    /// Freelist head as an object index (-1 = empty).
    pub free_head: i32,
    pub inuse: u32,
}

impl BackedObjectPool {
    /// Claim a slab for `cache` and build its freelist for all
    /// objects (the `new_slab` + `build_slab_freelist` pair). Fails
    /// loud (no partial state) when the buddy is exhausted or the
    /// geometry cannot be backed.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        model: &mut BuddyObjModel<'_>,
        zonelist: &[usize],
        cache_id: u32,
        cache: &KmemCache,
        gfp: u32,
        gfp_allowed_mask: u32,
        alloc_flags: u32,
        node: i32,
    ) -> Result<Self, SlabError> {
        let mut vmstat = SlabVmstat::default();
        let alloc = allocate_slab(
            model,
            &mut vmstat,
            cache_id,
            cache,
            gfp,
            gfp_allowed_mask,
            alloc_flags,
            node,
            zonelist,
        )?
        .ok_or(SlabError::SlabAllocationFailed)?;
        // Build the freelist for every object (inuse = 0), as
        // alloc_from_new_slab does after its take loop.
        let mut iter = SlabObjIter::new();
        build_slab_freelist(
            model,
            alloc.base_pfn,
            &mut iter,
            0,
            cache.size,
            cache.offset,
            None,
        )?;
        let free_head = if alloc.objects > 0 { 0 } else { -1 };
        Ok(Self {
            vmstat,
            cache_id,
            cache: *cache,
            base_pfn: alloc.base_pfn,
            free_head,
            inuse: 0,
        })
    }

    /// Split into owned [`PoolParts`] (the buddy return then takes
    /// the model again through [`PoolParts::free_pool`]).
    pub fn into_parts(self) -> PoolParts {
        PoolParts {
            vmstat: self.vmstat,
            cache_id: self.cache_id,
            cache: self.cache,
            base_pfn: self.base_pfn,
            free_head: self.free_head,
            inuse: self.inuse,
        }
    }

    /// The slab's object count (the memmap record; 0 once the slab
    /// is released — the record's tag dropped).
    pub fn objects(&self, model: &BuddyObjModel<'_>) -> u32 {
        crate::slabmem::objects(model, self.base_pfn).unwrap_or(0)
    }

    /// The number of free objects.
    pub fn free_count(&self, model: &BuddyObjModel<'_>) -> u32 {
        self.objects(model).saturating_sub(self.inuse)
    }

    /// Whether `addr` is an object of this pool.
    pub fn contains(&self, addr: u64) -> bool {
        object_index(self.base_pfn, self.cache.size, addr).is_ok()
    }

    /// Whether `addr` is currently on the freelist.
    pub fn is_free(&self, model: &BuddyObjModel<'_>, addr: u64) -> Result<bool, SlabError> {
        let idx = object_index(self.base_pfn, self.cache.size, addr)?;
        if idx >= self.objects(model) {
            return Err(SlabError::ObjectIndexOutOfRange(idx));
        }
        let mut cur = self.free_head;
        let mut steps = 0u32;
        while cur >= 0 {
            if cur as u32 == idx {
                return Ok(true);
            }
            steps += 1;
            if steps > self.objects(model) {
                return Err(SlabError::ObjectIndexOutOfRange(idx));
            }
            cur = crate::slabmem::get_freepointer(
                model,
                self.base_pfn,
                self.cache.size,
                self.cache.offset,
                cur as u32,
            )?;
        }
        Ok(false)
    }

    /// Take the freelist head (the `get_from_partial` pop). The
    /// freed object's freepointer slot is left as-is (upstream
    /// leaves stale freepointers in allocated objects; the caller
    /// must write before reading).
    pub fn alloc(&mut self, model: &mut BuddyObjModel<'_>) -> Result<u64, SlabError> {
        if self.free_head < 0 {
            return Err(SlabError::ObjectPoolExhausted);
        }
        let head = self.free_head;
        let next = crate::slabmem::get_freepointer(
            model,
            self.base_pfn,
            self.cache.size,
            self.cache.offset,
            head as u32,
        )?;
        self.free_head = next;
        self.inuse += 1;
        Ok(object_address(self.base_pfn, self.cache.size, head as u32))
    }

    /// Return an object to the freelist head (the `__slab_free`
    /// push). Fail-loud on a foreign, out-of-range or double-freed
    /// address; state is unchanged on failure.
    pub fn free(&mut self, model: &mut BuddyObjModel<'_>, addr: u64) -> Result<(), SlabError> {
        // The slab range first: an address outside this slab is
        // not this pool's object (upstream's virt_to_slab — the
        // record membership: the address's slab IS this one).
        if !crate::slabmem::page_slab_of_addr(model, addr).is_ok_and(|b| b == self.base_pfn) {
            return Err(SlabError::SlabNotFound(addr));
        }
        let idx = object_index(self.base_pfn, self.cache.size, addr)?;
        if idx >= self.objects(model) {
            return Err(SlabError::ObjectIndexOutOfRange(idx));
        }
        if self.is_free(model, addr)? {
            return Err(SlabError::ObjectPoolDoubleFree(addr));
        }
        if self.inuse == 0 {
            return Err(SlabError::InuseUnderflow(0, 1));
        }
        crate::slabmem::set_freepointer(
            model,
            self.base_pfn,
            self.cache.size,
            self.cache.offset,
            idx,
            self.free_head,
        )?;
        self.free_head = idx as i32;
        self.inuse -= 1;
        Ok(())
    }

    /// Write `data` into the object at `addr` (backing dereference
    /// — the owning-slab gate + the page-block extent check).
    pub fn write_object(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        addr: u64,
        data: &[u8],
    ) -> Result<(), SlabError> {
        crate::slabmem::write_bytes(model, addr, data)
    }

    /// Read `buf.len()` bytes from the object at `addr`.
    pub fn read_object(
        &self,
        model: &BuddyObjModel<'_>,
        addr: u64,
        buf: &mut [u8],
    ) -> Result<(), SlabError> {
        crate::slabmem::read_into(model, addr, buf)
    }

    /// Release the slab back to the buddy (failure-atomic, as
    /// `free_slab`). Afterwards the pool holds no objects (the
    /// [`PoolParts::free_pool`] leg).
    pub fn free_pool(&mut self, model: &mut BuddyObjModel<'_>) -> Result<(), SlabError> {
        free_slab(model, &mut self.vmstat, &self.cache, self.base_pfn)?;
        self.base_pfn = 0;
        self.free_head = -1;
        self.inuse = 0;
        Ok(())
    }
}

impl PoolParts {
    /// Release the slab back to the buddy (failure-atomic, as
    /// `free_slab`). Afterwards the parts hold no objects.
    pub fn free_pool(mut self, model: &mut BuddyObjModel<'_>) -> Result<Self, SlabError> {
        free_slab(model, &mut self.vmstat, &self.cache, self.base_pfn)?;
        self.base_pfn = 0;
        self.free_head = -1;
        self.inuse = 0;
        Ok(self)
    }
}
