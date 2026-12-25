// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13c.1 — the slab allocation core (design §3.13).
//!
//! The pfn-level slab model (§3.12 point 7 + §3.13 point 8): the slab
//! side table (keyed by the base pfn), the object addressing (the byte
//! offset within the slab's pfn range), the cache registry, the node
//! partial list + the node counters, the slab vmstat, the freelist
//! machinery, and the allocation core (`alloc_slab_page` → buddy +
//! `allocate_slab` + `alloc_from_new_slab` + `__free_slab` → buddy).
//!
//! Writable backing (M-B.22, design docs/design/backing-owned-pages.md):
//! a slab's bytes ARE its buddy page block — the `PageData` window the
//! [`BuddyObjModel`] owns, keyed by kernel address (slub.c:3495
//! `start = slab_address(slab)`; `__free_slab` :3522 returns the SAME
//! block, so releasing needs no byte bookkeeping and there is no
//! second storage to exhaust). Freepointers are stored *in that
//! backing* at `object + s->offset` as a u64 address (slub.c:558-577),
//! not in a side-table shadow array; the index-space
//! `set_freepointer`/`get_freepointer` API translates between object
//! indexes and the stored addresses. A window access outside the
//! model's managed span fails loud ([`SlabError::BackingOutOfRange`])
//! after the buddy call, whose failure unwind returns the page (as a
//! post-buddy `insert` failure does). The backing bytes are
//! zero-initialised on `insert` so freepointer reads are deterministic
//! before `build_slab_freelist`; upstream pages carry unspecified
//! contents, so consumers must write before reading object payload.
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`).

use buddy::{BuddyObjError, BuddyObjModel};

use crate::cache::{KmemCache, SLAB_RECLAIM_ACCOUNT};
use crate::geometry::{KmemCacheOrderObjects, PAGE_SHIFT, PAGE_SIZE};
use crate::gfp;

// ---------------------------------------------------------------------------
// The bounds (the design parameters — §3.13 point 8; fail-loud).
// ---------------------------------------------------------------------------

/// `MAX_OBJS_PER_SLAB` — the per-slab object-index bound. THE SLICE'S
/// CACHE GEOMETRIES: the max objects/slab = kmalloc-8 order 0 =
/// 4096/8 = 512 (`calculate_order` never picks a higher order for
/// small objects — min_order 0, waste 0; the high orders carry large
/// objects → FEW objects). The baseline's hard cap is
/// `MAX_OBJS_PER_PAGE` 32767 (slub.c:311 — "since slab.objects is
/// u15"); the slice bound is 512 — the consumer geometries (M-B.13f)
/// RE-VERIFY it; a fail-loud overflow (no silent truncation).
pub const MAX_OBJS_PER_SLAB: usize = 512;

/// `CACHE_CAP` — the cache-registry capacity (boot 2 + kmalloc 39 +
/// the consumer caches — fail-loud at the bound).
pub const CACHE_CAP: usize = 64;

// ---------------------------------------------------------------------------
// The constants (mm/slab.h + mm/slub.c).
// ---------------------------------------------------------------------------

/// `NUMA_NO_NODE` (`include/linux/numa.h` — -1). The slice's callers:
/// `kmem_cache_alloc` passes NUMA_NO_NODE (slub.c:5016/5035); single
/// node → node 0 equivalent (recorded).
pub const NUMA_NO_NODE: i32 = -1;

/// `SLAB_ALLOC_DEFAULT` (`mm/slab.h:21` — 0x00, no flags).
pub const SLAB_ALLOC_DEFAULT: u32 = 0x00;

/// `SLAB_ALLOC_NOLOCK` (`mm/slab.h:22` — 0x01, a kmalloc_nolock()
/// allocation). NOT used by the slice's flows (c.2/c.4 verify) — the
/// `!allow_spin` branch is recorded outcome-equivalent (single node).
pub const SLAB_ALLOC_NOLOCK: u32 = 0x01;

/// `SLAB_FREE_DEFAULT` (`mm/slab.h:27` — 0x00, no flags).
pub const SLAB_FREE_DEFAULT: u32 = 0x00;

/// `SLAB_FREE_NOLOCK` (`mm/slab.h:28` — 0x01, "spinning not
/// allowed" — the `kfree_call_rcu_nolock` / `kfree_nolock` domain,
/// M-B.37).
pub const SLAB_FREE_NOLOCK: u32 = 0x01;

/// `alloc_flags_allow_spinning(alloc_flags)` (`mm/slab.h:38-41` —
/// `!(alloc_flags & SLAB_ALLOC_NOLOCK)`).
pub const fn alloc_flags_allow_spinning(alloc_flags: u32) -> bool {
    alloc_flags & SLAB_ALLOC_NOLOCK == 0
}

/// `to_alloc_flags(free_flags)` (`mm/slab.h:30-37` — verbatim: the
/// free-domain flag maps onto its alloc-domain twin; the
/// `__kfree_rcu_sheaf` bootstrap's `alloc_empty_sheaf` flags).
pub const fn to_alloc_flags(free_flags: u32) -> u32 {
    if free_flags & SLAB_FREE_NOLOCK != 0 {
        SLAB_ALLOC_NOLOCK
    } else {
        SLAB_ALLOC_DEFAULT
    }
}

/// `free_flags_allow_spinning(free_flags)` (`mm/slab.h:43-46` —
/// verbatim; the `__kfree_rcu_sheaf` `allow_spin` source).
pub const fn free_flags_allow_spinning(free_flags: u32) -> bool {
    free_flags & SLAB_FREE_NOLOCK == 0
}

// ---------------------------------------------------------------------------
// The errors (fail-loud — the crate discipline).
// ---------------------------------------------------------------------------

/// Fail-loud errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlabError {
    /// A buddy-model error passthrough (`get_page_from_freelist` /
    /// `free_page` — the model's internal invariants).
    Buddy(BuddyObjError),
    /// The pfn has no memmap record (section not present) — every
    /// `slabmem` accessor's validity argument violated (B4a).
    PfnUnbacked(u64),
    /// The cache registry reached [`CACHE_CAP`].
    CacheRegistryOverflow,
    /// A cache id outside the registry (the `get`/`get_mut` bound).
    CacheIdOutOfRange(u32),
    /// A partial-chain link value is neither a member nor NULL — the
    /// `list_del` poison pair or a stray non-slab identity (B4b; the
    /// `__list_del_entry_valid` / `page_slab()` catcher family,
    /// [`crate::slabmem::resolve_list_link`]).
    ListCorrupt(u64),
    /// The bulk partial move requested more slabs than `n->partial`
    /// holds (`count`, `nr_partial`) — the model's list-invariant
    /// gate on [`NodeLists::bulk_move_partial_prefix`].
    DetachBeyondEnd(usize, usize),
    /// `objects` exceeds [`MAX_OBJS_PER_SLAB`] (the bound violation —
    /// the geometry re-verification point, M-B.13f).
    ObjectsOverflow(u32),
    /// A node parameter outside the slice's boundary (single node:
    /// NUMA_NO_NODE / 0 only).
    UnexpectedNode(i32),
    /// An object address outside the slab's pfn range or not
    /// stride-aligned.
    ObjectOutOfRange(u64),
    /// An object index beyond the slab's `objects` / the bound.
    ObjectIndexOutOfRange(u32),
    /// An address/pfn not found in the side table (`virt_to_slab`
    /// analogue).
    SlabNotFound(u64),
    /// A duplicate base pfn (the side-table invariant — a pfn double
    /// allocation is a model violation).
    DuplicatePfn(u64),
    /// A freelist operation on an empty freelist.
    FreelistEmpty,
    /// An operation on an empty table.
    TableEmpty,
    // --- M-B.13c.2 (the sheaf layer + the alloc path) ---
    /// The sheaf pool reached [`crate::sheaf::SHEAF_POOL_CAP`].
    SheafPoolOverflow,
    /// A sheaf capacity above [`crate::sheaf::SHEAF_CAP`] (the bound
    /// violation — the consumer geometries M-B.13f re-verify).
    SheafCapacityTooLarge(u32),
    /// A [`crate::sheaf::SheafId`] that is not a pool slot (the
    /// [`crate::sheaf::SHEAF_NONE`] / [`crate::sheaf::SHEAF_BOOTSTRAP`]
    /// sentinels or an out-of-range id).
    SheafIdInvalid(u32),
    /// A (kmalloc type, index) pair with no created cache in the
    /// [`crate::sheaf::KmallocSheafMaps`] (the c.4 init chain populates
    /// it; a charging decode before population is a model violation).
    KmallocCacheMissing(u32, u32),
    /// A zero-size kmalloc charging request (the baseline returns
    /// ZERO_SIZE_PTR; the sheaf charging never requests 0).
    KmallocChargeZero,
    /// The [`crate::slab::LargeKmallocTable`] reached its bound (the
    /// `__SetPageLargeKmalloc` range recording — fail-loud overflow,
    /// the page-state precedent; the corpus scale is far below).
    LargeKmallocTableOverflow,
    /// The `GFP_SLAB_BUG_MASK` (DMA32/HIGHMEM) reached `new_slab` —
    /// the baseline fixes the flags up with a warning (kmalloc_fix_flags,
    /// slab_common.c); the slice's callers never pass those bits, so the
    /// model fails loud (a model violation if it fires).
    SlabBugFlags(u32),
    /// `init_percpu_sheaves`' allocation failure (the baseline's
    /// -ENOMEM — the cache-creation failure path; recorded unreachable
    /// in the slice's buddy window).
    SheafBootstrapFailed,
    /// The `__slab_free` inuse underflow (`new.inuse -= cnt` with
    /// inuse < cnt — a model violation).
    InuseUnderflow(u32, u32),
    /// The barn list exceeded [`crate::sheaf::MAX_FULL_SHEAVES`] /
    /// [`crate::sheaf::MAX_EMPTY_SHEAVES`] (the baseline ignores the
    /// limits on the put paths — "Breaching the barn's sheaf limits
    /// ... just ignore them", slub.c:4806-4810; the model's array
    /// bound is the slice discipline — fail-loud; the put overflow is
    /// unreachable in the slice's flows — recorded).
    BarnOverflow,
    /// The `free_to_pcs` sheaf push at/above [`crate::sheaf::SHEAF_CAP`]
    /// (the baseline's array overflow UB — the model fails loud; the
    /// replace-success invariant guarantees the space — a model
    /// violation if it fires). M-B.13c.3.
    SheafPushOverflow(u32),
    /// The `kmem_cache_free` object/slab cache mismatch (the baseline
    /// trusts the caller — the FREELIST_HARDENED/CONSISTENCY_CHECKS
    /// guard compiled but config-off; the model fails loud — a model
    /// violation if it fires). M-B.13c.3.
    ObjectCacheMismatch(u64, u32, u32),
    /// The `init_kmem_cache_nodes` node-struct allocation NULL (the
    /// baseline's `return 0` — slub.c:7945-7946 — the do_kmem_cache_create
    /// err stays -EINVAL — :8817/:8881; the boot-window caller panics
    /// — init_chain.rs). M-B.13c.4.
    NodeInitFailed,
    /// A slab geometry whose `objects * stride` exceeds the backing
    /// bytes (`PAGE_SIZE << order`) — the objects would not fit.
    BackingGeometryOverflow(u32, u32, u32),
    /// A freepointer offset outside the object (`offset + 8 > stride`
    /// or unaligned) — `set_freepointer` would write outside it.
    FreepointerOutsideObject(u32, u32),
    /// A write/read into slab backing outside the owning slab's byte
    /// range or the model's page window (address and byte length).
    BackingOutOfRange(u64, usize),
    /// `alloc_from_new_slab`/`build_slab_freelist` with `inuse`
    /// greater than the slab's `objects` (the upstream subtraction
    /// would underflow).
    InvalidInuse(u32, u32),
    /// `alloc_from_new_slab` with more objects than the caller's
    /// `out` buffer holds (upstream `p[]` is caller-sized).
    OutputBufferTooSmall(usize, u32),
    /// `allocate_slab` returned NULL for a pool's initial slab (both
    /// the `oo` and min-order attempts exhausted the buddy).
    SlabAllocationFailed,
    /// A [`crate::pool::BackedObjectPool`] has no free object.
    ObjectPoolExhausted,
    /// A double free to a [`crate::pool::BackedObjectPool`]: the
    /// address is already on its freelist (upstream trusts the
    /// caller; the model detects it by walking the chain).
    ObjectPoolDoubleFree(u64),
    /// A blocking `local_lock` on an already-held sheaf lock
    /// (single-threaded: reentrancy, not contention to wait on).
    LocalLockContended,
    /// `local_unlock` on a lock that is not held.
    LocalUnlockUnheld,
    /// The RCU deferred-callback queue reached its bound.
    RcuQueueOverflow,
    /// The barrier could not advance past an outstanding callback.
    RcuBarrierStall,
    /// A reader or remote CPU still owes a quiescent state.
    RcuGracePending,
    /// The `deferred_percpu_work.objects` queue reached its bound.
    DeferredQueueOverflow,
    /// The `deferred_percpu_work.rcu_sheaves` queue reached its
    /// bound (M-B.37 — the `__kfree_rcu_sheaf` irqs-defer arm).
    SheafDeferQueueOverflow,
    /// A CPU index outside `NR_POSSIBLE_CPUS`.
    CpuOutOfRange(usize),
    /// `slub_cpu_dead` invoked before the `CPUHP_SLUB_DEAD`
    /// registration (slub.c:8796-8797 — the cpuhp core cannot
    /// dispatch to a callback it never registered).
    SlubCpuhpNotRegistered,
    /// `krealloc` on an address that is neither a slab object
    /// nor a recorded large allocation.
    KreallocUnknownObject(u64),
    /// `krealloc` growth of a large allocation: the byte copy
    /// out of the buddy memmap is not representable in the
    /// model (the allocation is preserved, not corrupted).
    KreallocLargeGrow(u64),
    /// A full slab (`free <= 0`) on the partial list in
    /// `__kmem_cache_do_shrink` (the upstream `BUG_ON`).
    ShrinkFullSlabOnPartial(u64),
    /// The `kmem_cache_zalloc(kmem_cache, ...)` descriptor allocation
    /// NULL (the baseline's callers: `create_kmalloc_cache`'s OOM panic
    /// — slab_common.c:746-748; `bootstrap`'s NO check — the memcpy-to-
    /// NULL oops — slub.c:8646/:8649 — the outcome-equivalent halt —
    /// init_chain.rs). M-B.13c.4.
    ZallocOom,
}

impl From<BuddyObjError> for SlabError {
    fn from(e: BuddyObjError) -> Self {
        SlabError::Buddy(e)
    }
}

// ---------------------------------------------------------------------------
// The object addressing (§3.12 point 7 — object = byte offset within
// the slab's pfn range).
// ---------------------------------------------------------------------------

/// `slab_address(slab)` (`mm/slab.h:193-196` — `folio_address(slab_folio
/// (slab))`: the folio's base address). The model: `base_pfn <<
/// PAGE_SHIFT`.
pub const fn slab_address(base_pfn: u64) -> u64 {
    base_pfn << PAGE_SHIFT
}

/// The object address — object `idx` at `slab_address + idx * stride`
/// (the baseline's object layout — `next_slab_obj`:
/// `(char *)iter->start + iter->pos++ * s->size`).
pub const fn object_address(base_pfn: u64, stride: u32, idx: u32) -> u64 {
    slab_address(base_pfn) + (idx as u64) * (stride as u64)
}

/// The object index from an address — the `virt_to_slab`/free-side
/// inverse. Fail-loud: the address below the slab base or not
/// stride-aligned.
pub fn object_index(base_pfn: u64, stride: u32, addr: u64) -> Result<u32, SlabError> {
    let base = slab_address(base_pfn);
    if addr < base {
        return Err(SlabError::ObjectOutOfRange(addr));
    }
    let off = addr - base;
    if stride == 0 || !off.is_multiple_of(stride as u64) {
        return Err(SlabError::ObjectOutOfRange(addr));
    }
    Ok((off / (stride as u64)) as u32)
}

// ---------------------------------------------------------------------------
// The cache registry (the `slab->slab_cache` counterpart — the cache_id).
// ---------------------------------------------------------------------------

/// The cache registry — `[KmemCache; CACHE_CAP]` + the id assignment.
/// The baseline's `slab->slab_cache` pointer → the model's cache_id
/// (the registry index). The init chain (c.4) inserts the boot/kmalloc
/// caches; the consumers (M-B.13f) the rest.
// (No Clone/Copy — the KmemCache storage is not Copy; the registry is
// mutable state referenced by &mut.)
#[derive(Debug)]
pub struct CacheRegistry {
    caches: [KmemCache; CACHE_CAP],
    count: usize,
}

impl CacheRegistry {
    /// The empty registry.
    pub const fn new() -> Self {
        Self {
            caches: [const { KmemCache::new_zero() }; CACHE_CAP],
            count: 0,
        }
    }
}

impl Default for CacheRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl CacheRegistry {
    /// Insert a cache — returns the cache_id. Fail-loud at
    /// [`CACHE_CAP`].
    pub fn insert(&mut self, cache: KmemCache) -> Result<u32, SlabError> {
        if self.count >= CACHE_CAP {
            return Err(SlabError::CacheRegistryOverflow);
        }
        self.caches[self.count] = cache;
        self.count += 1;
        Ok((self.count - 1) as u32)
    }

    /// The cache by id (fail-loud on a bad id).
    pub fn get(&self, id: u32) -> Result<&KmemCache, SlabError> {
        if id as usize >= self.count {
            return Err(SlabError::CacheIdOutOfRange(id));
        }
        Ok(&self.caches[id as usize])
    }

    /// The mutable cache by id.
    pub fn get_mut(&mut self, id: u32) -> Result<&mut KmemCache, SlabError> {
        if id as usize >= self.count {
            return Err(SlabError::CacheIdOutOfRange(id));
        }
        Ok(&mut self.caches[id as usize])
    }

    /// The cache count.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Whether the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}

// ---------------------------------------------------------------------------
// The node partial list + the node counters.
// ---------------------------------------------------------------------------

/// The node slab lists + the counters (the `kmem_cache_node` state —
/// slub.c:458-468: `nr_partial` + the `partial` list head; the
/// `inc_slabs_node`/`dec_slabs_node` counters slub.c:1711-1722 — the
/// SLUB_DEBUG=y COMPILED variant: `n->nr_slabs++` / `n->total_objects
/// += objects`). B4b: the partial list is the `struct slab`
/// `slab_list` chain IN THE MEMMAP RECORDS (design §7.3: the
/// `slabmem::list_next`/`list_prev` cells @16/@24 with the
/// [`crate::slabmem::PARTIAL_NULL`] link encoding) — the head holds
/// only the boundary links and the `n->nr_partial` counter. There is
/// no array and no capacity: coverage is the memmap's
/// (`__add_partial`/`remove_partial` slub.c:3603-3630; the pin cannot
/// fail a partial add). Single node → one NodeLists (node 0).
#[derive(Clone, Copy, Debug)]
pub struct NodeLists {
    /// The `n->partial` head's forward boundary (first member;
    /// [`crate::slabmem::PARTIAL_NULL`] = `list_empty`).
    partial_first: u64,
    /// The head's backward boundary (last member).
    partial_last: u64,
    /// `n->nr_partial` (`set_node_partial_state`/
    /// `clear_node_partial_state`, slub.c:3596-3610, :3616-3624).
    nr_partial: usize,
    /// `n->nr_slabs` (inc_slabs_node).
    pub nr_slabs: u64,
    /// `n->total_objects` (inc_slabs_node).
    pub total_objects: u64,
    /// `n->list_lock` (spin_lock_irqsave): the partial-list lock.
    /// Single-CPU model: the lock plus the IRQ-save state live
    /// with the list; every mutation below acquires/releases it.
    pub list_lock: crate::lock::CpuLock,
    /// The interrupt state `spin_lock_irqsave` saves/restores.
    pub irq_enabled: bool,
    /// Preemption depth while `list_lock` is held.
    pub preempt_depth: u32,
}

impl NodeLists {
    /// The empty node state.
    pub const fn new() -> Self {
        Self {
            partial_first: crate::slabmem::PARTIAL_NULL,
            partial_last: crate::slabmem::PARTIAL_NULL,
            nr_partial: 0,
            nr_slabs: 0,
            total_objects: 0,
            list_lock: crate::lock::CpuLock::new(),
            irq_enabled: true,
            preempt_depth: 0,
        }
    }

    /// `spin_lock_irqsave(&n->list_lock, flags)`: acquire the list
    /// lock, disabling interrupts; returns the saved state. Fails
    /// loud if already held (a spinlock would deadlock).
    pub fn lock_irqsave(&mut self) -> Result<bool, SlabError> {
        if self.list_lock.held {
            return Err(SlabError::LocalLockContended);
        }
        self.list_lock.held = true;
        self.preempt_depth = self.preempt_depth.saturating_add(1);
        let saved = self.irq_enabled;
        self.irq_enabled = false;
        Ok(saved)
    }

    /// `spin_unlock_irqrestore(&n->list_lock, flags)`.
    pub fn unlock_irqrestore(&mut self, saved_enabled: bool) -> Result<(), SlabError> {
        if !self.list_lock.held {
            return Err(SlabError::LocalUnlockUnheld);
        }
        self.list_lock.held = false;
        self.preempt_depth = self.preempt_depth.saturating_sub(1);
        self.irq_enabled = saved_enabled;
        Ok(())
    }
}

impl Default for NodeLists {
    fn default() -> Self {
        Self::new()
    }
}

impl NodeLists {
    /// `list_add(&slab->slab_list, &n->partial)` (list.h) — the entry
    /// links written, the neighbor boundary rewired, `n->partial.next`
    /// updated. The entry's `prev`/`next` neighbor side carries the
    /// head-adjacency [`crate::slabmem::PARTIAL_NULL`].
    fn list_add(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        base_pfn: u64,
        at_head: bool,
    ) -> Result<(), SlabError> {
        use crate::slabmem;
        // The pin's callers hold a live slab; the gate is the catcher.
        if !slabmem::is_slab(model, base_pfn) {
            return Err(SlabError::SlabNotFound(base_pfn));
        }
        // Validate the current boundaries BEFORE the first write (the
        // `__list_add` neighbor resolution family — corruption lands
        // here, not in a half-joined chain).
        if self.partial_first != slabmem::PARTIAL_NULL {
            slabmem::resolve_list_link(model, self.partial_first)?;
        }
        if self.partial_last != slabmem::PARTIAL_NULL {
            slabmem::resolve_list_link(model, self.partial_last)?;
        }
        if at_head {
            let old_first = self.partial_first;
            slabmem::set_list_next(model, base_pfn, old_first)?;
            slabmem::set_list_prev(model, base_pfn, slabmem::PARTIAL_NULL)?;
            if old_first != slabmem::PARTIAL_NULL {
                slabmem::set_list_prev(model, old_first, base_pfn)?;
            }
            self.partial_first = base_pfn;
            if old_first == slabmem::PARTIAL_NULL {
                self.partial_last = base_pfn;
            }
        } else {
            let old_last = self.partial_last;
            slabmem::set_list_prev(model, base_pfn, old_last)?;
            slabmem::set_list_next(model, base_pfn, slabmem::PARTIAL_NULL)?;
            if old_last != slabmem::PARTIAL_NULL {
                slabmem::set_list_next(model, old_last, base_pfn)?;
            }
            self.partial_last = base_pfn;
            if old_last == slabmem::PARTIAL_NULL {
                self.partial_first = base_pfn;
            }
        }
        Ok(())
    }

    /// `list_del(&slab->slab_list)` (list.h — the neighbor relink + the
    /// `LIST_POISON1/2` entry writes; `list_move` callers overwrite the
    /// poison through the following `list_add`).
    fn list_del(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        prev: u64,
        entry: u64,
    ) -> Result<(), SlabError> {
        use crate::slabmem;
        let next = slabmem::list_next(model, entry)?;
        if prev == slabmem::PARTIAL_NULL {
            self.partial_first = next;
        } else {
            slabmem::set_list_next(model, prev, next)?;
        }
        if next == slabmem::PARTIAL_NULL {
            self.partial_last = prev;
        } else {
            slabmem::set_list_prev(model, next, prev)?;
        }
        slabmem::set_list_next(model, entry, buddy::LIST_POISON1)?;
        slabmem::set_list_prev(model, entry, buddy::LIST_POISON2)?;
        Ok(())
    }

    /// `add_partial(n, slab, ADD_TO_HEAD)` (`__add_partial`,
    /// slub.c:3603-3610 — `list_add(&slab->slab_list, &n->partial)`
    /// together with `set_node_partial_state` at :3596-3600 — the
    /// SL_partial bit and the `nr_partial++` are ONE pair here, in the
    /// pin and here), under `n->list_lock` IRQ-save. No capacity: the
    /// chain lives in the records (design §7.3/B4b).
    pub fn add_partial(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        base_pfn: u64,
    ) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = (|| {
            self.list_add(model, base_pfn, true)?;
            crate::slabmem::set_on_partial(model, base_pfn, true)?;
            self.nr_partial += 1;
            Ok(())
        })();
        self.unlock_irqrestore(saved)?;
        result
    }

    /// `add_partial(n, slab, ADD_TO_TAIL)` (the `__add_partial` TAIL
    /// mode, slub.c:3604-3605; the `__slab_free`/`__slab_try_return_
    /// freelist` re-add + the `__refill_objects_node` splice tail —
    /// c.2) + `set_node_partial_state`, under `n->list_lock` IRQ-save.
    pub fn add_partial_tail(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        base_pfn: u64,
    ) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = (|| {
            self.list_add(model, base_pfn, false)?;
            crate::slabmem::set_on_partial(model, base_pfn, true)?;
            self.nr_partial += 1;
            Ok(())
        })();
        self.unlock_irqrestore(saved)?;
        result
    }

    /// `remove_partial(n, slab)` (slub.c:3622-3630 — `list_del` +
    /// `clear_node_partial_state`) — the partial removal (the
    /// get_from_partial/refill detach — c.2/c.3), under
    /// `n->list_lock` IRQ-save. The entry not being on the chain is
    /// the model's fail-loud `SlabNotFound` (the pin's `list_del` on
    /// an unlinked slab is memory corruption — the
    /// `__list_del_entry_valid` domain).
    pub fn remove_partial(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        base_pfn: u64,
    ) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = (|| {
            let mut prev = crate::slabmem::PARTIAL_NULL;
            let mut cur = self.partial_first;
            loop {
                match crate::slabmem::resolve_list_link(model, cur)? {
                    None => return Err(SlabError::SlabNotFound(base_pfn)),
                    Some(p) if p == base_pfn => break,
                    Some(p) => {
                        prev = p;
                        cur = crate::slabmem::list_next(model, p)?;
                    }
                }
            }
            self.list_del(model, prev, base_pfn)?;
            crate::slabmem::set_on_partial(model, base_pfn, false)?;
            self.nr_partial -= 1;
            Ok(())
        })();
        self.unlock_irqrestore(saved)?;
        result
    }

    /// The bulk collection move: `list_bulk_move_tail(&pc->slabs,
    /// &first->slab_list, &last->slab_list)` (slub.c:3879-3881) applied
    /// to the `get_partial_node_bulk` scan's visited PREFIX (HEAD-order
    /// scan → the visited range IS the prefix). The first `count`
    /// members move onto the tail of `pc`'s chain with their links
    /// INTACT (the bulk move touches only the four boundary links);
    /// `n->nr_partial` decreases here (the pin does it at the scan's
    /// `clear_node_partial_state`, slub.c:3868 — net-identical within
    /// the single lock hold; the model's per-operation holds are
    /// RECORDED). The SL_partial clears belong to the scan leg (the
    /// pin's line). c.2.
    pub fn bulk_move_partial_prefix(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        pc: &mut crate::sheaf::PartialBulkContext,
        count: usize,
    ) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = (|| {
            if count > self.nr_partial {
                return Err(SlabError::DetachBeyondEnd(count, self.nr_partial));
            }
            if count == 0 {
                return Ok(());
            }
            // Walk to the range's LAST member (count-th from the head).
            let first = match crate::slabmem::resolve_list_link(model, self.partial_first)? {
                Some(p) => p,
                None => return Err(SlabError::DetachBeyondEnd(count, 0)),
            };
            let mut last = first;
            for _ in 1..count {
                let nxt = crate::slabmem::list_next(model, last)?;
                last = match crate::slabmem::resolve_list_link(model, nxt)? {
                    Some(p) => p,
                    None => return Err(SlabError::ListCorrupt(nxt)),
                };
            }
            let after = crate::slabmem::list_next(model, last)?;
            // The four boundary links (`list_bulk_move_tail`): the
            // partial head past the range, the pc tail into the range.
            if after == crate::slabmem::PARTIAL_NULL {
                self.partial_first = crate::slabmem::PARTIAL_NULL;
                self.partial_last = crate::slabmem::PARTIAL_NULL;
            } else {
                self.partial_first = after;
                crate::slabmem::set_list_prev(model, after, crate::slabmem::PARTIAL_NULL)?;
            }
            if pc.first == crate::slabmem::PARTIAL_NULL {
                pc.first = first;
            } else {
                crate::slabmem::set_list_next(model, pc.last, first)?;
                crate::slabmem::set_list_prev(model, first, pc.last)?;
            }
            pc.last = last;
            crate::slabmem::set_list_next(model, last, crate::slabmem::PARTIAL_NULL)?;
            pc.len += count;
            self.nr_partial -= count;
            Ok(())
        })();
        self.unlock_irqrestore(saved)?;
        result
    }

    /// `list_splice_tail(&pc->slabs, &n->partial)` + the
    /// `set_node_partial_state` walk (slub.c:7419-7427) — the remaining
    /// collection back on the partial TAIL, one `n->list_lock` hold.
    /// Empties `pc`.
    pub fn splice_partial_tail(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        pc: &mut crate::sheaf::PartialBulkContext,
    ) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = (|| {
            if pc.first == crate::slabmem::PARTIAL_NULL {
                pc.len = 0;
                return Ok(());
            }
            // set_node_partial_state for each spliced slab.
            let mut cur = pc.first;
            let mut moved = 0usize;
            while let Some(p) = crate::slabmem::resolve_list_link(model, cur)? {
                crate::slabmem::set_on_partial(model, p, true)?;
                moved += 1;
                cur = crate::slabmem::list_next(model, p)?;
            }
            // The splice.
            if self.partial_first == crate::slabmem::PARTIAL_NULL {
                self.partial_first = pc.first;
                crate::slabmem::set_list_prev(model, pc.first, crate::slabmem::PARTIAL_NULL)?;
            } else {
                crate::slabmem::set_list_next(model, self.partial_last, pc.first)?;
                crate::slabmem::set_list_prev(model, pc.first, self.partial_last)?;
            }
            self.partial_last = pc.last;
            self.nr_partial += moved;
            pc.first = crate::slabmem::PARTIAL_NULL;
            pc.last = crate::slabmem::PARTIAL_NULL;
            pc.len = 0;
            Ok(())
        })();
        self.unlock_irqrestore(saved)?;
        result
    }

    /// The partial-list length — `n->nr_partial` (the counter the pin
    /// maintains through set/clear_node_partial_state; the chain
    /// itself is unbounded — the memmap's coverage).
    pub fn partial_len(&self) -> usize {
        self.nr_partial
    }

    /// The head boundary (`n->partial.next`) — first member, or
    /// [`crate::slabmem::PARTIAL_NULL`] (the `list_empty()` gate).
    pub fn partial_head(&self) -> u64 {
        self.partial_first
    }

    /// The partial-list entry at `i` (0 = the HEAD — the ADD_TO_HEAD
    /// order), resolved through the chain (the per-hop validity gates,
    /// [`crate::slabmem::resolve_list_link`]).
    pub fn partial_at(&self, model: &BuddyObjModel<'_>, i: usize) -> Result<u64, SlabError> {
        if i >= self.nr_partial {
            return Err(SlabError::SlabNotFound(0));
        }
        let mut cur = match crate::slabmem::resolve_list_link(model, self.partial_first)? {
            Some(p) => p,
            None => return Err(SlabError::ListCorrupt(self.partial_first)),
        };
        for _ in 0..i {
            let nxt = crate::slabmem::list_next(model, cur)?;
            cur = match crate::slabmem::resolve_list_link(model, nxt)? {
                Some(p) => p,
                None => return Err(SlabError::ListCorrupt(nxt)),
            };
        }
        Ok(cur)
    }

    /// A member unlink for the `__kmem_cache_do_shrink` walk (the
    /// `list_move`'s DEL leg): the caller holds the entry's CHAIN
    /// PREDECESSOR (the `list_for_each_entry_safe` cursor pair) — no
    /// re-scan. The SL_partial/`nr_partial` legs follow explicitly (the
    /// pin's clear_node_partial_state at the discard branch; the
    /// promote branch keeps both through its splice-back).
    pub(crate) fn unlink_partial_with_prev(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        prev: u64,
        entry: u64,
    ) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = self.list_del(model, prev, entry);
        self.unlock_irqrestore(saved)?;
        result
    }

    /// A member add for the shrink promote splice (the
    /// `list_splice(promote + i, &n->partial)` HEAD mode, slub.c:
    /// 8511-8512 — one entry at a time; the chain order reproduces the
    /// pin's group splice: per-bucket LIFO (the `list_move` HEAD legs),
    /// buckets 0..MAX from the head). The links land FRESH (the
    /// `list_add` leg — no re-scan, no state toggle: the pin keeps the
    /// SL_partial bit and the `nr_partial` count through the whole
    /// surgery).
    pub(crate) fn splice_partial_head_member(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        base_pfn: u64,
    ) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = self.list_add(model, base_pfn, true);
        self.unlock_irqrestore(saved)?;
        result
    }

    /// `inc_slabs_node(s, node, objects)` (slub.c:1711-1717).
    pub fn inc_slabs(&mut self, objects: u32) {
        self.nr_slabs += 1;
        self.total_objects += objects as u64;
    }

    /// `dec_slabs_node(s, node, objects)` (slub.c:1718-1722).
    pub fn dec_slabs(&mut self, objects: u32) {
        self.nr_slabs -= 1;
        self.total_objects -= objects as u64;
    }
}

