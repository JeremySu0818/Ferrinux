// SPDX-License-Identifier: GPL-2.0-only
//! M-B.22 — the vmap_area allocator (design
//! `docs/design/vmap-area-allocator.md`).
//!
//! The `mm/vmalloc.c` v7.3.9 pool-based allocator: the per-node
//! size-segregated `vmap_pool[MAX_VA_SIZE_PAGES]`, the per-node
//! busy/lazy `rb_list`s, the global `free_vmap_area_root` fallback and
//! the `vn_id`-encoded node affinity (`va->flags`).
//!
//! # Unit coverage (the design §6 decomposition)
//!
//! - **22b (this pass)**: the state (the arena reuses
//!   [`va_heap::Heap`]/[`va_heap::VaHeads`]), the `vn_id` codecs
//!   (:1029-1067), `va_size` (:1071), the node geometry (:993-1006),
//!   the pool family (`size_to_va_pool` :1932 / `node_pool_add_va`
//!   :1943 / `node_pool_del_va` :1961 / `node_alloc` :2004) and the
//!   substrate list ops (reused from [`va_heap`]).
//! - **22c**: the search + split + `alloc_vmap_area`/`free_vmap_area`.
//! - **22d**: the lazy-free/purge/decay choreography + the find
//!   cycles.
//!
//! # Seams (design §5 — the scripted, single-threaded model)
//!
//! `cpu` is a parameter (`raw_smp_processor_id`); the qspinlocks are
//! no-ops (no ordering claim); `WARN_ON_ONCE`/`BUG_ON` are recorded
//! counters (BUG_ON = fail-loud panic — the corpus must never fire
//! one); the workqueue/TLB/notifier interactions land in 22d as
//! scripted steps.

use crate::va_heap::{self, VaCache, VaHeads};
use crate::{VmapArea, VmapAugment};
use rbtree::{RbTree, NODE_NONE};

/// `PAGE_SIZE` (the allocator's unit).
pub const PAGE_SIZE: u64 = 4096;

/// The x86_64 4-level-paging `VMALLOC_START` ≡ `__VMALLOC_BASE_L4`
/// (pgtable_64_types.h:107; the `vmalloc_base` boot value —
/// parameterized on the struct, pinned by the tests).
pub const VMALLOC_START_L4: u64 = 0xffff_c900_0000_0000;

/// The 4-level `VMALLOC_SIZE_TB_L4` (pgtable_64_types.h:110) × 1 TiB.
pub const VMALLOC_SIZE_L4: u64 = 32 << 40;

/// The `WARN_ON_ONCE` model: a printed-ONCE latch + the per-occurrence
/// count (the observable the dumps/verifiers compare).
#[derive(Debug, Default, Clone, Copy)]
pub struct WarnOnce {
    /// The first-occurrence latch (the print happened).
    pub fired: bool,
    /// The total occurrences.
    pub count: u64,
}

impl WarnOnce {
    /// The `WARN_ON_ONCE(cond)` arm for a TRUE cond.
    pub fn hit(&mut self) {
        self.fired = true;
        self.count += 1;
    }
}

/// The allocator state (the design §4.3). `CAP` = the vmap_area
/// object bound (the `vmap_area_cachep` model), `NN` = the node bound
/// (≤ 128 — the `vmap_init_nodes` clamp), `NC` = the per-cpu-model
/// bound (the `ne_fit_preload_node` slots).
pub struct VmapAlloc<const CAP: usize, const NN: usize, const NC: usize> {
    // -- the arena (the shared vmap_area_cachep model) --
    /// The area records (ids 0..CAP).
    pub areas: [VmapArea; CAP],
    /// The shared augment store (the subtree home — the design §4.2
    /// single-home argument).
    pub store: VmapAugment<CAP>,
    /// The cache (bump + LIFO + fail knob + counters).
    pub cache: VaCache<CAP>,
    /// The head table (the `VaHeads` index scheme).
    pub heads: VaHeads<NN>,

    // -- the containers (one rbtree topology per tree) --
    /// `free_vmap_area_root` (:923 — the augmented global heap).
    pub free_tree: RbTree<CAP>,
    /// The busy rb_lists (:966 — the plain trees).
    pub busy: [RbTree<CAP>; NN],
    /// The lazy rb_lists (:967).
    pub lazy: [RbTree<CAP>; NN],
    /// The decay scratch tree (the `decay_va_pool_node`
    /// `RB_ROOT(decay_root)` :2245 — sequential, the design §4.2).
    pub scratch: RbTree<CAP>,

    // -- the node bookkeeping (:959-975 fields) --
    /// `pool[i].len` (:951 — the `WRITE_ONCE` field).
    pub pool_len: [[u64; crate::MAX_VA_SIZE_PAGES]; NN],
    /// `skip_populate` (:963 — set by the full-decay purge leg).
    pub skip_populate: [bool; NN],
    /// `nr_purged` (:974 — the purge_work bookkeeping, 22d).
    pub nr_purged: [u64; NN],

    // -- the globals (:982-984, :1078, :1094) --
    /// `nr_vmap_nodes` (:983).
    pub nr_vmap_nodes: u32,
    /// `vmap_zone_size` (:984).
    pub vmap_zone_size: u64,
    /// The `vmalloc_base` (`VMALLOC_START` — boot-parameterized).
    pub vmalloc_start: u64,
    /// `VMALLOC_END` (boot-parameterized).
    pub vmalloc_end: u64,
    /// `vmap_initialized` (:1078).
    pub vmap_initialized: bool,
    /// `vmap_lazy_nr` (:1094 — the atomic_long).
    pub vmap_lazy_nr: i64,

    // -- the per-cpu model (:931) --
    /// `ne_fit_preload_node` (the scripted cpu-indexed slots).
    pub ne_fit_preload: [Option<u32>; NC],

    // -- the WARN/BUG record --
    /// The `find_va_links` overlap WARN (family, :1234).
    pub warn_overlap: u32,
    /// The `__unlink_va` empty-node WARN (family, :1322).
    pub warn_unlink_empty: u32,
    /// The `encode_vn_id` WARN_ONCE (:1037).
    pub warn_encode: WarnOnce,
    /// The `decode_vn_id` WARN_ONCE (:1055).
    pub warn_decode: WarnOnce,
    /// The `node_pool_del_va` sanity WARN_ON_ONCE (:1984).
    pub warn_pool_sanity: WarnOnce,

    // -- the 22c seam counters + scripted inputs (design §5) --
    /// The `reclaim_and_purge_vmap_areas` SEAM calls (the 22d body
    /// swaps in; the counter is the 22c observable).
    pub reclaim_seam_count: u64,
    /// The seam's scripted "the purge freed a hole": one injected
    /// free area (start, end) created on the (counted) seam call whose
    /// index equals `seam_inject_at` (None = the purge freed nothing).
    pub seam_inject: Option<(u64, u64)>,
    /// The 1-based seam call the inject arms (default 1; the notifier
    /// recovery leg scripts the inject on the SECOND overflow).
    pub seam_inject_at: u64,
    /// The `blocking_notifier_call_chain(&vmap_notify_list)` scripted
    /// `freed` (consumed once per overflow leg).
    pub notifier_freed: i64,
    /// The notifier calls.
    pub notifier_count: u64,
    /// The `cond_resched()` no-op seam (counted).
    pub cond_resched_count: u64,
    /// The overflow `pr_warn` leg (:2165-2167 — the ratelimit assumed
    /// TRUE, the default; recorded).
    pub pr_warn_count: u64,
    /// The `flush_tlb_kernel_range` no-op seam (counted — 22d).
    pub tlb_flush_count: u64,

