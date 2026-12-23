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
//! Writable backing: every live side-table entry owns a contiguous
//! run of `1 << order` pages from the [`SlabTable`] chunk pool
//! (exactly `PAGE_SIZE << order` bytes), claimed on `allocate_slab`
//! and released on `free_slab`. Freepointers are stored *in that
//! backing* at `object + s->offset` as a u64 address (slub.c:558-577),
//! not in a side-table shadow array; the index-space
//! `set_freepointer`/`get_freepointer` API translates between object
//! indexes and the stored addresses. The backing bound is
//! [`MAX_BACKING_ORDER`] (3, the reference `slub_max_order` —
//! `PAGE_ALLOC_COSTLY_ORDER`): orders above it fail loud before the
//! buddy is touched, and a post-buddy `insert` failure returns the
//! page to the buddy (failure unwind). The backing bytes are
//! zero-initialised on claim so freepointer reads are deterministic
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

/// `SLAB_CAP` — the side-table capacity (the slab count bound). The
/// init consumption (the §3.13 point 3 profile: the boot caches + the
/// 39 descriptor zalloc slabs + the sheaf-kmalloc slabs + the consumer
/// slabs + the differential scenarios) — fail-loud at the bound.
pub const SLAB_CAP: usize = 128;

/// `CACHE_CAP` — the cache-registry capacity (boot 2 + kmalloc 39 +
/// the consumer caches — fail-loud at the bound).
pub const CACHE_CAP: usize = 64;

/// `NODE_LIST_CAP` — the node partial-list capacity (fail-loud).
pub const NODE_LIST_CAP: usize = 64;

/// `MAX_BACKING_ORDER` — the highest slab order with writable backing.
/// The reference `slub_max_order` is `PAGE_ALLOC_COSTLY_ORDER` (3,
/// geometry.rs `OrderConfig`): `calculate_order` never selects above
/// it, so every `oo` slab fits `PAGE_SIZE << 3`. Orders above it fail
/// loud ([`SlabError::BackingOrderTooLarge`]) before the buddy is
/// touched rather than claiming unbacked storage.
pub const MAX_BACKING_ORDER: u32 = 3;

/// `MAX_SLAB_BYTES` — the largest slab's backing size (`PAGE_SIZE << 3`).
pub const MAX_SLAB_BYTES: usize = 4096 << MAX_BACKING_ORDER;

/// `BACKING_PAGE_CAP` — the backing page-pool capacity. Backing is
/// claimed in contiguous `PAGE_SIZE` chunks from this pool (first-fit,
/// no compaction — the buddy's fragmentation shape in miniature):
/// order-0 slabs use 1 chunk, order-3 slabs 8, so 128 chunks back
/// up to 128 live order-0 slabs (the `SLAB_CAP` bound) or fewer
/// higher-order slabs (the full boot chain peaks at 21 chunks:
/// 9 order-0 + 6 order-1 slabs). Exhaustion is fail-loud
/// ([`SlabError::BackingPoolExhausted`]) before any state changes.
pub const BACKING_PAGE_CAP: usize = 128;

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