// ---------------------------------------------------------------------------
// The slab vmstat (account_slab/unaccount_slab).
// ---------------------------------------------------------------------------

/// The slab vmstat counters — `NR_SLAB_RECLAIMABLE_B` /
/// `NR_SLAB_UNRECLAIMABLE_B` (the `cache_vmstat_idx` selection —
/// `mm/slab.h:854-858`: `SLAB_RECLAIM_ACCOUNT ? RECLAIMABLE_B :
/// UNRECLAIMABLE_B`; the `mod_node_page_state(idx, PAGE_SIZE << order)`
/// deltas — account_slab slub.c:3419-3429 / unaccount_slab :3432-3444,
/// memcg off → the vmstat ONLY). OBSERVABLE via the post-init meminfo
/// (M-B.13e — the slice extends past mem_init).
#[derive(Clone, Copy, Debug, Default)]
pub struct SlabVmstat {
    /// `NR_SLAB_RECLAIMABLE_B` (bytes).
    pub reclaimable_b: u64,
    /// `NR_SLAB_UNRECLAIMABLE_B` (bytes).
    pub unreclaimable_b: u64,
}

impl SlabVmstat {
    /// `account_slab`'s vmstat delta (+`PAGE_SIZE << order`).
    pub fn account(&mut self, s: &KmemCache, order: u32) {
        let bytes = (PAGE_SIZE as u64) << order;
        if s.flags & SLAB_RECLAIM_ACCOUNT != 0 {
            self.reclaimable_b += bytes;
        } else {
            self.unreclaimable_b += bytes;
        }
    }