    // -- the 22d lazy/purge model (the workqueue is the scripted
    // seam — design §5) --
    /// The scripted `cpu_online_mask` (the `num_online_cpus()` input
    /// for `lazy_max_pages` :2210).
    pub online_mask: u64,
    /// `schedule_work(&drain_vmap_work)` (:2490) — the queued-ness of
    /// the coalescing work item (a re-schedule of a pending item is
    /// the C no-op).
    pub drain_pending: bool,
    /// The effective `drain_vmap_work` enqueues (pending transitions).
    pub drain_schedule_count: u64,
    /// The `free_vmap_area_noflush` `WARN_ON_ONCE(!list_empty(&va->list))`
    /// (:2471).
    pub warn_lazy_busy: WarnOnce,
}

impl<const CAP: usize, const NN: usize, const NC: usize> VmapAlloc<CAP, NN, NC> {
    /// The post-`vmap_init_nodes`-success state (the design §4.3):
    /// the heads self-linked, the pools empty, `nr_vmap_nodes`/
    /// `vmap_zone_size` from the expansion, `vmap_initialized = false`
    /// (set at :5578 by the 22c integration — NOT here).
    pub fn new(vmalloc_start: u64, vmalloc_end: u64) -> Self {
        assert!(NN >= 1 && NN <= 128, "the node-layer clamp :5467");
        Self {
            areas: [VmapArea::new(); CAP],
            store: VmapAugment::new(),
            cache: VaCache::new(),
            heads: VaHeads::new(),
            free_tree: RbTree::new(),
            busy: [const { RbTree::new() }; NN],
            lazy: [const { RbTree::new() }; NN],
            scratch: RbTree::new(),
            pool_len: [[0; crate::MAX_VA_SIZE_PAGES]; NN],
            skip_populate: [false; NN],
            nr_purged: [0; NN],
            nr_vmap_nodes: NN as u32,
            vmap_zone_size: crate::VMAP_ZONE_SIZE,
            vmalloc_start,
            vmalloc_end,
            vmap_initialized: false,
            vmap_lazy_nr: 0,
            ne_fit_preload: [const { None }; NC],
            warn_overlap: 0,
            warn_unlink_empty: 0,
            warn_encode: WarnOnce {
                fired: false,
                count: 0,
            },
            warn_decode: WarnOnce {
                fired: false,
                count: 0,
            },
            warn_pool_sanity: WarnOnce {
                fired: false,
                count: 0,
            },
            reclaim_seam_count: 0,
            seam_inject: None,
            seam_inject_at: 1,
            notifier_freed: 0,
            notifier_count: 0,
            cond_resched_count: 0,
            pr_warn_count: 0,
            tlb_flush_count: 0,
            online_mask: 0xff,
            drain_pending: false,
            drain_schedule_count: 0,
            warn_lazy_busy: WarnOnce {
                fired: false,
                count: 0,
            },
        }
    }

    // -- the Heap parts-bags (the design §4.2 multi-container) --

