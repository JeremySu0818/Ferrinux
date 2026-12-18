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
use rbtree::RbTree;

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

    /// `kmem_cache_alloc_node(vmap_area_cachep, ...)` on the shared
    /// cache (the fresh object carries the zalloc zero + the requested
    /// `va_start`/`va_end`); the fail knob arm → None.
    pub fn alloc_va(&mut self, va_start: u64, va_end: u64) -> Option<u32> {
        self.heap_free().alloc_va(va_start, va_end)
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
        va_heap::list_add(&mut self.areas[..], &mut self.heads, va, Self::pool_head(n, i));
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
