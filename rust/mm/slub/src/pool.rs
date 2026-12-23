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
//! (`alloc_from_pcs`/`free_to_pcs`), never this pool. All methods
//! take `&mut self` — Rust's exclusive borrow is the model's
//! exclusion guarantee (see `docs/inventory/slub-locking-audit.md`);
//! there is no SMP, IRQ or RCU claim. The pool additionally HOLDS
//! the model's page-window borrow for its lifetime (M-B.22): the
//! pool is the sole writer of its slab's bytes, and the type system
//! excludes any other window accessor while the pool lives.
//! [`Self::into_parts` ] ends the borrow (the caller drops the window
//! piece) before the model is re-borrowed for the buddy return.
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`):
//! `allocate_slab`/`build_slab_freelist` (mm/slub.c), `get_from_partial`'s
//! head pop and `__slab_free`'s head push.

use buddy::{BuddyObjModel, PageData};

use crate::cache::KmemCache;
use crate::slab::{
    allocate_slab, build_slab_freelist, free_slab, object_address, object_index, SlabError,
    SlabObjIter, SlabTable, SlabVmstat,
};

/// One slab of backed objects with a freelist in object memory. The
/// `'a` is the page window's span, `'w` the pool's borrow of it
/// (`'w` ⊆ `'a`).
#[derive(Debug)]
pub struct BackedObjectPool<'w, 'a: 'w> {
    pub table: SlabTable,
    /// The window borrow (see the module documentation — the sole
    /// byte route for the slab's page block while the pool lives).
    pages: &'w mut PageData<'a>,
    pub vmstat: SlabVmstat,
    pub cache_id: u32,
    pub cache: KmemCache,
    pub base_pfn: u64,
    pub slab_idx: usize,
    /// Freelist head as an object index (-1 = empty).
    pub free_head: i32,
    pub inuse: u32,
}

/// The pool's owned parts after [`BackedObjectPool::into_parts`]
/// (everything but the window borrow — the buddy return then takes
/// `&mut` of the model again).
#[derive(Debug)]
pub struct PoolParts {
    pub table: SlabTable,
    pub vmstat: SlabVmstat,
    pub cache_id: u32,
    pub cache: KmemCache,
    pub base_pfn: u64,
    pub slab_idx: usize,
    /// Freelist head as an object index (-1 = empty).
    pub free_head: i32,
    pub inuse: u32,
}