    /// The global-heap container's [`va_heap::Heap`].
    pub fn heap_free(&mut self) -> va_heap::Heap<'_, CAP, VaHeads<NN>> {
        va_heap::Heap {
            tree: &mut self.free_tree,
            areas: &mut self.areas[..],
            store: &mut self.store,
            ht: &mut self.heads,
            cache: &mut self.cache,
            warn_overlap: &mut self.warn_overlap,
            warn_unlink_empty: &mut self.warn_unlink_empty,
        }
    }

    /// Node `n`'s busy rb_list heap (the head via the ref table).
    pub fn heap_busy(&mut self, n: usize) -> va_heap::Heap<'_, CAP, VaHeads<NN>> {
        assert!(n < self.nr_vmap_nodes as usize, "node {n} >= nr");
        va_heap::Heap {
            tree: &mut self.busy[n],
            areas: &mut self.areas[..],
            store: &mut self.store,
            ht: &mut self.heads,
            cache: &mut self.cache,
            warn_overlap: &mut self.warn_overlap,
            warn_unlink_empty: &mut self.warn_unlink_empty,
        }
    }

    /// Node `n`'s lazy rb_list heap.
    pub fn heap_lazy(&mut self, n: usize) -> va_heap::Heap<'_, CAP, VaHeads<NN>> {
        assert!(n < self.nr_vmap_nodes as usize, "node {n} >= nr");
        va_heap::Heap {
            tree: &mut self.lazy[n],
            areas: &mut self.areas[..],
            store: &mut self.store,
            ht: &mut self.heads,
            cache: &mut self.cache,
            warn_overlap: &mut self.warn_overlap,
            warn_unlink_empty: &mut self.warn_unlink_empty,
        }
    }

    /// The decay-scratch heap (22d).
    pub fn heap_scratch(&mut self) -> va_heap::Heap<'_, CAP, VaHeads<NN>> {
        va_heap::Heap {
            tree: &mut self.scratch,
            areas: &mut self.areas[..],
            store: &mut self.store,
            ht: &mut self.heads,
            cache: &mut self.cache,
            warn_overlap: &mut self.warn_overlap,
            warn_unlink_empty: &mut self.warn_unlink_empty,
        }
    }

    /// The DECAY-transient head ref.
    pub fn decay_head() -> u32 {
        va_heap::head_ref(VaHeads::<NN>::decay_idx())
    }

    /// The TMP-transient head ref (the decay per-pool scratch).
    pub fn tmp_head() -> u32 {
        va_heap::head_ref(VaHeads::<NN>::tmp_idx())
    }

    /// `kmem_cache_alloc_node(vmap_area_cachep, ...)` on the shared
    /// cache (the fresh object carries the zalloc zero + the requested
    /// `va_start`/`va_end`); the fail knob arm → None.
    pub fn alloc_va(&mut self, va_start: u64, va_end: u64) -> Option<u32> {
        self.heap_free().alloc_va(va_start, va_end)
    }

    /// `kmem_cache_alloc`/`kmem_cache_alloc_node` — the ALLOC-PATH
    /// shape (:1794/:1924/:2081: NO zeroing — the object carries its
    /// previous life's fields; M-B.22e).
    pub fn alloc_raw(&mut self) -> Option<u32> {
        self.heap_free().alloc_raw()
    }

    /// `kmem_cache_free(vmap_area_cachep, va)` (the LIFO push).
    pub fn free_va(&mut self, id: u32) {
        self.heap_free().free_va(id)
    }

    /// The LOCAL-transient head ref.
    pub fn local_head() -> u32 {
        va_heap::head_ref(VaHeads::<NN>::local_idx())
    }

    /// The free-list head ref (`free_vmap_area_list`).
    pub fn free_head() -> u32 {
        va_heap::head_ref(0)
    }

    /// Node `n`'s busy head ref.
    pub fn busy_head(n: usize) -> u32 {
        va_heap::head_ref(VaHeads::<NN>::busy_idx(n))
    }

    /// Node `n`'s lazy head ref.
    pub fn lazy_head(n: usize) -> u32 {
        va_heap::head_ref(VaHeads::<NN>::lazy_idx(n))
    }

    /// Node `n`'s purge-list head ref.
    pub fn purge_head(n: usize) -> u32 {
        va_heap::head_ref(VaHeads::<NN>::purge_idx(n))
    }

    /// Node `n`'s pool `i` head ref.
    pub fn pool_head(n: usize, i: usize) -> u32 {
        assert!(i < crate::MAX_VA_SIZE_PAGES);
        va_heap::head_ref(VaHeads::<NN>::pool_idx(n, i))
    }

    // -- the node geometry (:993-1006) --

    /// `addr_to_node_id(addr)` (:993-996).
    pub fn addr_to_node_id(&self, addr: u64) -> usize {
        ((addr / self.vmap_zone_size) % self.nr_vmap_nodes as u64) as usize
    }

    /// `addr_to_node(addr)` (:998-1001 — the node INDEX).
    pub fn addr_to_node(&self, addr: u64) -> usize {
        self.addr_to_node_id(addr) // the C modulo-bounds the index
    }

    /// `id_to_node(id)` (:1003-1006).
    pub fn id_to_node(&self, id: u32) -> usize {
        (id % self.nr_vmap_nodes) as usize
    }

    /// `node_to_id(vn)` (:1008-1011 — the inverse: the model stores
    /// indices).
    pub fn node_to_id(&self, n: usize) -> u32 {
        n as u32
    }

    // -- the vn_id codecs (:1022-1067) --

    /// `encode_vn_id(node_id)` (:1029-1040): `node_id <
    /// nr_vmap_nodes` → `(node_id + 1) << BITS_PER_BYTE` (BITS_PER_BYTE
    /// = 8); else the WARN_ONCE + 0 ("no node encoded").
    pub fn encode_vn_id(&mut self, node_id: u32) -> u32 {
        if node_id < self.nr_vmap_nodes {
            (node_id + 1) << 8
        } else {
            self.warn_encode.hit(); // :1037 "Encode wrong node id"
            0
        }
    }

    /// `decode_vn_id(val)` (:1046-1060): `(val >> 8) - 1` (the u32
    /// wrap: val 0 → `UINT_MAX` → the NO-warn branch) in
    /// `[0, nr_vmap_nodes)` → the id; else (unless the wrap) the
    /// WARN_ONCE + `nr_vmap_nodes` ("invalid" ≡ `!is_vn_id_valid`).
    pub fn decode_vn_id(&mut self, val: u32) -> u32 {
        let node_id = (val >> 8).wrapping_sub(1);
        if node_id < self.nr_vmap_nodes {
            node_id
        } else {
            if node_id != u32::MAX {
                self.warn_decode.hit(); // :1055 "Decode wrong node id"
            }
            self.nr_vmap_nodes
        }
    }

    /// `is_vn_id_valid(node_id)` (:1062-1067).
    pub fn is_vn_id_valid(&self, node_id: u32) -> bool {
        node_id < self.nr_vmap_nodes
    }

    /// `va_size(va)` (:1071-1074 — the wrapping difference).
    pub fn va_size(&self, id: u32) -> u64 {
        let a = &self.areas[id as usize];
        a.va_end.wrapping_sub(a.va_start)
    }

    // -- the pool family (:1932-2029) --

    /// `size_to_va_pool(vn, size)` (:1932-1941 — `idx = (size - 1) /
    /// PAGE_SIZE`; the >= 256 (and the size-0 underflow) legs → the
    /// None "pool" — the node index is irrelevant to the predicate).
    pub fn size_to_pool_idx(&self, size: u64) -> Option<usize> {
        let idx = size.wrapping_sub(1) / PAGE_SIZE;
        if idx < crate::MAX_VA_SIZE_PAGES as u64 {
            Some(idx as usize)
        } else {
            None
        }
    }

    /// `node_pool_add_va(n, va)` (:1943-1959): the size-segregated
    /// `list_add` (HEAD insert) + the `WRITE_ONCE(vp->len, +1)`; the
    /// over-sized VA (no pool) → false, untouched.
    pub fn node_pool_add_va(&mut self, n: usize, va: u32) -> bool {
        let i = match self.size_to_pool_idx(self.va_size(va)) {
            Some(i) => i,
            None => return false, // :1949-1951
        };
        // :1953 spin_lock(&n->pool_lock) — the no-op seam.
        va_heap::list_add(
            &mut self.areas[..],
            &mut self.heads,
            va,
            Self::pool_head(n, i),
        );
        self.pool_len[n][i] += 1; // :1955 WRITE_ONCE
                                  // :1956 spin_unlock
        true
    }

    /// `node_pool_del_va(vn, size, align, vstart, vend)` (:1961-1998):
    /// the pool's first entry; aligned and 3-check-sane gets
    /// `list_del_init` with `len-1`; misaligned gets the
    /// `list_move_tail` ROTATION (None); sanity-bad gets the
    /// WARN_ON_ONCE leg (None, entry STAYS).
    pub fn node_pool_del_va(
        &mut self,
        n: usize,
        size: u64,
        align: u64,
        vstart: u64,
        vend: u64,
    ) -> Option<u32> {
        let i = self.size_to_pool_idx(size)?; // :1967-1969
        let href = Self::pool_head(n, i);
        if va_heap::list_empty(&self.heads, href) {
            return None; // the pre-lock list_empty check
        }
        // :1971 spin_lock — the no-op seam.
        if !va_heap::list_empty(&self.heads, href) {
            let va = va_heap::list_first_entry(&self.heads, href)?;
            // IS_ALIGNED(va->va_start, align) (align.h — `x & (a-1)
            // == 0`; the align power-of-2 is `alloc_vmap_area`'s
            // validation :2060-2061 — tested on the power-of-2 domain).
            if self.areas[va as usize].va_start & (align - 1) == 0 {
                // :1977-1982 — the err 3-checks.
                let a = &self.areas[va as usize];
                let size_bad = self.va_size(va) != size;
                let lo_bad = a.va_start < vstart;
                let hi_bad = a.va_end > vend;
                let err = size_bad || lo_bad || hi_bad;
                if !err {
                    va_heap::list_del_init(&mut self.areas[..], &mut self.heads, va); // :1986
                    self.pool_len[n][i] -= 1; // :1987 WRITE_ONCE
                    return Some(va);
                }
                self.warn_pool_sanity.hit(); // :1984 WARN_ON_ONCE(err)
                return None; // :1989 va = NULL (the entry STAYS)
            } else {
                // :1990 — the alignment-miss rotation.
                va_heap::list_move_tail(&mut self.areas[..], &mut self.heads, va, href);
                return None; // :1991 va = NULL
            }
        }
        None
    }

    /// `node_alloc(size, align, vstart, vend, &addr, &vn_id)`
    /// (:2004-2029): the non-vmalloc-bounds / single-node fallback →
    /// (None, vn_id 0 — NOT encoded); else `vn_id =
    /// raw_smp_processor_id() % nr_vmap_nodes` (the `cpu` parameter —
    /// the seam), the node pool lookup, `vn_id = encode_vn_id(vn_id)`
    /// (always the encoded value on the non-fallback legs). The addr
    /// = the returned area's `va_start` (the caller reads it).
    pub fn node_alloc(
        &mut self,
        cpu: u32,
        size: u64,
        align: u64,
        vstart: u64,
        vend: u64,
    ) -> (Option<u32>, u32) {
        // :2010-2011 — *vn_id = 0; *addr = -EINVAL (the caller's view:
        // (None, 0) — the addr value is set only on the hit leg).
        if vstart != self.vmalloc_start || vend != self.vmalloc_end || self.nr_vmap_nodes == 1 {
            return (None, 0); // :2016-2019 — the global-heap fallback
        }
        let vn_id = cpu % self.nr_vmap_nodes; // :2021
        let n = self.id_to_node(vn_id);
        let va = self.node_pool_del_va(n, size, align, vstart, vend);
        let vn_id = self.encode_vn_id(vn_id); // :2023
        (va, vn_id)
    }

    // -- the dump/test walkers --

    /// The `vmap_init_nodes` :5474-5475 assignment (the host-model
    /// convenience: expand/collapse the node layer; the heads for all
    /// `NN` nodes pre-exist).
    pub fn set_node_layer(&mut self, nr: u32, zone: u64) {
        assert!(nr >= 1 && nr as usize <= NN, "the clamp :5467");
        self.nr_vmap_nodes = nr;
        self.vmap_zone_size = zone;
    }

    /// The pool `i` of node `n` walk (head → tail ids).
    pub fn walk_pool(&self, n: usize, i: usize, f: &mut dyn FnMut(u32)) {
        va_heap::list_walk(&self.areas[..], &self.heads, Self::pool_head(n, i), f);
    }

    /// The pool entry count (the walk — cross-checks `pool_len`).
    pub fn pool_walk_count(&self, n: usize, i: usize) -> usize {
        let mut c = 0usize;
        self.walk_pool(n, i, &mut |_| c += 1);
        c
    }
}

// ===========================================================================
// M-B.22c — the allocation path (design §6: the search + split + the
// global-heap allocation + the busy insertion + free_vmap_area)
// ===========================================================================