    /// `unaccount_slab`'s vmstat delta (-`PAGE_SIZE << order`; the
    /// `free_slab_obj_exts` — SLAB_OBJ_EXT off → no-op).
    pub fn unaccount(&mut self, s: &KmemCache, order: u32) {
        let bytes = (PAGE_SIZE as u64) << order;
        if s.flags & SLAB_RECLAIM_ACCOUNT != 0 {
            self.reclaimable_b -= bytes;
        } else {
            self.unreclaimable_b -= bytes;
        }
    }
}

// ---------------------------------------------------------------------------
// The large-kmalloc page-state table (__SetPageLargeKmalloc — slub.c:
// 5443; the M-B.19b vmalloc_init unlock — the large kmalloc path).
// ---------------------------------------------------------------------------

/// `LARGE_KMALLOC_CAP` — the large-kmalloc range-table bound (the
/// corpus scale: the slice's large-kmalloc consumers are few — the
/// fail-loud overflow follows the page-state-table
/// precedent; no silent truncation).
pub const LARGE_KMALLOC_CAP: usize = 16;

/// The `__SetPageLargeKmalloc` page-state recording (slub.c:5443 — the
/// large-kmalloc range list; the baseline marks the COMPOUND pages
/// (`__GFP_COMP` added at :5432 — the kfree order knowledge, the
/// :5417-5421 comment). The kfree consumer landed in
/// [`crate::large`] (`free_large_kmalloc` + the `kfree` dispatch);
/// the model: the (base_pfn, pages) range membership.
#[derive(Clone, Copy, Debug, Default)]
pub struct LargeKmallocTable {
    /// The recorded ranges — (base_pfn, pages = 1 << order).
    ranges: [(u64, u64); LARGE_KMALLOC_CAP],
    /// The recorded count.
    len: usize,
}