/// `alloc_flags_allow_spinning(alloc_flags)` (`mm/slab.h:38-41` —
/// `!(alloc_flags & SLAB_ALLOC_NOLOCK)`).
pub const fn alloc_flags_allow_spinning(alloc_flags: u32) -> bool {
    alloc_flags & SLAB_ALLOC_NOLOCK == 0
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
    /// The side table reached [`SLAB_CAP`].
    SlabTableOverflow,
    /// The cache registry reached [`CACHE_CAP`].
    CacheRegistryOverflow,
    /// A cache id outside the registry (the `get`/`get_mut` bound).
    CacheIdOutOfRange(u32),
    /// The node partial list reached [`NODE_LIST_CAP`].
    NodeListOverflow,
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
    /// A slab order above [`MAX_BACKING_ORDER`] — no writable backing
    /// is claimed for it (fail-loud, before the buddy is touched).
    BackingOrderTooLarge(u32),
    /// A slab geometry whose `objects * stride` exceeds the backing
    /// bytes (`PAGE_SIZE << order`) — the objects would not fit.
    BackingGeometryOverflow(u32, u32, u32),
    /// A freepointer offset outside the object (`offset + 8 > stride`
    /// or unaligned) — `set_freepointer` would write outside it.
    FreepointerOutsideObject(u32, u32),
    /// A write/read into slab backing outside the claimed byte range
    /// (address and byte length).
    BackingOutOfRange(u64, usize),
    /// `alloc_from_new_slab`/`build_slab_freelist` with `inuse`
    /// greater than the slab's `objects` (the upstream subtraction
    /// would underflow).
    InvalidInuse(u32, u32),
    /// `alloc_from_new_slab` with more objects than the caller's
    /// `out` buffer holds (upstream `p[]` is caller-sized).
    OutputBufferTooSmall(usize, u32),
    /// No contiguous run of `num_chunks` free backing pages (the
    /// pool is exhausted or fragmented).
    BackingPoolExhausted(u32),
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
    /// The `deferred_percpu_work.objects` queue reached its bound.
    DeferredQueueOverflow,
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
// The slab side table (§3.13 point 8 — keyed by the base pfn; the
// struct-page counterpart is the pfn-level state).
// ---------------------------------------------------------------------------

/// The slab-metadata entry (the `struct slab` state — §3.12 point 7:
/// the slab_cache/freelist/inuse/objects counters in a side table
/// keyed by the base pfn, NOT a struct-page view).
#[derive(Clone, Copy, Debug)]
pub struct SlabEntry {
    /// The slot in use (the tombstone discipline — the slots are
    /// reused; the node lists reference the STABLE base pfn).
    pub allocated: bool,
    /// `base_pfn` — the buddy allocation's first pfn.
    pub base_pfn: u64,
    /// The cache id (the [`CacheRegistry`] index — the baseline's
    /// `slab->slab_cache` pointer counterpart).
    pub cache_id: u32,
    /// The slab order (the `compound_order(page)` counterpart —
    /// `__free_slab` reads it; the oo or the min-fallback order).
    pub order: u32,
    /// `slab->objects` — the object count (`oo_objects(oo)`).
    pub objects: u32,
    /// `slab->inuse` — the in-use object count (the `counters` field).
    pub inuse: u32,
    /// `slab->frozen` — ALWAYS false in the slice's flow (the baseline
    /// sets it only on the debug consistency-failure path, slub.c:1786;
    /// `allocate_slab`'s `counters = 0` initializes it false — the
    /// sheaf-era ownership replaced the frozen semantics).
    pub frozen: bool,
    /// The node-partial-list membership (`SL_partial` — the list state).
    pub on_partial: bool,
    /// The pfmemalloc state (`page_is_pfmemalloc` — normally false;
    /// `__slab_clear_pfmemalloc` on free).
    pub pfmemalloc: bool,
    /// `slab->freelist` — the freelist HEAD as an object index (-1 =
    /// NULL). The baseline stores the head ADDRESS (inside the
    /// first-free-object linkage); the index space reproduces the
    /// observable chain ORDER exactly. The chain links themselves
    /// live in [`SlabTable::backing`] at `object + offset`.
    pub freelist_head: i32,
    /// `s->size` — the object stride (the byte distance between
    /// consecutive objects in the backing).
    pub stride: u32,
    /// `s->offset` — the freepointer offset within an object
    /// (slub.c:558-577; `offset + 8 <= stride`).
    pub offset: u32,
    /// The first backing-pool chunk owned by this slab.
    pub chunk_start: u16,
    /// The number of backing-pool chunks (`1 << order`).
    pub num_chunks: u16,
}

impl SlabEntry {
    /// The zeroed entry (the side-table initial state).
    pub const ZERO: SlabEntry = SlabEntry {
        allocated: false,
        base_pfn: 0,
        cache_id: 0,
        order: 0,
        objects: 0,
        inuse: 0,
        frozen: false,
        on_partial: false,
        pfmemalloc: false,
        freelist_head: -1,
        stride: 0,
        offset: 0,
        chunk_start: 0,
        num_chunks: 0,
    };
}

/// The slab side table — `[SlabEntry; SLAB_CAP]` with the tombstone
/// slot discipline (the node lists reference the stable base pfns).
/// Writable object storage lives in the chunk pool: each allocated
/// entry owns a contiguous run of `num_chunks` `PAGE_SIZE` chunks,
/// exactly `PAGE_SIZE << order` bytes. A tombstone's chunks are
/// zeroed and released, so no stale object bytes are observable
/// through a freed or reused slot.
#[derive(Clone, Copy, Debug)]
pub struct SlabTable {
    entries: [SlabEntry; SLAB_CAP],
    /// The backing page pool (see [`BACKING_PAGE_CAP`]). One flat
    /// array so a slab's backing (a contiguous chunk run) is one
    /// contiguous slice — the `ctor`/`setup_object` in-place window
    /// (slub.c:2800-2803 runs the ctor on the object directly).
    pub chunks: [u8; (PAGE_SIZE as usize) * BACKING_PAGE_CAP],
    /// Chunk ownership: `u16::MAX` = free, else the owning slot.
    pub chunk_owner: [u16; BACKING_PAGE_CAP],
    /// The high-water mark (the slots 0..count; the freed slots are
    /// tombstones, reused by insert).
    count: usize,
}

impl SlabTable {
    /// The empty table (all chunks free).
    pub const fn new() -> Self {
        Self {
            entries: [SlabEntry::ZERO; SLAB_CAP],
            chunks: [0u8; (PAGE_SIZE as usize) * BACKING_PAGE_CAP],
            chunk_owner: [u16::MAX; BACKING_PAGE_CAP],
            count: 0,
        }
    }

    /// The backing byte length of a slot (`PAGE_SIZE << order`).
    pub fn backing_len_of(&self, idx: usize) -> Result<u32, SlabError> {
        Ok((self.entry(idx)?.num_chunks as u32) * PAGE_SIZE)
    }

    /// The number of free backing chunks.
    pub fn free_chunks(&self) -> usize {
        self.chunk_owner.iter().filter(|&&o| o == u16::MAX).count()
    }

    /// Find a contiguous run of `num_chunks` free chunks (first-fit).
    fn find_chunk_run(&self, num_chunks: usize) -> Option<usize> {
        if num_chunks == 0 || num_chunks > BACKING_PAGE_CAP {
            return None;
        }
        let mut run = 0usize;
        for (i, &owner) in self.chunk_owner.iter().enumerate() {
            if owner == u16::MAX {
                run += 1;
                if run == num_chunks {
                    return Some(i + 1 - num_chunks);
                }
            } else {
                run = 0;
            }
        }
        None
    }

    /// Read/write one backing byte of a slot at byte offset `off`
    /// (chunk-translated into the flat pool; caller bounds-checked
    /// against `backing_len_of`).
    fn backing_byte(&self, idx: usize, off: usize) -> u8 {
        let e = &self.entries[idx];
        self.chunks[e.chunk_start as usize * (PAGE_SIZE as usize) + off]
    }
    fn backing_byte_mut(&mut self, idx: usize, off: usize, value: u8) {
        let e = &self.entries[idx];
        self.chunks[e.chunk_start as usize * (PAGE_SIZE as usize) + off] = value;
    }

    /// The live backing bytes of object `obj` (its whole stride) —
    /// the `setup_object` in-place window: upstream `s->ctor(object)`
    /// (slub.c:2802) mutates the object where it lives. Fail-loud if
    /// the object exceeds the entry's claimed backing.
    pub fn object_bytes_mut(&mut self, idx: usize, obj: u32) -> Result<&mut [u8], SlabError> {
        let e = self.entry(idx)?;
        let off = obj as usize * e.stride as usize;
        let len = e.stride as usize;
        if off + len > (e.num_chunks as usize) * (PAGE_SIZE as usize) {
            return Err(SlabError::BackingOutOfRange(
                object_address(e.base_pfn, e.stride, obj),
                len,
            ));
        }
        let start = e.chunk_start as usize * (PAGE_SIZE as usize) + off;
        Ok(&mut self.chunks[start..start + len])
    }
}

impl Default for SlabTable {
    fn default() -> Self {
        Self::new()
    }
}

impl SlabTable {
    /// The allocated-entry count.
    pub fn len(&self) -> usize {
        self.entries.iter().filter(|e| e.allocated).count()
    }

    /// Whether the table holds no allocated entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The high-water mark (the slot bound reached by insert).
    pub fn slots_used(&self) -> usize {
        self.count
    }

    /// Insert a slab entry (the `allocate_slab` side) and claim its
    /// writable backing (`PAGE_SIZE << order` zeroed bytes). Fail-loud:
    /// the order bound, the geometry fit, the freepointer placement,
    /// the capacity, a duplicate base pfn, or `objects` beyond the
    /// bound. On failure no slot or backing is touched. Returns the
    /// slot index.
    pub fn insert(
        &mut self,
        base_pfn: u64,
        cache_id: u32,
        order: u32,
        objects: u32,
        stride: u32,
        offset: u32,
    ) -> Result<usize, SlabError> {
        if objects as usize > MAX_OBJS_PER_SLAB {
            return Err(SlabError::ObjectsOverflow(objects));
        }
        if order > MAX_BACKING_ORDER {
            return Err(SlabError::BackingOrderTooLarge(order));
        }
        if stride == 0 || !offset.is_multiple_of(8) || offset as u64 + 8 > stride as u64 {
            return Err(SlabError::FreepointerOutsideObject(offset, stride));
        }
        let bytes = (PAGE_SIZE as u64) << order;
        let needed = (objects as u64).checked_mul(stride as u64);
        if needed.is_none() || needed.unwrap() > bytes {
            return Err(SlabError::BackingGeometryOverflow(order, objects, stride));
        }
        // The slot: reuse a tombstone, else append.
        let mut slot = None;
        for i in 0..self.count {
            if !self.entries[i].allocated {
                slot = Some(i);
                break;
            }
        }
        let (idx, appended) = match slot {
            Some(i) => (i, false),
            None => {
                if self.count >= SLAB_CAP {
                    return Err(SlabError::SlabTableOverflow);
                }
                (self.count, true)
            }
        };
        // The duplicate-pfn invariant (a pfn double-allocation is a
        // model violation — fail-loud).
        for i in 0..self.count {
            if self.entries[i].allocated && self.entries[i].base_pfn == base_pfn {
                return Err(SlabError::DuplicatePfn(base_pfn));
            }
        }
        // Claim the backing chunk run before mutating the entry, so
        // a pool failure leaves no slot consumed. Fresh model
        // storage is zeroed so freepointer reads before
        // build_slab_freelist are deterministic (upstream pages are
        // unspecified — see the module documentation).
        let num_chunks = 1usize << order;
        let chunk_start = self
            .find_chunk_run(num_chunks)
            .ok_or(SlabError::BackingPoolExhausted(num_chunks as u32))?;
        for c in chunk_start..chunk_start + num_chunks {
            let z = c * (PAGE_SIZE as usize);
            for b in &mut self.chunks[z..z + (PAGE_SIZE as usize)] {
                *b = 0;
            }
            self.chunk_owner[c] = idx as u16;
        }
        self.entries[idx] = SlabEntry {
            allocated: true,
            base_pfn,
            cache_id,
            order,
            objects,
            inuse: 0,
            frozen: false,
            on_partial: false,
            pfmemalloc: false,
            freelist_head: -1,
            stride,
            offset,
            chunk_start: chunk_start as u16,
            num_chunks: num_chunks as u16,
        };
        if appended {
            self.count += 1;
        }
        Ok(idx)
    }

    /// The slot index of the allocated entry with `base_pfn`.
    pub fn find_by_pfn(&self, base_pfn: u64) -> Result<usize, SlabError> {
        for i in 0..self.count {
            let e = &self.entries[i];
            if e.allocated && e.base_pfn == base_pfn {
                return Ok(i);
            }
        }
        Err(SlabError::SlabNotFound(base_pfn))
    }

    /// The `virt_to_slab` analogue (slub.c:6706 — the object address →
    /// the slab): the address's pfn within an allocated entry's range
    /// `[base_pfn, base_pfn + (1 << order))`.
    pub fn find_by_addr(&self, addr: u64) -> Result<usize, SlabError> {
        let pfn = addr >> PAGE_SHIFT;
        for i in 0..self.count {
            let e = &self.entries[i];
            if !e.allocated {
                continue;
            }
            let pages = 1u64 << e.order;
            if pfn >= e.base_pfn && pfn < e.base_pfn + pages {
                return Ok(i);
            }
        }
        Err(SlabError::SlabNotFound(addr))
    }

    /// The entry accessor (fail-loud on a bad slot).
    pub fn entry(&self, idx: usize) -> Result<&SlabEntry, SlabError> {
        if idx >= self.count || !self.entries[idx].allocated {
            return Err(SlabError::TableEmpty);
        }
        Ok(&self.entries[idx])
    }

    /// The mutable entry accessor.
    pub fn entry_mut(&mut self, idx: usize) -> Result<&mut SlabEntry, SlabError> {
        if idx >= self.count || !self.entries[idx].allocated {
            return Err(SlabError::TableEmpty);
        }
        Ok(&mut self.entries[idx])
    }

    /// Remove the entry (the tombstone — the slot is reused; the node
    /// lists reference the stable base pfn, not the slot). The
    /// backing chunks are zeroed and released, so a freed slab's
    /// object bytes are not observable through the slot.
    pub fn remove(&mut self, idx: usize) -> Result<(), SlabError> {
        let (start, num) = {
            let e = self.entry(idx)?;
            (e.chunk_start as usize, e.num_chunks as usize)
        };
        for c in start..start + num {
            let z = c * (PAGE_SIZE as usize);
            for b in &mut self.chunks[z..z + (PAGE_SIZE as usize)] {
                *b = 0;
            }
            self.chunk_owner[c] = u16::MAX;
        }
        let e = self.entry_mut(idx)?;
        *e = SlabEntry::ZERO;
        Ok(())
    }

    /// The object-index bound check (the freelist ops).
    fn check_obj(&self, idx: usize, obj: u32) -> Result<(), SlabError> {
        let e = self.entry(idx)?;
        if obj >= e.objects || obj as usize >= MAX_OBJS_PER_SLAB {
            return Err(SlabError::ObjectIndexOutOfRange(obj));
        }
        Ok(())
    }

    /// The backing byte offset of object `obj`'s freepointer slot
    /// (`obj * stride + offset` — slub.c:569-577). Fail-loud on a bad
    /// object or a slot outside the claimed backing.
    fn freepointer_byte_offset(&self, idx: usize, obj: u32) -> Result<usize, SlabError> {
        self.check_obj(idx, obj)?;
        let e = self.entry(idx)?;
        let off = (obj as usize)
            .checked_mul(e.stride as usize)
            .and_then(|o| o.checked_add(e.offset as usize))
            .ok_or(SlabError::BackingOutOfRange(
                object_address(e.base_pfn, e.stride, obj),
                8,
            ))?;
        if off + 8 > (e.num_chunks as usize) * (PAGE_SIZE as usize) {
            return Err(SlabError::BackingOutOfRange(
                object_address(e.base_pfn, e.stride, obj),
                8,
            ));
        }
        Ok(off)
    }

    /// `set_freepointer(s, object, fp)` (slub.c:569-577 — the baseline
    /// writes `fp` (an ADDRESS) at `object + s->offset`; FREELIST_
    /// HARDENED off → no BUG_ON, the encode is the identity). The
    /// model writes the address of object `next_idx` (or 0 for NULL,
    /// -1) into the slab's backing at that slot.
    pub fn set_freepointer(
        &mut self,
        idx: usize,
        obj: u32,
        next_idx: i32,
    ) -> Result<(), SlabError> {
        let off = self.freepointer_byte_offset(idx, obj)?;
        let value: u64 = if next_idx < 0 {
            0
        } else {
            if next_idx as u32 >= self.entry(idx)?.objects {
                return Err(SlabError::ObjectIndexOutOfRange(next_idx as u32));
            }
            let e = self.entry(idx)?;
            object_address(e.base_pfn, e.stride, next_idx as u32)
        };
        for (i, b) in value.to_le_bytes().iter().enumerate() {
            self.backing_byte_mut(idx, off + i, *b);
        }
        Ok(())
    }

    /// `get_freepointer(s, object)` (slub.c:558-566 — the baseline
    /// reads `*(object + s->offset)`, the decode the identity;
    /// FREELIST_HARDENED off). The model reads the stored address
    /// from the backing and converts it back to an object index
    /// (0 = NULL → -1; a stored address that is not a stride-aligned
    /// object of this slab is fail-loud).
    pub fn get_freepointer(&self, idx: usize, obj: u32) -> Result<i32, SlabError> {
        let off = self.freepointer_byte_offset(idx, obj)?;
        let mut buf = [0u8; 8];
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.backing_byte(idx, off + i);
        }
        let value = u64::from_le_bytes(buf);
        if value == 0 {
            return Ok(-1);
        }
        let e = self.entry(idx)?;
        let next = object_index(e.base_pfn, e.stride, value)?;
        if next >= e.objects {
            return Err(SlabError::ObjectIndexOutOfRange(next));
        }
        Ok(next as i32)
    }

    /// Write `data` into the slab backing at kernel address `addr`
    /// (the `slab_address`-based object address — the consumer's
    /// dereference). Fail-loud, and atomic: a range outside the
    /// owning slab's claimed backing changes nothing.
    pub fn write_bytes(&mut self, addr: u64, data: &[u8]) -> Result<(), SlabError> {
        let idx = self.find_by_addr(addr)?;
        let e = self.entry(idx)?;
        let base_off = addr - slab_address(e.base_pfn);
        let end = base_off
            .checked_add(data.len() as u64)
            .ok_or(SlabError::BackingOutOfRange(addr, data.len()))?;
        if end > (e.num_chunks as u64) * (PAGE_SIZE as u64) {
            return Err(SlabError::BackingOutOfRange(addr, data.len()));
        }
        for (i, b) in data.iter().enumerate() {
            self.backing_byte_mut(idx, base_off as usize + i, *b);
        }
        Ok(())
    }

    /// Read `buf.len()` bytes from the slab backing at kernel address
    /// `addr` into `buf`. Fail-loud, and atomic: an out-of-range read
    /// leaves `buf` untouched.
    pub fn read_into(&self, addr: u64, buf: &mut [u8]) -> Result<(), SlabError> {
        let idx = self.find_by_addr(addr)?;
        let e = self.entry(idx)?;
        let base_off = addr - slab_address(e.base_pfn);
        let end = base_off
            .checked_add(buf.len() as u64)
            .ok_or(SlabError::BackingOutOfRange(addr, buf.len()))?;
        if end > (e.num_chunks as u64) * (PAGE_SIZE as u64) {
            return Err(SlabError::BackingOutOfRange(addr, buf.len()));
        }
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.backing_byte(idx, base_off as usize + i);
        }
        Ok(())
    }

    /// Whether `addr` lies inside a live slab's claimed backing.
    pub fn is_backed(&self, addr: u64) -> bool {
        self.find_by_addr(addr).is_ok()
    }

    /// The freelist head get (the `slab->freelist` counterpart).
    pub fn freelist_head(&self, idx: usize) -> Result<i32, SlabError> {
        Ok(self.entry(idx)?.freelist_head)
    }

    /// The freelist head set.
    pub fn set_freelist_head(&mut self, idx: usize, head: i32) -> Result<(), SlabError> {
        self.entry_mut(idx)?.freelist_head = head;
        Ok(())
    }

    /// `get_freelist_nofreeze(s, slab, &count)` (slub.c:4448-4465 —
    /// the cmpxchg-detach of the WHOLE chain: `new.freelist = NULL`,
    /// `new.inuse = objects`; `count = old.objects - old.inuse`; the
    /// VM_WARN_ON_ONCE(new.frozen) never fires — frozen always false).
    /// The model: the single-threaded read-modify-write (the cmpxchg/
    /// lock discipline is outcome-inert — recorded). Returns
    /// (head, count).
    pub fn freelist_detach(&mut self, idx: usize) -> Result<(i32, u32), SlabError> {
        let e = self.entry_mut(idx)?;
        let head = e.freelist_head;
        let count = e.objects - e.inuse;
        e.freelist_head = -1;
        e.inuse = e.objects;
        Ok((head, count))
    }

    /// The inuse set (`alloc_from_new_slab`: `slab->inuse = count`).
    pub fn set_inuse(&mut self, idx: usize, inuse: u32) -> Result<(), SlabError> {
        self.entry_mut(idx)?.inuse = inuse;
        Ok(())
    }

    /// The partial-membership set.
    pub fn set_on_partial(&mut self, idx: usize, on: bool) -> Result<(), SlabError> {
        self.entry_mut(idx)?.on_partial = on;
        Ok(())
    }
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
/// slub.c:458-468: `nr_partial` + the `partial` list; the
/// `inc_slabs_node`/`dec_slabs_node` counters slub.c:1711-1722 — the
/// SLUB_DEBUG=y COMPILED variant: `n->nr_slabs++` / `n->total_objects
/// += objects`). The list entries: the STABLE base pfns (the side-table
/// slots are tombstone-reused). Single node → one NodeLists (node 0).
#[derive(Clone, Copy, Debug)]
pub struct NodeLists {
    partial: [u64; NODE_LIST_CAP],
    partial_len: usize,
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
            partial: [0; NODE_LIST_CAP],
            partial_len: 0,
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
    /// `add_partial(n, slab, ADD_TO_HEAD)` (slub.c:3612+ — the list
    /// head insertion under `n->list_lock` IRQ-save).
    pub fn add_partial(&mut self, base_pfn: u64) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = (|| {
            if self.partial_len >= NODE_LIST_CAP {
                return Err(SlabError::NodeListOverflow);
            }
            for i in (0..self.partial_len).rev() {
                self.partial[i + 1] = self.partial[i];
            }
            self.partial[0] = base_pfn;
            self.partial_len += 1;
            Ok(())
        })();
        self.unlock_irqrestore(saved)?;
        result
    }

    /// `add_partial(n, slab, ADD_TO_TAIL)` (slub.c:3602-3610 — the
    /// `__add_partial` TAIL mode; the `__slab_free`/`__slab_try_return_
    /// freelist` re-add + the `__refill_objects_node` splice tail —
    /// c.2), under `n->list_lock` IRQ-save.
    pub fn add_partial_tail(&mut self, base_pfn: u64) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = (|| {
            if self.partial_len >= NODE_LIST_CAP {
                return Err(SlabError::NodeListOverflow);
            }
            self.partial[self.partial_len] = base_pfn;
            self.partial_len += 1;
            Ok(())
        })();
        self.unlock_irqrestore(saved)?;
        result
    }

    /// The partial-list HEAD-prefix removal (the `list_bulk_move_tail`
    /// collection move — `get_partial_node_bulk` slub.c:3820-3887 moves
    /// the visited `[first..last]` range off `n->partial` onto
    /// `pc->slabs`; the scan is HEAD-order, so the visited range is the
    /// list prefix). The removed entries are returned in list order.
    /// c.2.
    pub fn detach_partial_prefix(
        &mut self,
        count: usize,
    ) -> Result<[u64; NODE_LIST_CAP], SlabError> {
        let saved = self.lock_irqsave()?;
        let result = (|| {
            if count > self.partial_len {
                return Err(SlabError::NodeListOverflow);
            }
            let mut out = [0u64; NODE_LIST_CAP];
            out[..count].copy_from_slice(&self.partial[..count]);
            for i in count..self.partial_len {
                self.partial[i - count] = self.partial[i];
            }
            self.partial_len -= count;
            Ok(out)
        })();
        self.unlock_irqrestore(saved)?;
        result
    }

    /// `list_del(&slab->slab_list)` — the partial removal (the
    /// get_from_partial/refill detach — c.2/c.3), under
    /// `n->list_lock` IRQ-save.
    pub fn remove_partial(&mut self, base_pfn: u64) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = (|| {
            let mut pos = None;
            for i in 0..self.partial_len {
                if self.partial[i] == base_pfn {
                    pos = Some(i);
                    break;
                }
            }
            let p = pos.ok_or(SlabError::SlabNotFound(base_pfn))?;
            for i in p..self.partial_len - 1 {
                self.partial[i] = self.partial[i + 1];
            }
            self.partial_len -= 1;
            Ok(())
        })();
        self.unlock_irqrestore(saved)?;
        result
    }

    /// Replace the whole partial list (the
    /// `__kmem_cache_do_shrink` splice rebuild — one lock hold).
    pub fn rebuild_partial(&mut self, new_list: &[u64]) -> Result<(), SlabError> {
        let saved = self.lock_irqsave()?;
        let result = (|| {
            if new_list.len() > NODE_LIST_CAP {
                return Err(SlabError::NodeListOverflow);
            }
            self.partial[..new_list.len()].copy_from_slice(new_list);
            self.partial_len = new_list.len();
            Ok(())
        })();
        self.unlock_irqrestore(saved)?;
        result
    }

    /// The partial-list length (`n->nr_partial` counterpart — the
    /// baseline's nr_partial tracks the list length).
    pub fn partial_len(&self) -> usize {
        self.partial_len
    }

    /// The partial-list entry at `i` (0 = the HEAD — the ADD_TO_HEAD
    /// order).
    pub fn partial_at(&self, i: usize) -> Result<u64, SlabError> {
        if i >= self.partial_len {
            return Err(SlabError::SlabNotFound(0));
        }
        Ok(self.partial[i])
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
/// fail-loud overflow follows the [`crate::slab::SlabTable`]/page-state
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
    /// the ctor runs IN PLACE via `SlabTable::object_bytes_mut` at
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
    table: &mut SlabTable,
    idx: usize,
    iter: &mut SlabObjIter,
    inuse: u32,
    ctor: Option<fn(&mut [u8])>,
) -> Result<(), SlabError> {
    let objects = table.entry(idx)?.objects;
    if inuse > objects {
        return Err(SlabError::InvalidInuse(inuse, objects));
    }
    let nr = objects - inuse;
    if nr == 0 {
        table.set_freelist_head(idx, -1)?;
        return Ok(());
    }
    let mut cur = iter.next_index();
    if let Some(ctor) = ctor {
        ctor(table.object_bytes_mut(idx, cur)?);
    }
    table.set_freelist_head(idx, cur as i32)?;
    for _ in 1..nr {
        let next = iter.next_index();
        if let Some(ctor) = ctor {
            ctor(table.object_bytes_mut(idx, next)?);
        }
        table.set_freepointer(idx, cur, next as i32)?;
        cur = next;
    }
    table.set_freepointer(idx, cur, -1)?;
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
    let ac = model.prepare_alloc_context(gfp);
    // The get_page_from_freelist alloc_flags parameter = 0 (the slab
    // path sets no ALLOC_NOFRAGMENT — the page allocator's internal
    // flag; the M-B.12 exercise precedent).
    model
        .get_page_from_freelist(zonelist, order, 0, &ac)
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
    table: &mut SlabTable,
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

    // Backing preflight: an order above MAX_BACKING_ORDER cannot be
    // backed, so fail before touching the buddy (no page to unwind).
    // The min-order fallback is likewise checked after a NULL first
    // attempt below, before its buddy call.
    if oo.oo_order() > MAX_BACKING_ORDER {
        return Err(SlabError::BackingOrderTooLarge(oo.oo_order()));
    }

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
        if oo.oo_order() > MAX_BACKING_ORDER {
            return Err(SlabError::BackingOrderTooLarge(oo.oo_order()));
        }
        pfn = alloc_slab_page(model, zonelist, flags, node, &oo, allow_spin)?;
    }
    let Some(base_pfn) = pfn else {
        return Ok(None);
    };

    // 4. the slab initialization (slub.c:3482-3490). The insert claims
    // the writable backing; if it fails (geometry fit / freepointer
    // placement / table capacity) the just-allocated buddy page is
    // returned first — the failure unwinds with no side table entry,
    // no vmstat delta and no leaked page.
    let objects = oo.oo_objects();
    if let Err(e) = table.insert(base_pfn, cache_id, oo.oo_order(), objects, s.size, s.offset) {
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
/// partial list = the [`NodeLists`] (the stable base pfns).
pub fn alloc_from_new_slab(
    table: &mut SlabTable,
    lists: &mut NodeLists,
    s: &KmemCache,
    base_pfn: u64,
    out: &mut [u64],
    count: u32,
) -> Result<u32, SlabError> {
    let idx = table.find_by_pfn(base_pfn)?;
    let objects = table.entry(idx)?.objects;

    // Preflight (failure unwind): validate the `out` capacity and the
    // partial-list capacity BEFORE mutating inuse / the freelist, so
    // a rejected take leaves the fresh slab exactly as allocated
    // (upstream discards the slab on the lock-failure path; the model
    // has no buddy handle here, so it rejects before any mutation).
    let mut count = count;
    let clamped = if count >= objects { objects } else { count };
    if clamped as usize > out.len() {
        return Err(SlabError::OutputBufferTooSmall(out.len(), clamped));
    }
    if clamped < objects && lists.partial_len() >= NODE_LIST_CAP {
        return Err(SlabError::NodeListOverflow);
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
    let mut allocated = 0u32;
    while allocated < count {
        let obj = iter.next_index();
        if let Some(ctor) = s.ctor {
            ctor(table.object_bytes_mut(idx, obj)?);
        }
        out[allocated as usize] = object_address(base_pfn, stride, obj);
        allocated += 1;
    }

    // 3. the inuse + the freelist build (build_slab_freelist —
    //    slub.c:3702-3722: every freelist object's ctor runs on its
    //    visit, BEFORE the link lands in the previously visited
    //    object — a ctor can never clobber a chain link).
    table.set_inuse(idx, count)?;
    build_slab_freelist(table, idx, &mut iter, count, s.ctor)?;

    // 4. the partial-list add (the lock/discard path recorded dead).
    if needs_add_partial {
        lists.add_partial(base_pfn)?;
        table.set_on_partial(idx, true)?;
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
/// The model: the side-table entry clear (the page-metadata steps —
/// recorded) + the vmstat unaccount + the buddy `free_page` (the
/// W-convention `lru_marked = false` — the slab page was never on the
/// LRU; the M-B.11d-b recorded payload convention).
pub fn free_slab(
    model: &mut BuddyObjModel<'_>,
    table: &mut SlabTable,
    vmstat: &mut SlabVmstat,
    s: &KmemCache,
    base_pfn: u64,
) -> Result<(), SlabError> {
    let idx = table.find_by_pfn(base_pfn)?;
    let order = table.entry(idx)?.order;

    // [__slab_clear_pfmemalloc / page->mapping = NULL / __ClearPageSlab
    //  — the page-metadata steps → the model's entry clear below
    //  (recorded). mm_account_reclaimed_pages — boot-time no-op
    //  (reclaim_state NULL — recorded).]
    //
    // Failure atomicity: the buddy return runs first, so a buddy
    // error leaves the entry, its backing and the vmstat untouched
    // (upstream's free_frozen_pages does not fail; the model's
    // free_page can, and must not strand a half-freed slab).
    model.free_page(base_pfn, order)?;

    // unaccount_slab (slub.c:3432-3444).
    vmstat.unaccount(s, order);

    // The side-table entry clear (the tombstone + backing release).
    table.remove(idx)?;

    Ok(())
}