/// `ENOENT` (asm-generic/errno-base.h:6).
pub const ENOENT: u64 = 2;
/// `ENOMEM` (:9).
pub const ENOMEM: u64 = 12;
/// `EBUSY` (:16).
pub const EBUSY: u64 = 16;
/// `EINVAL` (:22).
pub const EINVAL: u64 = 22;
/// `ERANGE` (errno.h:82).
pub const ERANGE: u64 = 34;

/// `__GFP_DIRECT_RECLAIM` (gfp_types.h:253 composition, bit 10).
pub const __GFP_DIRECT_RECLAIM: u32 = 1 << 10;
/// `__GFP_KSWAPD_RECLAIM` (bit 11).
pub const __GFP_KSWAPD_RECLAIM: u32 = 1 << 11;
/// `__GFP_HIGH` (bit 5).
pub const __GFP_HIGH: u32 = 1 << 5;
/// `__GFP_IO` (bit 6).
pub const __GFP_IO: u32 = 1 << 6;
/// `__GFP_FS` (bit 7).
pub const __GFP_FS: u32 = 1 << 7;
/// `__GFP_NOWARN` (bit 13).
pub const __GFP_NOWARN: u32 = 1 << 13;
/// `__GFP_RETRY_MAYFAIL` (bit 14).
pub const __GFP_RETRY_MAYFAIL: u32 = 1 << 14;
/// `__GFP_NOFAIL` (bit 15).
pub const __GFP_NOFAIL: u32 = 1 << 15;
/// `__GFP_NORETRY` (bit 16).
pub const __GFP_NORETRY: u32 = 1 << 16;
/// `__GFP_MEMALLOC` (bit 17).
pub const __GFP_MEMALLOC: u32 = 1 << 17;
/// `__GFP_NOMEMALLOC` (bit 19).
pub const __GFP_NOMEMALLOC: u32 = 1 << 19;

/// `GFP_RECLAIM_MASK` (mm/internal.h:146-150):
/// `__GFP_RECLAIM|HIGH|IO|FS|NOWARN|RETRY_MAYFAIL|NOFAIL|NORETRY|
/// MEMALLOC|NOMEMALLOC|NOLOCKDEP` — `___GFP_NOLOCKDEP` is 0 at this
/// config (gfp_types.h:96, LOCKDEP=n — the pins table).
pub const GFP_RECLAIM_MASK: u32 = __GFP_RECLAIM
    | __GFP_HIGH
    | __GFP_IO
    | __GFP_FS
    | __GFP_NOWARN
    | __GFP_RETRY_MAYFAIL
    | __GFP_NOFAIL
    | __GFP_NORETRY
    | __GFP_MEMALLOC
    | __GFP_NOMEMALLOC;
/// `__GFP_RECLAIM` (gfp_types.h:253).
pub const __GFP_RECLAIM: u32 = __GFP_DIRECT_RECLAIM | __GFP_KSWAPD_RECLAIM;
/// `GFP_KERNEL` (gfp_types.h:371 — the blocking corpus gfp).
pub const GFP_KERNEL: u32 = __GFP_RECLAIM | __GFP_IO | __GFP_FS;
/// `GFP_NOWAIT` (gfp_types.h:373 — the NE-split fallback gfp).
pub const GFP_NOWAIT: u32 = __GFP_KSWAPD_RECLAIM | __GFP_NOWARN;

/// `gfpflags_allow_blocking(gfp)` (gfp.h:20-23): `!!(gfp &
/// __GFP_DIRECT_RECLAIM)`.
pub const fn gfpflags_allow_blocking(gfp: u32) -> bool {
    gfp & __GFP_DIRECT_RECLAIM != 0
}

/// `is_power_of_2` (math.h:311 — `x && !(x & (x - 1))`).
pub const fn is_power_of_2(x: u64) -> bool {
    x != 0 && x & (x - 1) == 0
}

/// `ALIGN(x, a)` (align.h:32 — `(x + a - 1) & ~(a - 1)`, the C's
/// unsigned wrap).
pub const fn align_up(x: u64, a: u64) -> u64 {
    x.wrapping_add(a - 1) & !(a - 1)
}

/// `enum fit_type` (:1688-1696).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitType {
    /// :1689.
    NothingFit = 0,
    /// Full fit :1690.
    FlFit = 1,
    /// Left edge :1691.
    LeFit = 2,
    /// Right edge :1692.
    ReFit = 3,
    /// No edge :1693.
    NeFit = 4,
}

impl<const CAP: usize, const NN: usize, const NC: usize> VmapAlloc<CAP, NN, NC> {
    // -- the augmented search (:1560-1648) --

    /// `is_within_this_va` (:1560-1577 — the ALIGN start + the
    /// overflow guard + the `<= va_end` test).
    pub fn is_within_this_va(&self, va: u32, size: u64, align: u64, vstart: u64) -> bool {
        let a = &self.areas[va as usize];
        let nva = if a.va_start > vstart {
            align_up(a.va_start, align)
        } else {
            align_up(vstart, align)
        };
        // :1572-1574 — the wrap + the "below vstart" guards.
        if nva.wrapping_add(size) < nva || nva < vstart {
            return false;
        }
        nva.wrapping_add(size) <= a.va_end
    }

    /// `get_subtree_max_size` (:1076-1084 — `rb_entry_safe`: the None
    /// node → 0).
    pub fn get_subtree_max_size(&self, id: u32) -> u64 {
        if id == NODE_NONE {
            0
        } else {
            self.store.subtree[id as usize]
        }
    }

    /// `find_vmap_lowest_match` (:1586-1648 — the augmented descent:
    /// the left-subtree rule, the self-match, the right-subtree rule,
    /// else the rb_parent ROLLBACK walk with the `vstart =
    /// va_start + 1` forward shift :1639). The global free tree.
    pub fn find_vmap_lowest_match(
        &self,
        size: u64,
        align: u64,
        mut vstart: u64,
        adjust_search_size: bool,
    ) -> Option<u32> {
        // :1597 — the adjusted search length.
        let length = if adjust_search_size {
            size.wrapping_add(align).wrapping_sub(1)
        } else {
            size
        };
        let mut node = self.free_tree.root();
        while node != NODE_NONE {
            let va = node;
            if self.get_subtree_max_size(self.free_tree.child(va, true)) >= length
                && vstart < self.areas[va as usize].va_start
            {
                // :1603-1606.
                node = self.free_tree.child(va, true);
            } else {
                if self.is_within_this_va(va, size, align, vstart) {
                    return Some(va); // :1609-1610
                }
                if self.get_subtree_max_size(self.free_tree.child(va, false)) >= length {
                    // :1615-1618.
                    node = self.free_tree.child(va, false);
                    continue;
                }
                // :1626-1644 — the rollback.
                let mut p = self.free_tree.parent(va);
                loop {
                    if p == NODE_NONE {
                        node = NODE_NONE; // the C's `while ((node =
                                          // rb_parent(node)))` exit
                        break;
                    }
                    if self.is_within_this_va(p, size, align, vstart) {
                        return Some(p); // :1628-1629
                    }
                    if self.get_subtree_max_size(self.free_tree.child(p, false)) >= length
                        && vstart <= self.areas[p as usize].va_start
                    {
                        vstart = self.areas[p as usize].va_start.wrapping_add(1); // :1639
                        node = self.free_tree.child(p, false); // :1640
                        break;
                    }
                    p = self.free_tree.parent(p);
                }
            }
        }
        None // :1648
    }

    // -- the fit/split family (:1698-1888) --