impl LargeKmallocTable {
    /// The fresh table (all-zero — const-init compatible; the SlubState
    /// .bss discipline).
    pub const fn new() -> Self {
        Self {
            ranges: [(0, 0); LARGE_KMALLOC_CAP],
            len: 0,
        }
    }

    /// `__SetPageLargeKmalloc(page)` for an order-`order` allocation —
    /// the range (pfn, 1 << order) recorded. Fail-loud overflow
    /// ([`SlabError::LargeKmallocTableOverflow`]).
    pub fn record(&mut self, pfn: u64, order: u32) -> Result<(), SlabError> {
        if self.len >= LARGE_KMALLOC_CAP {
            return Err(SlabError::LargeKmallocTableOverflow);
        }
        self.ranges[self.len] = (pfn, 1u64 << order);
        self.len += 1;
        Ok(())
    }

    /// `PageLargeKmalloc(pfn)` — the range membership.
    pub fn contains(&self, pfn: u64) -> bool {
        self.ranges[..self.len]
            .iter()
            .any(|&(base, pages)| pfn >= base && pfn < base + pages)
    }

    /// `compound_order(page)` for the range containing `pfn`
    /// (`pages = 1 << order`), without removing it.
    pub fn order_at(&self, pfn: u64) -> Option<u32> {
        self.ranges[..self.len]
            .iter()
            .find(|&&(base, pages)| pfn >= base && pfn < base + pages)
            .map(|&(_, pages)| pages.trailing_zeros())
    }