impl<'w, 'a: 'w> BackedObjectPool<'w, 'a> {
    /// Claim a slab for `cache` and build its freelist for all
    /// objects (the window borrow starts after the slab claim).
    /// Fails loud (no partial state) when the buddy is exhausted or
    /// the geometry cannot be backed.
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
        let mut table = SlabTable::new();
        let mut vmstat = SlabVmstat::default();
        let alloc = allocate_slab(
            model,
            &mut table,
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
        let slab_idx = table.find_by_pfn(alloc.base_pfn)?;
        // The window borrow for the pool's lifetime (the claim above
        // released its model borrow; this one moves into the pool).
        let pages: &'w mut PageData<'a> = &mut model.page_data;
        // Build the freelist for every object (inuse = 0), as
        // alloc_from_new_slab does after its take loop.
        let mut iter = SlabObjIter::new();
        build_slab_freelist(&mut table, &mut *pages, slab_idx, &mut iter, 0, None)?;
        let free_head = if alloc.objects > 0 { 0 } else { -1 };
        Ok(Self {
            table,
            pages,
            vmstat,
            cache_id,
            cache: *cache,
            base_pfn: alloc.base_pfn,
            slab_idx,
            free_head,
            inuse: 0,
        })
    }

    /// Split the pool into its owned [`PoolParts`] and the window
    /// borrow. Binding the window to `_` ends the model borrow
    /// (NLL), after which [`PoolParts::free_pool`] may take the model
    /// again.
    pub fn into_parts(self) -> (PoolParts, &'w mut PageData<'a>) {
        (
            PoolParts {
                table: self.table,
                vmstat: self.vmstat,
                cache_id: self.cache_id,
                cache: self.cache,
                base_pfn: self.base_pfn,
                slab_idx: self.slab_idx,
                free_head: self.free_head,
                inuse: self.inuse,
            },
            self.pages,
        )
    }

    /// The slab's object count.
    pub fn objects(&self) -> u32 {
        self.table
            .entry(self.slab_idx)
            .map(|e| e.objects)
            .unwrap_or(0)
    }

    /// The number of free objects.
    pub fn free_count(&self) -> u32 {
        self.objects().saturating_sub(self.inuse)
    }

    /// Whether `addr` is an object of this pool.
    pub fn contains(&self, addr: u64) -> bool {
        object_index(self.base_pfn, self.cache.size, addr).is_ok()
    }

    /// Whether `addr` is currently on the freelist.
    pub fn is_free(&self, addr: u64) -> Result<bool, SlabError> {
        let idx = object_index(self.base_pfn, self.cache.size, addr)?;
        if idx >= self.objects() {
            return Err(SlabError::ObjectIndexOutOfRange(idx));
        }
        let mut cur = self.free_head;
        let mut steps = 0u32;
        while cur >= 0 {
            if cur as u32 == idx {
                return Ok(true);
            }
            steps += 1;
            if steps > self.objects() {
                return Err(SlabError::ObjectIndexOutOfRange(idx));
            }
            cur = self
                .table
                .get_freepointer(&*self.pages, self.slab_idx, cur as u32)?;
        }
        Ok(false)
    }

    /// Take the freelist head (the `get_from_partial` pop). The
    /// freed object's freepointer slot is left as-is (upstream
    /// leaves stale freepointers in allocated objects; the caller
    /// must write before reading).
    pub fn alloc(&mut self) -> Result<u64, SlabError> {
        if self.free_head < 0 {
            return Err(SlabError::ObjectPoolExhausted);
        }
        let head = self.free_head;
        let next = self
            .table
            .get_freepointer(&*self.pages, self.slab_idx, head as u32)?;
        self.free_head = next;
        self.inuse += 1;
        Ok(object_address(self.base_pfn, self.cache.size, head as u32))
    }

    /// Return an object to the freelist head (the `__slab_free`
    /// push). Fail-loud on a foreign, out-of-range or double-freed
    /// address; state is unchanged on failure.
    pub fn free(&mut self, addr: u64) -> Result<(), SlabError> {
        // The slab range first: an address outside this slab is
        // not this pool's object (upstream's virt_to_slab).
        if !self
            .table
            .find_by_addr(addr)
            .is_ok_and(|i| i == self.slab_idx)
        {
            return Err(SlabError::SlabNotFound(addr));
        }
        let idx = object_index(self.base_pfn, self.cache.size, addr)?;
        if idx >= self.objects() {
            return Err(SlabError::ObjectIndexOutOfRange(idx));
        }
        if self.is_free(addr)? {
            return Err(SlabError::ObjectPoolDoubleFree(addr));
        }
        if self.inuse == 0 {
            return Err(SlabError::InuseUnderflow(0, 1));
        }
        self.table
            .set_freepointer(&mut *self.pages, self.slab_idx, idx, self.free_head)?;
        self.free_head = idx as i32;
        self.inuse -= 1;
        Ok(())
    }

    /// Write `data` into the object at `addr` (backing dereference).
    pub fn write_object(&mut self, addr: u64, data: &[u8]) -> Result<(), SlabError> {
        self.table.write_bytes(&mut *self.pages, addr, data)
    }

    /// Read `buf.len()` bytes from the object at `addr`.
    pub fn read_object(&self, addr: u64, buf: &mut [u8]) -> Result<(), SlabError> {
        self.table.read_into(&*self.pages, addr, buf)
    }
}

impl PoolParts {
    /// Release the slab back to the buddy (failure-atomic, as
    /// `free_slab`; [`BackedObjectPool::into_parts`] must have ended
    /// the window borrow). Afterwards the parts hold no objects.
    pub fn free_pool(mut self, model: &mut BuddyObjModel<'_>) -> Result<Self, SlabError> {
        free_slab(
            model,
            &mut self.table,
            &mut self.vmstat,
            &self.cache,
            self.base_pfn,
        )?;
        self.base_pfn = 0;
        self.slab_idx = 0;
        self.free_head = -1;
        self.inuse = 0;
        Ok(self)
    }
}