    /// `classify_va_fit_type` (:1698-1722).
    pub fn classify_va_fit_type(&self, va: u32, nva_start: u64, size: u64) -> FitType {
        let a = &self.areas[va as usize];
        // :1705-1708 — the within check (wrapping like the C).
        if nva_start < a.va_start || nva_start.wrapping_add(size) > a.va_end {
            return FitType::NothingFit;
        }
        if a.va_start == nva_start {
            if a.va_end == nva_start + size {
                FitType::FlFit
            } else {
                FitType::LeFit
            }
        } else if a.va_end == nva_start + size {
            FitType::ReFit
        } else {
            FitType::NeFit
        }
    }

    /// `va_clip` (:1725-1822 — the FL unlink+free; the LE/RE field
    /// shrink; the NE per-cpu preload `__this_cpu_xchg` :1790 + the
    /// GFP_NOWAIT fallback :1809-1811 + the two-area build; then the
    /// propagate :1816 + the `insert_vmap_area_augment(lva,
    /// &va->rb_node, …)` :1818-1819). The global free tree.
    pub fn va_clip(&mut self, cpu: usize, va: u32, nva_start: u64, size: u64) -> Result<(), u64> {
        let ftype = self.classify_va_fit_type(va, nva_start, size);
        let mut lva: Option<u32> = None;
        match ftype {
            FitType::FlFit => {
                // :1738-1741 — unlink + kmem_cache_free (no field
                // change, no propagate).
                va_heap::unlink_va_impl(&mut self.heap_free(), va, true);
                self.free_va(va);
            }
            FitType::LeFit => {
                self.areas[va as usize].va_start += size; // :1749
                va_heap::sync_scalar(&self.areas[..], &mut self.store, va);
            }
            FitType::ReFit => {
                self.areas[va as usize].va_end = nva_start; // :1758
                va_heap::sync_scalar(&self.areas[..], &mut self.store, va);
            }
            FitType::NeFit => {
                // :1790 — __this_cpu_xchg(ne_fit_preload_node, NULL).
                let mut l = self.ne_fit_preload[cpu].take();
                if l.is_none() {
                    // :1809-1811 — the GFP_NOWAIT fallback (the raw
                    // NO-zero cache alloc — the fields below are the
                    // writes; C leaves the object's `flags` stale).
                    l = self.alloc_raw();
                    if l.is_none() {
                        return Err(ENOMEM); // :1811
                    }
                }
                let lv = l.unwrap();
                let old_start = self.areas[va as usize].va_start;
                self.areas[lv as usize].va_start = old_start; // :1816-1817
                self.areas[lv as usize].va_end = nva_start;
                va_heap::sync_scalar(&self.areas[..], &mut self.store, lv);
                self.areas[va as usize].va_start = nva_start + size; // :1820
                va_heap::sync_scalar(&self.areas[..], &mut self.store, va);
                lva = Some(lv);
            }
            FitType::NothingFit => return Err(EINVAL), // :1823-1824
        }
        if ftype != FitType::FlFit {
            // :1826-1829.
            va_heap::augment_tree_propagate_from(&mut self.free_tree, &mut self.store, va);
            if let Some(l) = lva {
                va_heap::insert_vmap_area_augment(&mut self.heap_free(), l, va, Self::free_head());
            }
        }
        Ok(())
    }

    /// `va_alloc` (:1825-1846 — the ALIGN position, the `+size >
    /// vend` −ERANGE (the plain unsigned compare, like the C), the
    /// va_clip + the `WARN_ON_ONCE(ret != -ENOMEM)` leg :1840).
    pub fn va_alloc(
        &mut self,
        cpu: usize,
        va: u32,
        size: u64,
        align: u64,
        vstart: u64,
        vend: u64,
    ) -> Result<u64, u64> {
        let a = &self.areas[va as usize];
        let nva = if a.va_start > vstart {
            align_up(a.va_start, align)
        } else {
            align_up(vstart, align)
        };
        if nva.wrapping_add(size) > vend {
            return Err(ERANGE); // :1837-1838
        }
        match self.va_clip(cpu, va, nva, size) {
            Ok(()) => Ok(nva),
            Err(e) => {
                if e != ENOMEM {
                    // :1840 — WARN_ON_ONCE(ret != -ENOMEM) (a model
                    // impossibility: the fit was verified by the
                    // search; the counter guards it).
                    self.warn_pool_sanity.hit();
                }
                Err(e)
            }
        }
    }

    /// `__alloc_vmap_area` (:1855-1888 — the `adjust_search_size`
    /// rule :1873-1874: false iff `align <= PAGE_SIZE || (align >
    /// PAGE_SIZE && (vend - vstart) == size)`).
    pub fn __alloc_vmap_area(
        &mut self,
        cpu: usize,
        size: u64,
        align: u64,
        vstart: u64,
        vend: u64,
    ) -> Result<u64, u64> {
        let mut adjust = true;
        if align <= PAGE_SIZE || (align > PAGE_SIZE && vend.wrapping_sub(vstart) == size) {
            adjust = false; // :1873-1874
        }
        let va = match self.find_vmap_lowest_match(size, align, vstart, adjust) {
            Some(va) => va,
            None => return Err(ENOENT), // :1877-1878
        };
        self.va_alloc(cpu, va, size, align, vstart, vend)
        // :1882-1884 — the DEBUG_AUGMENT check leg is compile-dead
        // (the literal 0 :891 — design §3).
    }

    /// `preload_this_cpu_lock(lock, gfp, node)` (:1911-1930 — the
    /// best-effort `ne_fit_preload_node` fill; the single-threaded
    /// `__this_cpu_try_cmpxchg` cannot lose).
    pub fn preload_this_cpu_lock(&mut self, cpu: usize, _gfp: u32) {
        if self.ne_fit_preload[cpu].is_none() {
            // :1922-1924 — kmem_cache_alloc_node (best effort: the
            // fail knob may NULL it; the raw NO-zero shape).
            let va = self.alloc_raw();
            if let Some(v) = va {
                // :1927-1929 — try_cmpxchg(NULL → va): single-threaded
                // the slot is still NULL → the store wins; a lost race
                // would kmem_cache_free (the counter model: never).
                self.ne_fit_preload[cpu] = Some(v);
            }
        }
        // :1926/:1930 — the spin_lock/spin_unlock no-op seam (the
        // free_vmap_area_lock).
    }