    /// The recorded `(base_pfn, order)` of the range containing
    /// `pfn` — the compound head for an interior address.
    pub fn base_at(&self, pfn: u64) -> Option<(u64, u32)> {
        self.ranges[..self.len]
            .iter()
            .find(|&&(base, pages)| pfn >= base && pfn < base + pages)
            .map(|&(base, pages)| (base, pages.trailing_zeros()))
    }

    /// `__ClearPageLargeKmalloc(page)`: drop the range
    /// containing `pfn` (shifting the tail down). Returns
    /// whether a range was present.
    pub fn remove(&mut self, pfn: u64) -> bool {
        let Some(pos) = self.ranges[..self.len]
            .iter()
            .position(|&(base, pages)| pfn >= base && pfn < base + pages)
        else {
            return false;
        };
        self.ranges.copy_within(pos + 1..self.len, pos);
        self.len -= 1;
        self.ranges[self.len] = (0, 0);
        true
    }

    /// The recorded range count.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the table is empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The range at `i` (the pins — insertion order).
    pub fn range_at(&self, i: usize) -> Option<(u64, u64)> {
        if i < self.len {
            Some(self.ranges[i])
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// The freelist machinery (the iterator + the build — index space).
// ---------------------------------------------------------------------------

/// `struct slab_obj_iter` (slub.c:239-247 — `pos` + `start`; the
/// FREELIST_RANDOM fields compiled out — config unset). The model: the
/// position (the start = `slab_address` — `fixup_red_left` is the
/// identity, RED_ZONE off).
#[derive(Clone, Copy, Debug)]
pub struct SlabObjIter {
    pos: u32,
}

impl SlabObjIter {
    /// `init_slab_obj_iter` (slub.c:3724+ — pos = 0; the random path
    /// dead).
    pub const fn new() -> Self {
        Self { pos: 0 }
    }

    /// The current position (the next object index — the test
    /// observability + the `build_slab_freelist` contract: the position
    /// is the `inuse` count after the takes).
    pub const fn pos(&self) -> u32 {
        self.pos
    }
}

impl Default for SlabObjIter {
    fn default() -> Self {
        Self::new()
    }
}

impl SlabObjIter {
    /// The next object INDEX (the allocation order — sequential).
    pub fn next_index(&mut self) -> u32 {
        let i = self.pos;
        self.pos += 1;
        i
    }

    /// `next_slab_obj(s, iter)` (slub.c:3674-3697 — the RANDOM path
    /// compiled out; `setup_object(s, (char *)iter->start +
    /// iter->pos++ * s->size)`). The model: the address at the
    /// current position. [setup_object (slub.c:2796-2806): the
    /// debug/kasan hooks are no-ops (SLUB_DEBUG off / KASAN off);
    /// the ctor runs IN PLACE via `slabmem::object_bytes_mut` at
    /// the visit points — the take loop and
    /// `build_slab_freelist` (the callers).]
    pub fn next_address(&mut self, base_pfn: u64, stride: u32) -> u64 {
        object_address(base_pfn, stride, self.next_index())
    }
}

/// `build_slab_freelist(s, slab, iter)` (slub.c:3699-3722 — nr =
/// objects - inuse; the head = the first free object; the chain via
/// `set_freepointer`; the tail NULL). The chain links are written
/// into the slab's backing at each free object's `s->offset` (the
/// iterator shared with the take loop — its position is `inuse`
/// after the takes). Upstream visits each object through
/// `next_slab_obj` (slub.c:3674-3697 → `setup_object` :2796-2806),
/// so the optional ctor runs on a freshly visited object BEFORE the
/// link is written into the previously visited one — a ctor may
/// overwrite its whole object, the link lands after it.
pub fn build_slab_freelist(
    model: &mut BuddyObjModel<'_>,
    base_pfn: u64,
    iter: &mut SlabObjIter,
    inuse: u32,
    stride: u32,
    offset: u32,
    ctor: Option<fn(&mut [u8])>,
) -> Result<(), SlabError> {
    let objects = crate::slabmem::objects(model, base_pfn)?;
    if inuse > objects {
        return Err(SlabError::InvalidInuse(inuse, objects));
    }
    let nr = objects - inuse;
    if nr == 0 {
        crate::slabmem::set_freelist_head(model, base_pfn, -1)?;
        return Ok(());
    }
    let block_len = crate::slabmem::backing_len(model, base_pfn)?;
    let mut cur = iter.next_index();
    if let Some(ctor) = ctor {
        let bytes = crate::slabmem::object_bytes_mut(
            &mut model.page_data,
            base_pfn,
            stride,
            cur,
            block_len,
        )?;
        ctor(bytes);
    }
    crate::slabmem::set_freelist_head(model, base_pfn, cur as i32)?;
    for _ in 1..nr {
        let next = iter.next_index();
        if let Some(ctor) = ctor {
            let bytes = crate::slabmem::object_bytes_mut(
                &mut model.page_data,
                base_pfn,
                stride,
                next,
                block_len,
            )?;
            ctor(bytes);
        }
        crate::slabmem::set_freepointer(model, base_pfn, stride, offset, cur, next as i32)?;
        cur = next;
    }
    crate::slabmem::set_freepointer(model, base_pfn, stride, offset, cur, -1)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// The allocation core (alloc_slab_page + allocate_slab).
// ---------------------------------------------------------------------------

/// The allocated-slab reference (the baseline's `struct slab *`
/// counterpart — the base pfn + the order/objects actually used).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlabAlloc {
    /// The buddy allocation's first pfn.
    pub base_pfn: u64,
    /// The order used (the oo or the min-fallback order).
    pub order: u32,
    /// `oo_objects(oo)` — the object count.
    pub objects: u32,
}

/// `alloc_slab_page(flags, node, oo, allow_spin)` (slub.c:3339-3364 —
/// the order-N buddy allocation + the `__SetPageSlab` page-metadata
/// step).
///
/// The branch selection (slub.c:3347-3353): `!allow_spin` →
/// `alloc_frozen_pages_nolock(0 /* __GFP_COMP is implied */, node,
/// order)`; `node == NUMA_NO_NODE` → `alloc_frozen_pages(flags, order)`
/// (mempolicy.c:2554-2566 — the default/task policy → the canonical
/// zonelist walk); else `__alloc_frozen_pages(...)`. The SLICE: single
/// node → NUMA_NO_NODE/0 equivalent; `SLAB_ALLOC_NOLOCK` unused by the
/// slice's flows (c.2/c.4 verify) — the model maps all three branches
/// to the canonical walk (the gfp differs: 0 for the NOLOCK branch —
/// outcome-equivalent, recorded). The `__SetPageSlab`/`page_slab`/
/// pfmemalloc page-metadata steps → the caller's side-table entry
/// (`allocate_slab`); pfmemalloc false (recorded).
pub fn alloc_slab_page(
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    flags: u32,
    node: i32,
    oo: &KmemCacheOrderObjects,
    allow_spin: bool,
) -> Result<Option<u64>, SlabError> {
    if allow_spin && node != NUMA_NO_NODE && node != 0 {
        return Err(SlabError::UnexpectedNode(node));
    }
    let gfp = if allow_spin { flags } else { 0 };
    let order = oo.oo_order();
    // The nolock leg passes `0` (slub.c:3348 "0 /* __GFP_COMP is
    // implied */"): `__alloc_frozen_pages` ORs `gfp_nolock`
    // internally (page_alloc.c:5460-5461, :5489 — `__GFP_COMP` among
    // it), so only the COMP bit reaches the model's observable legs
    // (the compound prep; the other gfp_nolock bits decode to nothing
    // here — watermarks 0, zeroing is the caller's contract —
    // recorded).
    let inner_gfp = if allow_spin { flags } else { gfp::GFP_COMP };
    let ac = model.prepare_alloc_context(gfp);
    // The get_page_from_freelist alloc_flags parameter = 0 (the slab
    // path sets no ALLOC_NOFRAGMENT — the page allocator's internal
    // flag; the M-B.12 exercise precedent).
    model
        .get_page_from_freelist(inner_gfp, zonelist, order, 0, &ac)
        .map_err(SlabError::Buddy)
}

/// `allocate_slab(s, flags, alloc_flags, node)` (slub.c:3447-3505 —
/// "Allocate and initialize a slab without building its freelist").
///
/// The baseline flow (cited):
/// 1. `flags &= gfp_allowed_mask; flags |= s->allocflags` (:3459-3461)
///    — the `gfp_allowed_mask` = GFP_BOOT_MASK during the slice's
///    init window (gfp.rs — the kernel_init_freeable opening is AFTER
///    the slab init; recorded).
/// 2. `alloc_gfp = (flags | __GFP_NOWARN | __GFP_NORETRY) &
///    ~__GFP_NOFAIL` (:3466); the `DIRECT_RECLAIM && order > min-order`
///    → `| __GFP_NOMEMALLOC & ~__GFP_RECLAIM` (:3468-3469) — under the
///    boot mask DIRECT_RECLAIM (0x400) is cleared → the branch NEVER
///    fires during the slice's window (recorded; modeled faithfully —
///    the condition is computed from the actual alloc_gfp).
/// 3. `alloc_slab_page(alloc_gfp, node, oo, allow_spin)`; on NULL →
///    the min-order fallback: `oo = s->min; alloc_gfp = flags` (the
///    COMPOSED flags — not the NOWARN/NORETRY version) + retry; on NULL
///    → return NULL (:3470-3480). [stat(ORDER_FALLBACK) — SLUB_STATS
///    off → no-op.]
/// 4. `slab->counters = 0` (frozen/inuse/objects zeroed — frozen
///    always false in the slice's flow); `slab->objects =
///    oo_objects(oo)`; `slab->slab_cache = s` (the model: cache_id)
///    (:3482-3490). [kasan_poison_slab/setup_slab_debug/
///    init_slab_obj_exts/alloc_slab_obj_exts_early — no-ops (KASAN/
///    SLUB_DEBUG/SLAB_OBJ_EXT off).]
/// 5. `account_slab(slab, order, s, flags, alloc_flags)` (:3501 —
///    memcg off → the vmstat delta ONLY).
///
/// The model returns the [`SlabAlloc`] (base pfn + the order/objects
/// used) or None (the allocation failed — the caller's min-order
/// fallback is already inside; None = both attempts exhausted).
#[allow(clippy::too_many_arguments)]
pub fn allocate_slab(
    model: &mut BuddyObjModel<'_>,
    vmstat: &mut SlabVmstat,
    cache_id: u32,
    s: &KmemCache,
    gfp: u32,
    gfp_allowed_mask: u32,
    alloc_flags: u32,
    node: i32,
    zonelist: &[usize],
) -> Result<Option<SlabAlloc>, SlabError> {
    let allow_spin = alloc_flags_allow_spinning(alloc_flags);
    let mut oo = s.oo;

    // (The retired MAX_BACKING_ORDER preflight, M-B.22: no order
    // bound precedes the buddy call — upstream bounds oo-orders in
    // calculate_order via slub_max_order = 3, the buddy bounds the
    // order, and the insert checks the page block against the page
    // window. There is nothing to preflight before the page exists.)

    // 1. the flags composition (slub.c:3459-3461).
    let mut flags = gfp & gfp_allowed_mask;
    flags |= s.allocflags;

    // 2. the alloc_gfp composition (slub.c:3466-3469).
    let mut alloc_gfp = (flags | gfp::GFP_NOWARN | gfp::GFP_NORETRY) & !gfp::GFP_NOFAIL;
    if (alloc_gfp & gfp::GFP_DIRECT_RECLAIM) != 0 && oo.oo_order() > s.min.oo_order() {
        alloc_gfp = (alloc_gfp | gfp::GFP_NOMEMALLOC) & !gfp::GFP_RECLAIM;
    }

    // 3. the allocation + the min-order fallback (slub.c:3470-3480).
    let mut pfn = alloc_slab_page(model, zonelist, alloc_gfp, node, &oo, allow_spin)?;
    if pfn.is_none() {
        oo = s.min;
        pfn = alloc_slab_page(model, zonelist, flags, node, &oo, allow_spin)?;
    }
    let Some(base_pfn) = pfn else {
        return Ok(None);
    };

    // 4. the slab initialization (slub.c:3482-3490). The record init
    // zeroes the slab's page block in the page window (the bytes ARE
    // the block — slab_address, :3495); if it fails (geometry fit /
    // freepointer placement / duplicate claim / window coverage) the
    // just-allocated buddy page is returned first — the failure
    // unwinds with no live record, no vmstat delta and no leaked
    // page.
    let objects = oo.oo_objects();
    if let Err(e) = crate::slabmem::init_slab(
        model,
        base_pfn,
        cache_id,
        oo.oo_order(),
        objects,
        s.size,
        s.offset,
    ) {
        model.free_page(base_pfn, oo.oo_order())?;
        return Err(e);
    }

    // 5. account_slab (slub.c:3419-3429 — memcg off → vmstat only).
    vmstat.account(s, oo.oo_order());

    Ok(Some(SlabAlloc {
        base_pfn,
        order: oo.oo_order(),
        objects,
    }))
}

// ---------------------------------------------------------------------------
// alloc_from_new_slab (slub.c:4484-4529).
// ---------------------------------------------------------------------------

/// `alloc_from_new_slab(s, slab, p, count, allow_spin)` (slub.c:4484-
/// 4529) — take `count` objects from a fresh slab, set `inuse`, chain
/// the rest onto the freelist, add the slab to the node partial list
/// (unless fully taken), and bump the node counters.
///
/// The baseline flow (cited):
/// 1. `count >= slab->objects` → `needs_add_partial = false; count =
///    slab->objects` (:4494-4498 — a fully-taken slab is FULL, not
///    partial; "slab->inuse is 0 on a new slab").
/// 2. `init_slab_obj_iter` + the take loop (`p[allocated] =
///    next_slab_obj(...)`) (:4500-4505).
/// 3. `slab->inuse = count; build_slab_freelist(s, slab, &iter)`
///    (:4506-4507 — the iterator shared: its position is `count` after
///    the takes).
/// 4. `needs_add_partial` → the `n->list_lock` + `add_partial(n, slab,
///    ADD_TO_HEAD)` (:4509-4524). [The single-threaded trylock always
///    succeeds → the discard path (`free_new_slab_nolock`, return 0)
///    is DEAD — recorded.]
/// 5. `inc_slabs_node(s, slab_nid(slab), slab->objects)` (:4526).
///
/// The model: `out` = the address buffer (the baseline's `p[]`); the
/// partial list = the [`NodeLists`] `slab_list` chain (B4b).
pub fn alloc_from_new_slab(
    model: &mut BuddyObjModel<'_>,
    lists: &mut NodeLists,
    s: &KmemCache,
    base_pfn: u64,
    out: &mut [u64],
    count: u32,
) -> Result<u32, SlabError> {
    let objects = crate::slabmem::objects(model, base_pfn)?;

    // Preflight (failure unwind): validate the `out` capacity BEFORE
    // mutating inuse / the freelist, so a rejected take leaves the
    // fresh slab exactly as allocated (upstream discards the slab on
    // the lock-failure path; the model has no buddy handle here, so
    // it rejects before any mutation). B4b: the partial-list capacity
    // preflight is GONE — the chain lives in the records and the pin's
    // `add_partial` cannot fail (slub.c:3603-3610).
    let mut count = count;
    let clamped = if count >= objects { objects } else { count };
    if clamped as usize > out.len() {
        return Err(SlabError::OutputBufferTooSmall(out.len(), clamped));
    }

    // 1. the partial-list decision.
    let mut needs_add_partial = true;
    if count >= objects {
        needs_add_partial = false;
        count = objects;
    }

    // 2. the take loop — upstream `p[allocated] = next_slab_obj(...)`
    //    (slub.c:4503-4506): each taken object's ctor runs at take
    //    time, in the visit order.
    let mut iter = SlabObjIter::new();
    let stride = s.size;
    let block_len = crate::slabmem::backing_len(model, base_pfn)?;
    let mut allocated = 0u32;
    while allocated < count {
        let obj = iter.next_index();
        if let Some(ctor) = s.ctor {
            let bytes = crate::slabmem::object_bytes_mut(
                &mut model.page_data,
                base_pfn,
                stride,
                obj,
                block_len,
            )?;
            ctor(bytes);
        }
        out[allocated as usize] = object_address(base_pfn, stride, obj);
        allocated += 1;
    }

    // 3. the inuse + the freelist build (build_slab_freelist —
    //    slub.c:3702-3722: every freelist object's ctor runs on its
    //    visit, BEFORE the link lands in the previously visited
    //    object — a ctor can never clobber a chain link).
    crate::slabmem::set_inuse(model, base_pfn, count)?;
    build_slab_freelist(model, base_pfn, &mut iter, count, s.size, s.offset, s.ctor)?;

    // 4. the partial-list add (the lock/discard path recorded dead;
    //    the set_node_partial_state pair rides inside add_partial).
    if needs_add_partial {
        lists.add_partial(model, base_pfn)?;
    }

    // 5. the node counters.
    lists.inc_slabs(objects);

    Ok(allocated)
}

// ---------------------------------------------------------------------------
// __free_slab (slub.c:3522-3537) — the buddy return.
// ---------------------------------------------------------------------------

/// `__free_slab(s, slab, allow_spin)` (slub.c:3522-3537) — the final
/// slab-page return to the buddy.
///
/// The baseline flow (cited): `order = compound_order(page)`;
/// `__slab_clear_pfmemalloc(slab)`; `page->mapping = NULL`;
/// `__ClearPageSlab(page)`; `mm_account_reclaimed_pages(pages)`
/// (include/linux/swap.h:163-166 — the `current->reclaim_state` is
/// NULL outside a reclaim context → a BOOT-TIME NO-OP — recorded);
/// `unaccount_slab(slab, order, s, allow_spin)` (the vmstat minus +
/// `free_slab_obj_exts` — SLAB_OBJ_EXT off → no-op);
/// `free_frozen_pages(page, order)` / `_nolock` (mm/page_alloc.c:
/// 3024-3027 — the `__free_frozen_pages` pcp/buddy chain — the model's
/// `free_page`; single-threaded → allow_spin outcome-equivalent,
/// recorded).
///
/// The model (B4a): the record legs run in the upstream textual order
/// — the order read (the compound mirror), the
/// `__slab_clear_pfmemalloc` + `page->mapping = NULL` pair
/// ([`crate::slabmem::free_record`]), the vmstat unaccount, then the
/// buddy `free_page`. The `__ClearPageSlab` counterpart is the buddy
/// free's OWN leg: `free_pages_prepare`'s `page_has_type` reset
/// (page_alloc.c:1418-1421, model objfree) drops the `PGTY_slab` tag
/// and the flags sanitization clears `SL_partial` — the record
/// teardown needs no separate step (B4a design §7.4: no tombstone).
/// The model's `free_page` failing (an internal-invariant violation
/// upstream cannot hit) after the metadata legs is unobservable on
/// every production path — recorded.
pub fn free_slab(
    model: &mut BuddyObjModel<'_>,
    vmstat: &mut SlabVmstat,
    s: &KmemCache,
    base_pfn: u64,
) -> Result<(), SlabError> {
    // `order = compound_order(page)` (slub.c:3525) — the PG_head
    // gate + the second page's order byte (the __GFP_COMP prep).
    let order = crate::slabmem::order(model, base_pfn)?;

    // [mm_account_reclaimed_pages — boot-time no-op (reclaim_state
    //  NULL — recorded).]
    // __slab_clear_pfmemalloc + page->mapping = NULL (:3528-3529).
    crate::slabmem::free_record(model, base_pfn)?;

    // unaccount_slab (slub.c:3432-3444).
    vmstat.unaccount(s, order);

    // free_frozen_pages — the buddy return (the record's PGTY_slab
    // tag drops in its free_pages_prepare — see above). The
    // W-convention `lru_marked = false` (the slab page was never on
    // the LRU — the M-B.11d-b recorded payload convention).
    model.free_page(base_pfn, order).map_err(SlabError::Buddy)
}