    /// `alloc_vmap_area(size, align, vstart, vend, node, gfp,
    /// va_flags, vm)` (:2045-2172). The `node`/`vm` C parameters: the
    /// NUMA node is the single-node model (the cache is node-less) and
    /// the `vm` binding lands with the vm_struct layer (the area's
    /// `vm` home stays 0 — recorded). The `cpu` seam (the per-cpu
    /// preload + `node_alloc`'s `smp_processor_id`). The overflow leg:
    /// ONE `reclaim_and_purge_vmap_areas` seam (the scripted inject
    /// models its effect), then the `vmap_notify_list` scripted
    /// `freed`, then the pr_warn leg + `out_free_va` −EBUSY.
    #[allow(clippy::too_many_arguments)] // the C signature :2045-2052 verbatim
    pub fn alloc_vmap_area(
        &mut self,
        cpu: usize,
        size: u64,
        align: u64,
        vstart: u64,
        vend: u64,
        gfp: u32,
        va_flags: u64,
    ) -> Result<u32, u64> {
        // :2060-2062 — the validation.
        if size == 0 || size & (PAGE_SIZE - 1) != 0 || !is_power_of_2(align) {
            return Err(EINVAL);
        }
        if !self.vmap_initialized {
            return Err(EBUSY); // :2064-2065
        }
        let gfp = gfp & GFP_RECLAIM_MASK; // :2067
        let allow_block = gfpflags_allow_blocking(gfp); // :2068
                                                        // :2069 might_sleep_if — the recorded no-op.

        // :2079 — the node fast path.
        let (mut obj, vn_id) = self.node_alloc(cpu as u32, size, align, vstart, vend);
        let mut addr: Option<u64> = obj.map(|id| self.areas[id as usize].va_start); // *addr
        if obj.is_none() {
            // :2081-2084 — the fresh kmem_cache_alloc_node (NO
            // zeroing — the M-B.22e raw shape).
            obj = self.alloc_raw();
            if obj.is_none() {
                return Err(ENOMEM); // :2084
            }
            // :2086-2088 kmemleak_scan_area — the recorded no-op.
        }
        let obj = obj.unwrap();
        let mut purged = false;

        loop {
            // :2091-2104 — the retry body (when *addr is an error).
            if addr.is_none() {
                self.preload_this_cpu_lock(cpu, gfp); // :2093
                addr = self.__alloc_vmap_area(cpu, size, align, vstart, vend).ok(); // :2094-2095
                                                                                    // :2095 spin_unlock — the no-op seam.
                if allow_block {
                    self.cond_resched_count += 1; // :2102-2103
                }
            }
            if let Some(a) = addr {
                // :2122-2127 — the field stores.
                self.areas[obj as usize].va_start = a;
                self.areas[obj as usize].va_end = a.wrapping_add(size);
                self.areas[obj as usize].vm = 0;
                self.areas[obj as usize].flags = va_flags | vn_id as u64;
                // The mirror sync (the 20e.1 representation decision):
                // the C augment callbacks read live va_size, so the
                // model's scalar slot must track the field stores
                // BEFORE any later augmented tree op reads them (the
                // free-path merge insert was the fuzz-cought reader).
                va_heap::sync_scalar(&self.areas[..], &mut self.store, obj);
                let n = self.addr_to_node(a); // :2135
                                              // :2137-2139 — the busy insert (the spin no-op).
                va_heap::insert_vmap_area(&mut self.heap_busy(n), obj, Self::busy_head(n));
                // :2141-2143 — the BUG_ON trio (fail-loud panics: a
                // model violation — the corpus must never fire one).
                assert!(a & (align - 1) == 0, "BUG_ON(!IS_ALIGNED)");
                assert!(a >= vstart, "BUG_ON(va_start < vstart)");
                assert!(
                    self.areas[obj as usize].va_end <= vend,
                    "BUG_ON(va_end > vend)"
                );
                // :2145-2149 — kasan_populate_vmalloc = 0 (KASAN=n).
                return Ok(obj);
            }
            // :2151-2172 — the error legs.
            if !allow_block {
                // :2158-2162 — out_free_va (no reclaim possible).
                self.free_va(obj);
                return Err(EBUSY);
            }
            if !purged {
                // :2147-2151 — reclaim_and_purge_vmap_areas (the 22d
                // body — the REAL choreography; the counter stays the
                // observable; the scripted inject adds a hole the
                // scripted lazy state may not contain).
                self.reclaim_seam_count += 1;
                self.reclaim_and_purge_vmap_areas();
                if self.reclaim_seam_count == self.seam_inject_at {
                    if let Some((s, e)) = self.seam_inject.take() {
                        let id = self
                            .alloc_va(s, e)
                            .expect("the seam inject needs a free slot");
                        va_heap::insert_vmap_area_augment(
                            &mut self.heap_free(),
                            id,
                            NODE_NONE,
                            Self::free_head(),
                        );
                    }
                }
                purged = true;
                continue; // goto retry
            }
            // :2153-2158 — the notifier.
            let freed = self.notifier_freed;
            self.notifier_count += 1;
            self.notifier_freed = 0;
            if freed > 0 {
                purged = false; // :2157
                continue; // goto retry
            }
            if gfp & __GFP_NOWARN == 0 {
                self.pr_warn_count += 1; // :2160-2162 (the ratelimit
                                         // assumed true — the default)
            }
            self.free_va(obj); // out_free_va :2170
            return Err(EBUSY); // :2171
        }
    }

    /// `free_vmap_area(va)` (:1893-1909 — the busy unlink (NON-
    /// augmented) + the global `merge_or_add_vmap_area_augment`
    /// (:1549-1558 = `__merge_or_add_vmap_area` + the trailing
    /// `augment_tree_propagate_from(va)` — the merge mutates an
    /// IN-TREE sibling's fields, so the propagate is the restore).
    pub fn free_vmap_area(&mut self, id: u32) {
        let n = self.addr_to_node(self.areas[id as usize].va_start); // :1894
                                                                     // :1899-1901 — the busy unlink.
        va_heap::unlink_va_impl(&mut self.heap_busy(n), id, false);
        // :1905-1907 — the global merge.
        if let Some(v) = va_heap::merge_or_add(&mut self.heap_free(), id, Self::free_head(), true) {
            va_heap::augment_tree_propagate_from(&mut self.free_tree, &mut self.store, v);
        }
    }

    /// A test/window helper mirroring the `vmap_init_free_space`
    /// final-gap leg (:5436-5446): a fresh area + the augmented root
    /// insert. The seeded areas join the GLOBAL free heap only.
    pub fn seed_free_area(&mut self, s: u64, e: u64) -> u32 {
        let id = self.alloc_va(s, e).expect("the seed needs a free slot");
        va_heap::insert_vmap_area_augment(&mut self.heap_free(), id, NODE_NONE, Self::free_head());
        id
    }

    /// The global free tree's in-order walk (the test/verifier
    /// surface).
    pub fn walk_free_tree(&self, f: &mut dyn FnMut(u32)) {
        let mut n = self.free_tree.first();
        while n != NODE_NONE {
            f(n);
            n = self.free_tree.next(n);
        }
    }

    /// Node `n`'s busy-tree in-order walk.
    pub fn walk_busy_tree(&self, n: usize, f: &mut dyn FnMut(u32)) {
        let mut x = self.busy[n].first();
        while x != NODE_NONE {
            f(x);
            x = self.busy[n].next(x);
        }
    }

    /// Node `n`'s lazy-tree in-order walk.
    pub fn walk_lazy_tree(&self, n: usize, f: &mut dyn FnMut(u32)) {
        let mut x = self.lazy[n].first();
        while x != NODE_NONE {
            f(x);
            x = self.lazy[n].next(x);
        }
    }

    /// Node `n`'s `purge_list` walk (head → tail ids).
    pub fn walk_purge_list(&self, n: usize, f: &mut dyn FnMut(u32)) {
        va_heap::list_walk(&self.areas[..], &self.heads, Self::purge_head(n), f);
    }

    /// The count of a head-ref's list (the test/verifier surface).
    pub fn list_len_head(&self, href: u32) -> usize {
        let mut c = 0usize;
        va_heap::list_walk(&self.areas[..], &self.heads, href, &mut |_| c += 1);
        c
    }

    fn tree_len<F: Fn(&Self) -> &RbTree<CAP>>(&self, pick: F) -> usize {
        let mut c = 0usize;
        let mut n = pick(self).first();
        while n != NODE_NONE {
            c += 1;
            n = pick(self).next(n);
        }
        c
    }

    /// The global free tree's node count.
    pub fn free_tree_len(&self) -> usize {
        self.tree_len(|s| &s.free_tree)
    }

    /// Node `n`'s busy tree count.
    pub fn busy_tree_len(&self, n: usize) -> usize {
        self.tree_len(move |s| &s.busy[n])
    }

    /// Node `n`'s lazy tree count.
    pub fn lazy_tree_len(&self, n: usize) -> usize {
        self.tree_len(move |s| &s.lazy[n])
    }
}

// ===========================================================================
// M-B.22d — the lazy/purge/decay choreography (design §6: the noflush
// free + the drain/purge entries + the scripted workqueue seam)
// ===========================================================================

/// `fls` (bitops: the 1-based index of the highest set bit; 0 → 0).
pub const fn fls64(x: u64) -> u64 {
    if x == 0 {
        0
    } else {
        64 - x.leading_zeros() as u64
    }
}

impl<const CAP: usize, const NN: usize, const NC: usize> VmapAlloc<CAP, NN, NC> {
    /// `num_online_cpus()` over the scripted `cpu_online_mask`.
    pub fn num_online_cpus(&self) -> u64 {
        self.online_mask.count_ones() as u64
    }

    /// `lazy_max_pages()` (:2205-2211): `fls(num_online_cpus()) *
    /// (32MB / PAGE_SIZE)` = `fls(n) * 8192`.
    pub fn lazy_max_pages(&self) -> u64 {
        fls64(self.num_online_cpus()) * (32 * 1024 * 1024 / PAGE_SIZE)
    }

    /// `free_vmap_area_noflush(va)` (:2461-2492 — the list-busy
    /// WARN_ON_ONCE (:2471-2472) + the `vmap_lazy_nr`
    /// add_return_relaxed (:2475-2476) + the vn_id/addr node routing
    /// (:2480-2481) + the NON-augmented lazy `insert_vmap_area`
    /// (:2483-2485) + the `nr_lazy > nr_lazy_max` →
    /// `schedule_work(&drain_vmap_work)` (:2489-2491 — the scripted
    /// coalescing item: the pending flag + the effective-enqueue
    /// counter).
    pub fn free_vmap_area_noflush(&mut self, id: u32) {
        // :2471-2472 — WARN_ON_ONCE(!list_empty(&va->list)) + return:
        // the area's own link must be the self-init.
        if self.areas[id as usize].list_next != id {
            self.warn_lazy_busy.hit();
            return;
        }
        let nr_lazy_max = self.lazy_max_pages() as i64;
        // :2467 — `decode_vn_id(va->flags)` takes the unsigned int
        // PARAMETER: the u64 flags TRUNCATE.
        let vn_id = self.decode_vn_id(self.areas[id as usize].flags as u32);
        // :2475-2476 — the pages add_return.
        let nr_pages = self.va_size(id) >> 12; // PAGE_SHIFT = 12
        self.vmap_lazy_nr += nr_pages as i64;
        let nr_lazy = self.vmap_lazy_nr;
        // :2480-2481 — the encoded-node preference.
        let n = if self.is_vn_id_valid(vn_id) {
            self.id_to_node(vn_id)
        } else {
            self.addr_to_node(self.areas[id as usize].va_start)
        };
        // :2483-2485 — insert_vmap_area(va, &vn->lazy.root,
        // &vn->lazy.head) — the plain (NON-augmented) insert.
        va_heap::insert_vmap_area(&mut self.heap_lazy(n), id, Self::lazy_head(n));
        // :2489-2491 — the trace is a no-op; the threshold leg:
        // schedule_work on the COALESCING item.
        if nr_lazy > nr_lazy_max && !self.drain_pending {
            // schedule_work on the COALESCING item: a re-schedule of
            // a pending item is the C no-op.
            self.drain_pending = true;
            self.drain_schedule_count += 1;
        }
    }

    /// `reclaim_list_global(head)` (:2218-2233 — the
    /// `list_for_each_entry_safe` whose body MOVES each entry to the
    /// global heap: the `n` capture BEFORE the move (the C's safe
    /// iteration). The augmented wrapper per entry (:2230-2231).
    pub fn reclaim_list_global(&mut self, head: u32) {
        if va_heap::list_empty(&self.heads, head) {
            return; // :2224-2226
        }
        let mut cur = va_heap::list_first_entry(&self.heads, head);
        while let Some(id) = cur {
            let nx = self.areas[id as usize].list_next;
            let nx = if nx == head { None } else { Some(nx) };
            if let Some(v) =
                va_heap::merge_or_add(&mut self.heap_free(), id, Self::free_head(), true)
            {
                va_heap::augment_tree_propagate_from(&mut self.free_tree, &mut self.store, v);
            }
            cur = nx;
        }
    }

    /// `decay_va_pool_node(vn, full_decay)` (:2236-2294 — per pool:
    /// the empty skip; the `list_replace_init` DETACH to the TMP
    /// scratch (the pool_lock no-op); the `len/0` bookkeeping; the
    /// ~25% left-objects decay (`n_decay >>= 2` unless full); the
    /// NON-augmented `merge_or_add` to the DECAY scratch list; the
    /// partial re-attach; then `reclaim_list_global(&decay_list)`).
    pub fn decay_va_pool_node(&mut self, n: usize, full_decay: bool) {
        // The C's fresh `decay_root`/`decay_list` per call (:2244-
        // :2245): the scratch tree root reset + the decay head init.
        self.scratch.set_root(NODE_NONE);
        va_heap::init_head(&mut self.heads, Self::decay_head());
        let tmp = Self::tmp_head();
        for i in 0..crate::MAX_VA_SIZE_PAGES {
            let ph = Self::pool_head(n, i);
            if va_heap::list_empty(&self.heads, ph) {
                continue; // :2256-2258
            }
            // :2261-2263 — detach the pool.
            va_heap::list_replace_init(&mut self.areas[..], &mut self.heads, ph, tmp);
            let mut pool_len = self.pool_len[n][i];
            let mut n_decay = pool_len;
            self.pool_len[n][i] = 0; // :2266 WRITE_ONCE(len, 0)
                                     // :2269-2271 — decay ~25% out of the LEFT objects.
            if !full_decay {
                n_decay >>= 2;
            }
            pool_len -= n_decay;
            // :2274-2278 — list_for_each_entry_safe over tmp_list,
            // `if (!n_decay--) break` = exactly n_decay entries.
            let mut cnt = n_decay;
            let mut cur = va_heap::list_first_entry(&self.heads, tmp);
            while cnt > 0 {
                let Some(id) = cur else { break }; // the len≡walk
                                                   // invariant: unreachable
                                                   // in a sane state.
                let nx = self.areas[id as usize].list_next;
                let nx = if nx == tmp { None } else { Some(nx) };
                va_heap::list_del_init(&mut self.areas[..], &mut self.heads, id); // :2275
                va_heap::merge_or_add(&mut self.heap_scratch(), id, Self::decay_head(), false); // :2276
                cur = nx;
                cnt -= 1;
            }
            // :2284-2291 — re-attach the remainder (the pool cannot
            // be repopulated meanwhile: the sequential model).
            if !va_heap::list_empty(&self.heads, tmp) {
                va_heap::list_replace_init(&mut self.areas[..], &mut self.heads, tmp, ph);
                self.pool_len[n][i] = pool_len; // :2288
            }
        }
        // :2293 — move the decayed areas to the global heap.
        self.reclaim_list_global(Self::decay_head());
    }

    /// `purge_vmap_node(vn)` (:2319-2356 — the `kasan_release_
    /// vmalloc_node` leg is KASAN_VMALLOC-gated = compile-dead at the
    /// reference config (design §3); the `nr_purged = 0` reset; the
    /// purge_list walk: del_init + the truncated `decode_vn_id` +
    /// the lazy-pages count + the pool-return gate (`is_vn_id_valid
    /// && !skip_populate && node_pool_add_va` :2341-2344) else the
    /// `list_add` to the local list; the `vmap_lazy_nr` sub;
    /// `reclaim_list_global`).
    pub fn purge_vmap_node(&mut self, n: usize) {
        self.nr_purged[n] = 0; // :2327
        va_heap::init_head(&mut self.heads, Self::local_head()); // LIST_HEAD(local_list) :2323
        let ph = Self::purge_head(n);
        let mut nr_purged_pages = 0u64;
        let mut cur = va_heap::list_first_entry(&self.heads, ph);
        while let Some(id) = cur {
            let nx = self.areas[id as usize].list_next;
            let nx = if nx == ph { None } else { Some(nx) };
            let nr = self.va_size(id) >> 12; // :2332
            let vn_id = self.decode_vn_id(self.areas[id as usize].flags as u32); // :2333
            va_heap::list_del_init(&mut self.areas[..], &mut self.heads, id); // :2335
            nr_purged_pages += nr;
            self.nr_purged[n] += 1;
            if self.is_vn_id_valid(vn_id) && !self.skip_populate[n] && self.node_pool_add_va(n, id)
            {
                cur = nx; // :2341-2344 — recycled into the pool.
                continue;
            }
            // :2346-2347 — "Go back to global."
            va_heap::list_add(&mut self.areas[..], &mut self.heads, id, Self::local_head());
            cur = nx;
        }
        // :2350 — atomic_long_sub(nr_purged_pages, &vmap_lazy_nr).
        self.vmap_lazy_nr -= nr_purged_pages as i64;
        // :2352 — reclaim_list_global(&local_list).
        self.reclaim_list_global(Self::local_head());
    }

    /// `__purge_vmap_area_lazy(start, end, full_pool_decay)`
    /// (:2361-2435). The workqueue seam (design §5): the
    /// `schedule_work_on`/`schedule_work` defers and the `flush_work`
    /// drain run the work SEQUENTIALLY in ascending node-id order —
    /// the pass split (helpers-deferred vs. inline) is the faithful,
    /// observable execution ORDER (pool recycles + merge order). The
    /// `flush_tlb_kernel_range` is the counted no-op; the cpumask
    /// bits are the node ids (the C's `cpumask_set_cpu(node_to_id(
    /// vn))` :2393).
    pub fn __purge_vmap_area_lazy(&mut self, mut start: u64, mut end: u64, full: bool) -> bool {
        // :2377 — lockdep_assert_held(&vmap_purge_lock): the single-
        // threaded model, recorded.
        assert!(
            self.online_mask != 0,
            "num_online_cpus() == 0 is unreachable in the C"
        );
        let lmp = self.lazy_max_pages();
        let mut purge_mask = 0u64; // the static cpumask purge_nodes
        for i in 0..self.nr_vmap_nodes as usize {
            va_heap::init_head(&mut self.heads, Self::purge_head(i)); // :2381
            self.skip_populate[i] = full; // :2382
            self.decay_va_pool_node(i, full); // :2383
            if self.lazy[i].is_empty_root() {
                continue; // :2385-2386
            }
            // :2388-2391 — the lazy SWAP (the root WRITE_ONCE + the
            // list_replace_init; the node-side metadata stale BY
            // DESIGN).
            self.lazy[i].set_root(NODE_NONE);
            va_heap::list_replace_init(
                &mut self.areas[..],
                &mut self.heads,
                Self::lazy_head(i),
                Self::purge_head(i),
            );
            // :2393-2397 — the [start, end) clamp from the FIRST and
            // LAST purge_list entries.
            let f = va_heap::list_first_entry(&self.heads, Self::purge_head(i))
                .expect("the just-swapped purge list is non-empty");
            let l = va_heap::list_last_entry(&self.heads, Self::purge_head(i))
                .expect("the just-swapped purge list is non-empty");
            start = start.min(self.areas[f as usize].va_start);
            end = end.max(self.areas[l as usize].va_end);
            purge_mask |= 1u64 << self.node_to_id(i); // :2393
        }
        let nr_purge_nodes = purge_mask.count_ones() as u64;
        let mut nr_purged_areas = 0u64;
        if nr_purge_nodes > 0 {
            self.tlb_flush_count += 1; // :2399 flush_tlb_kernel_range
                                       // :2402-2403 — the helper count: clamp(lazy_nr / lmp,
                                       // 1, nr_purge_nodes) - 1.
            let helpers = (self.vmap_lazy_nr as u64) / lmp;
            let mut helpers = helpers.max(1).min(nr_purge_nodes) - 1;
            let mut deferred = 0u64;
            // :2405-2422 — for_each_cpu ascending: the helpers budget
            // defers to the workqueue, the rest runs INLINE.
            let mut m = purge_mask;
            let mut i = 0usize;
            while m != 0 {
                if m & 1 != 0 {
                    if helpers > 0 {
                        // :2409-2416 — INIT_WORK + schedule_work_on/
                        // schedule_work (the online leg is the model
                        // no-op: sequential execution).
                        deferred |= 1 << i;
                        helpers -= 1;
                    } else {
                        // :2417-2421 — func = NULL + the direct call.
                        self.purge_vmap_node(i);
                        nr_purged_areas += self.nr_purged[i];
                    }
                }
                m >>= 1;
                i += 1;
            }
            // :2424-2431 — the flush_work loop: ascending.
            let mut m = purge_mask;
            let mut i = 0usize;
            while m != 0 {
                if m & 1 != 0 && (deferred >> i) & 1 != 0 {
                    // :2427-2429 — flush_work + the nr_purged collect.
                    self.purge_vmap_node(i);
                    nr_purged_areas += self.nr_purged[i];
                }
                m >>= 1;
                i += 1;
            }
        }
        // :2433 — trace_purge_vmap_area_lazy: the no-op.
        nr_purged_areas > 0
    }

    /// `reclaim_and_purge_vmap_areas()` (:2440-2447 — the
    /// `purge_fragmented_blocks_allcpus()` leg is the
    /// KASAN_VMALLOC-gated per-cpu-blocks machinery: compile-dead at
    /// the reference config (KASAN=n) — recorded). The full-decay
    /// entry.
    pub fn reclaim_and_purge_vmap_areas(&mut self) -> bool {
        self.__purge_vmap_area_lazy(u64::MAX, 0, true)
    }

    /// `drain_vmap_area_work()` (:2449-2454 — the `drain_vmap_work`
    /// work item body: the PARTIAL-decay entry.
    pub fn drain_vmap_area_work(&mut self) -> bool {
        self.__purge_vmap_area_lazy(u64::MAX, 0, false)
    }

    /// The SCRIPTED workqueue step (design §5): run the pending
    /// `drain_vmap_work` (clearing the queued flag — the workqueue
    /// clears the pending bit at execution start) or the direct
    /// reclaim entry.
    pub fn va_drain_step(&mut self, full_pool_decay: bool) -> bool {
        self.drain_pending = false;
        if full_pool_decay {
            self.reclaim_and_purge_vmap_areas()
        } else {
            self.drain_vmap_area_work()
        }
    }

    /// `__find_vmap_area(addr, &vn->busy.root)` (:1096-1116 — the
    /// plain range descent; the kasan tag reset is a no-op).
    pub fn find_vmap_area_in_node(&self, addr: u64, n: usize) -> Option<u32> {
        let mut node = self.busy[n].root();
        while node != NODE_NONE {
            let a = &self.areas[node as usize];
            if addr < a.va_start {
                node = self.busy[n].child(node, true);
            } else if addr >= a.va_end {
                node = self.busy[n].child(node, false);
            } else {
                return Some(node);
            }
        }
        None
    }

    /// `find_vmap_area(addr)` (:2508-2543 — the !vmap_initialized
    /// guard + the DESCENDING wrap-around node cycle
    /// `i = (i + nr - 1) % nr` from `j = addr_to_node_id(addr)`).
    pub fn find_vmap_area(&self, addr: u64) -> Option<u32> {
        if !self.vmap_initialized {
            return None; // :2512-2514
        }
        let nr = self.nr_vmap_nodes;
        let j = self.addr_to_node_id(addr);
        let mut i = j;
        loop {
            if let Some(va) = self.find_vmap_area_in_node(addr, i) {
                return Some(va);
            }
            i = (i + nr as usize - 1) % nr as usize;
            if i == j {
                return None; // the cycle completed
            }
        }
    }

    /// `find_unlink_vmap_area(addr)` (:2545-2568 — the same cycle +
    /// the NON-augmented busy `unlink_va` on the hit; NO
    /// vmap_initialized check — the caller guarantees it, like the
    /// C).
    pub fn find_unlink_vmap_area(&mut self, addr: u64) -> Option<u32> {
        let nr = self.nr_vmap_nodes;
        let j = self.addr_to_node_id(addr);
        let mut i = j;
        loop {
            if let Some(va) = self.find_vmap_area_in_node(addr, i) {
                va_heap::unlink_va_impl(&mut self.heap_busy(i), va, false); // :2559-2560
                return Some(va);
            }
            i = (i + nr as usize - 1) % nr as usize;
            if i == j {
                return None;
            }
        }
    }
}
