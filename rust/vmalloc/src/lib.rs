#![no_std]
#![forbid(unsafe_code)]

//! Ferrinux in-tree Rust vmalloc slice (design `docs/design/
//! x86-memory-slice.md` §3.19 M-B.19 — the vmalloc_init continuation).
//!
//! Baseline-semantics mirror of the vmalloc node layer (`mm/vmalloc.c`
//! — frozen tree v7.3.9 `d88db0afbbce`), used by the x86 early-boot
//! memory flow (the `vmalloc_init` tail after `mem_init` — mm_init.c
//! :2680; the payload position: after mb16c, flag-gated, silent).
//!
//! # What is mirrored (M-B.19b.2 — the vmap_init_nodes flow)
//!
//! [`vmap_init_nodes`] transcribes mm/vmalloc.c:5449-5500: the
//! `clamp_t(unsigned int, num_possible_cpus(), 1, 128)` node count
//! (:5467), the `n > 1` gate (:5469), the `kmalloc_objs(*vn, n,
//! GFP_NOWAIT)` allocation (:5472 — the product 4 × 6272 = 25088 >
//! KMALLOC_MAX_CACHE_SIZE → the LARGE kmalloc path — slub's
//! `kmalloc_large`, M-B.19b.1), the globals on success
//! (`vmap_zone_size = (1 << 4) * PAGE_SIZE` :5474, `nr_vmap_nodes = n`
//! :5475, `vmap_nodes = vn` :5476), the `pr_err` failure branch (:5477
//! — "Failed to allocate an array. Disable a node layer" — the node
//! layer disabled, the defaults preserved), and the
//! `for_each_vmap_node` init loop (:5484-5499 — busy/lazy `RB_ROOT` +
//! `INIT_LIST_HEAD` + `spin_lock_init`, the pool[i] `INIT_LIST_HEAD` +
//! `WRITE_ONCE(len, 0)` × [`MAX_VA_SIZE_PAGES`], `pool_lock`). The
//! consumer-facing computations: [`VmapState::addr_to_node_id`] /
//! `addr_to_node` / `id_to_node` (:993-1006).
//!
//! # The struct-size facts (the probe)
//!
//! `struct vmap_node` (:959-975) = **6272 B** — probe-verified
//! (`tools/reference/vmalloc_struct_sizes.sh`: pool[256]×24 = 6144 +
//! pool_lock 4 + skip_populate 1 + pad 3 + rb_list busy/lazy 32+32 +
//! purge_list 16 + purge_work 32 + nr_purged 8; the compile-time
//! `_Static_assert`s prove the product 4 × 6272 = 25088 exceeds
//! KMALLOC_MAX_CACHE_SIZE 8192 → the large path). [`SIZEOF_VMAP_NODE`]
//! carries the probe value (the baseline's sizeof is compile-time).
//!
//! # Recorded reductions (the slice)
//!
//! - The per-cpu `vmap_block_queue`/`vfree_deferred` loop (:5542-5551)
//!   is DEFERRED — the per-cpu runtime (design percpu-slice.md open
//!   item (i): the real allocation addresses are not host/payload-
//!   available yet).
//! - The vmlist import loop (:5560-5570): the payload's vmlist ≡ EMPTY
//!   (no vmalloc before this point — recorded; the baseline's early
//!   vmallocs are setup_arch artifacts the Ferrinux boot slice does not
//!   reproduce — the consumption delta is not boot-observable: the
//!   golden emits nothing here).
//! - `vmap_init_free_space` (:5577 — the rbtree free-space heap): the
//!   wrapper family + the flow LANDED at M-B.20e (the section below —
//!   [`VmapAreaState::vmap_init_free_space`]); `vmap_initialized`
//!   (:5578 — set AFTER the free-space init) + the `vmap-node`
//!   shrinker (:5580-5583) — DEFERRED (the payload integration
//!   M-B.20f / the shrinker unit).
//! - The untouched node fields: `purge_list`/`purge_work`/`nr_purged`
//!   are NOT touched by vmap_init_nodes (the decay/purge consumers
//!   :2301-2341 — later unit); the static `single` zero state is
//!   recorded ([`VmapNode`]'s fields). `purge_work` (the work_struct
//!   — the workqueue mechanism) is not modeled until the purge unit.
//! - The single/allocated storage conflation: the baseline's `single`
//!   (:975) and the allocated array (:5472) are SEPARATE storages
//!   (single abandoned on expansion); the model reuses `nodes[0]` as
//!   single and `nodes[0..n]` as the allocated array — outcome-
//!   equivalent (single is unreachable once `vmap_nodes = vn`).
//! - `RB_ROOT` (:5485/:5490) = `{ .rb_node = NULL }` ≡ the static zero
//!   state (the write is value-identical to the fresh node — recorded;
//!   the model tracks the root as 0 throughout the window).
//! - `INIT_LIST_HEAD` models as the `head_init` sentinel (the
//!   self-linking is list machinery — the node-pool consumers land with
//!   their units); the vmap_area list family (M-B.20e) uses the REAL
//!   self-linking model ([`LIST_HEAD`] sentinel — open item (i)
//!   resolved); `spin_lock_init` = [`QSpinlock::new`] (the
//!   `__ARCH_SPIN_LOCK_UNLOCKED` constant — qspinlock_types.h:49).

use buddy::BuddyAllocModel;
use slub::sheaf::{kmalloc_objs, SlubState, GFP_NOWAIT};
use slub::slab::{SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT};
use spinlock::QSpinlock;

/// `MAX_VA_SIZE_PAGES` (mm/vmalloc.c:947) — the size-segregated pool
/// depth (the power-of-two page-size classes).
pub const MAX_VA_SIZE_PAGES: usize = 256;

/// `VMALLOC_NODES_CAP` — the node-array bound: the `clamp_t(..., 1,
/// 128)` upper bound (:5467 — "A high threshold of max nodes is fixed
/// and bound to 128" :5455-5456). Fail-loud-free by construction (the
/// clamp precedes every array access).
pub const VMALLOC_NODES_CAP: usize = 128;

/// `SIZEOF_VMAP_NODE` — `sizeof(struct vmap_node)` = 6272 (the probe —
/// tools/reference/vmalloc_struct_sizes.sh; the derivation at the
/// module header). The `kmalloc_objs(*vn, n, ...)` product input
/// (:5472).
pub const SIZEOF_VMAP_NODE: u32 = 6272;

/// `vmap_zone_size` on the expansion success — `(1 << 4) * PAGE_SIZE`
/// (:5474 — "Node partition is 16 pages" :5473) = 65536.
pub const VMAP_ZONE_SIZE: u64 = 65536;

/// The `pr_err` failure message (:5478 — verbatim).
pub const PR_ERR_ALLOC_ARRAY: &str =
    "Failed to allocate an array. Disable a node layer\n";

/// `struct vmap_pool` (:949-952 — the size-segregated storage entry:
/// the list head + the length). The model: the `head_init` sentinel
/// (the `INIT_LIST_HEAD` state — the self-linking is list machinery,
/// recorded at the module header) + the `len` (the `WRITE_ONCE` field
/// :5495).
pub struct VmapPool {
    /// The `INIT_LIST_HEAD(&vn->pool[i].head)` state (:5494).
    pub head_init: bool,
    /// `pool[i].len` (:951 — the `WRITE_ONCE(..., 0)` :5495).
    pub len: u64,
}

impl VmapPool {
    /// The fresh entry (the static zero state — head NOT initialized).
    pub const fn new() -> Self {
        Self {
            head_init: false,
            len: 0,
        }
    }
}

impl Default for VmapPool {
    fn default() -> Self {
        Self::new()
    }
}

/// `struct rb_list` (:936-940 — the rb root + the list head + the
/// lock; the busy/lazy bookkeeping pairs). The model: the root (0 =
/// `RB_ROOT`'s NULL — the window never inserts), the `head_init`
/// sentinel, the qspinlock.
pub struct RbList {
    /// `root.rb_node` (0 = NULL = `RB_ROOT` — :5485/:5490; the window
    /// never inserts — the consumers land with the rbtree unit).
    pub root: u64,
    /// The `INIT_LIST_HEAD` state (:5486/:5491).
    pub head_init: bool,
    /// `lock` (the `spin_lock_init` :5487/:5492).
    pub lock: QSpinlock,
}

impl RbList {
    /// The fresh state (the static zero — head not initialized; the
    /// lock unlocked).
    pub const fn new() -> Self {
        Self {
            root: 0,
            head_init: false,
            lock: QSpinlock::new(),
        }
    }
}

impl Default for RbList {
    fn default() -> Self {
        Self::new()
    }
}

/// `struct vmap_node` (:959-975) — the model of the fields
/// vmap_init_nodes touches + the recorded untouched static-zero state
/// (the module header). `purge_work` (the work_struct) is not modeled
/// until the purge unit (recorded).
pub struct VmapNode {
    /// `pool[MAX_VA_SIZE_PAGES]` (:961).
    pub pool: [VmapPool; MAX_VA_SIZE_PAGES],
    /// `pool_lock` (:962 — the `spin_lock_init` :5498).
    pub pool_lock: QSpinlock,
    /// `skip_populate` (:963 — untouched by vmap_init_nodes; the
    /// static false).
    pub skip_populate: bool,
    /// `busy` (:966).
    pub busy: RbList,
    /// `lazy` (:967).
    pub lazy: RbList,
    /// `purge_list` (:972 — untouched; the static zero {NULL, NULL}
    /// recorded as (0, 0) — NOT self-linked until a list consumer
    /// lands).
    pub purge_list: (u64, u64),
    /// `nr_purged` (:974 — untouched; the static zero).
    pub nr_purged: u64,
}

impl VmapNode {
    /// The fresh node (the static `single` zero state — :975).
    pub const fn new() -> Self {
        Self {
            pool: [const { VmapPool::new() }; MAX_VA_SIZE_PAGES],
            pool_lock: QSpinlock::new(),
            skip_populate: false,
            busy: RbList::new(),
            lazy: RbList::new(),
            purge_list: (0, 0),
            nr_purged: 0,
        }
    }
}

impl Default for VmapNode {
    fn default() -> Self {
        Self::new()
    }
}

/// The vmalloc node-layer state — the globals (:982-984) + the node
/// storage + the pr_err record.
///
/// The defaults: `vmap_nodes = &single` (allocated false — :982),
/// `nr_vmap_nodes = 1` (:983), `vmap_zone_size = 1` (:984 — the
/// baseline's literal default, NOT PAGE_SIZE).
pub struct VmapState {
    /// The node storage (the conflation recorded at the module header:
    /// `nodes[0]` = single; `nodes[0..nr_vmap_nodes]` = the active
    /// set — single or allocated).
    nodes: [VmapNode; VMALLOC_NODES_CAP],
    /// The `vmap_nodes = vn` expansion state (:5476 — false = the
    /// single default :982).
    allocated: bool,
    /// The allocated array's address (the `kmalloc_objs` product —
    /// the `page_address` identity `base_pfn << 12`; recorded for the
    /// consumers).
    alloc_addr: u64,
    /// `nr_vmap_nodes` (:983).
    nr_vmap_nodes: u32,
    /// `vmap_zone_size` (:984).
    vmap_zone_size: u64,
    /// The `pr_err` record (:5478 — the count; the message constant
    /// [`PR_ERR_ALLOC_ARRAY`]).
    pr_err_count: u32,
}

impl Default for VmapState {
    fn default() -> Self {
        Self::new()
    }
}

impl VmapState {
    /// The fresh state (the globals' entry defaults — :982-984).
    pub const fn new() -> Self {
        Self {
            nodes: [const { VmapNode::new() }; VMALLOC_NODES_CAP],
            allocated: false,
            alloc_addr: 0,
            nr_vmap_nodes: 1,
            vmap_zone_size: 1,
            pr_err_count: 0,
        }
    }

    /// The all-zero const initializer (the M-B.12e precedent — the
    /// payload .bss NOLOAD placement: `new()` is NOT all-zero (the
    /// :983-984 defaults nr=1/zone=1) → a `new()` static would land
    /// in .data (the M-B.12d footprint finding); the payload uses
    /// `new_zero()` + [`init_defaults`] — ADDITIVE, `new()` unchanged
    /// for the host tests/oracle).
    pub const fn new_zero() -> Self {
        Self {
            nodes: [const { VmapNode::new() }; VMALLOC_NODES_CAP],
            allocated: false,
            alloc_addr: 0,
            nr_vmap_nodes: 0,
            vmap_zone_size: 0,
            pr_err_count: 0,
        }
    }

    /// The runtime defaults application (:983-984 — `nr_vmap_nodes =
    /// 1`, `vmap_zone_size = 1`; the `new_zero()` counterpart — the
    /// `init_boot_pageset` precedent, M-B.12e). The payload calls it
    /// before [`vmap_init_nodes`].
    pub fn init_defaults(&mut self) {
        self.nr_vmap_nodes = 1;
        self.vmap_zone_size = 1;
    }

    /// `nr_vmap_nodes` (:983).
    pub fn nr_vmap_nodes(&self) -> u32 {
        self.nr_vmap_nodes
    }

    /// `vmap_zone_size` (:984).
    pub fn vmap_zone_size(&self) -> u64 {
        self.vmap_zone_size
    }

    /// The expansion state (`vmap_nodes = vn` :5476).
    pub fn allocated(&self) -> bool {
        self.allocated
    }

    /// The allocated array's address (the product identity).
    pub fn alloc_addr(&self) -> u64 {
        self.alloc_addr
    }

    /// The pr_err count (:5478 — the failure branch fired).
    pub fn pr_err_count(&self) -> u32 {
        self.pr_err_count
    }

    /// The active node at `i` (the `for_each_vmap_node` iterator :986
    /// — `i < nr_vmap_nodes`; `None` = out of range — the bounds
    /// discipline).
    pub fn node(&self, i: usize) -> Option<&VmapNode> {
        if i < self.nr_vmap_nodes as usize {
            Some(&self.nodes[i])
        } else {
            None
        }
    }

    /// `addr_to_node_id(addr)` (:993-996 — `(addr / vmap_zone_size) %
    /// nr_vmap_nodes`).
    pub fn addr_to_node_id(&self, addr: u64) -> u64 {
        (addr / self.vmap_zone_size) % self.nr_vmap_nodes as u64
    }

    /// `addr_to_node(addr)` (:998-1001 — `&vmap_nodes[addr_to_node_id]`
    /// — the node INDEX; the modulo bounds the index, `None` = out of
    /// range by construction).
    pub fn addr_to_node(&self, addr: u64) -> Option<usize> {
        let id = self.addr_to_node_id(addr);
        self.node(id as usize).map(|_| id as usize)
    }

    /// `id_to_node(id)` (:1003-1006 — `&vmap_nodes[id % nr_vmap_nodes]`
    /// — the node INDEX; `None` = out of range).
    pub fn id_to_node(&self, id: u32) -> Option<usize> {
        let i = (id % self.nr_vmap_nodes) as usize;
        self.node(i).map(|_| i)
    }
}

/// `vmap_init_nodes(void)` (mm/vmalloc.c:5449-5500) — the node-layer
/// init (the `vmalloc_init` :5558 call — AFTER the per-cpu loop
/// :5542-5551 (deferred — recorded), BEFORE the vmlist import :5560).
///
/// Transcription (the baseline order of operations — cited per step):
/// 1. `n = clamp_t(unsigned int, num_possible_cpus(), 1, 128)` (:5467
///    — the BITS_PER_LONG == 64 gate :5453 is satisfied — x86_64).
/// 2. `n > 1` (:5469) → `kmalloc_objs(*vn, n, GFP_NOWAIT)` (:5472 —
///    the product `6272 × n`; the n=4 payload case → 25088 → the
///    LARGE path — slub `kmalloc_large`, M-B.19b.1) → success:
///    `vmap_zone_size = (1 << 4) * PAGE_SIZE` (:5474), `nr_vmap_nodes
///    = n` (:5475), `vmap_nodes = vn` (:5476); failure (NULL):
///    `pr_err("Failed to allocate an array. Disable a node layer\n")`
///    (:5477-5479 — the node layer disabled; the defaults PRESERVED —
///    nr stays 1, zone stays 1, single stays).
/// 3. `for_each_vmap_node(vn)` (:5484-5499 — the iterator :986-989:
///    `nodes[0]` while `nodes[nr_vmap_nodes]`) → per node: busy/lazy
///    `RB_ROOT` (:5485/:5490) + `INIT_LIST_HEAD` (:5486/:5491) +
///    `spin_lock_init` (:5487/:5492); the pool[i] `INIT_LIST_HEAD` +
///    `WRITE_ONCE(len, 0)` ×256 (:5493-5496); `pool_lock`
///    `spin_lock_init` (:5498).
///
/// `num_possible_cpus` is the parameterized input (the payload: the
/// smp enumeration — NR_CPU_IDS 4; the host pins: the values). The
/// SlabError propagation: the model fail-loud on the charging/buddy
/// errors (the corpus produces none — the None outcome is the
/// baseline's pr_err branch, step 2).
pub fn vmap_init_nodes<const CAP: usize>(
    state: &mut VmapState,
    slub_state: &mut SlubState,
    model: &mut BuddyAllocModel<CAP>,
    zonelist: &[usize],
    num_possible_cpus: u32,
) -> Result<(), SlabError> {
    // 1. the clamp (:5467).
    let n = num_possible_cpus.clamp(1, VMALLOC_NODES_CAP as u32);
    // 2. the expansion gate (:5469-5481).
    if n > 1 {
        match kmalloc_objs(
            slub_state,
            model,
            zonelist,
            SIZEOF_VMAP_NODE,
            n,
            GFP_NOWAIT,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE,
        ) {
            Ok(Some(addr)) => {
                // :5473-5476 — the globals on success.
                state.vmap_zone_size = VMAP_ZONE_SIZE;
                state.nr_vmap_nodes = n;
                state.allocated = true;
                state.alloc_addr = addr;
            }
            Ok(None) => {
                // :5477-5479 — the pr_err branch (the node layer
                // disabled; the defaults preserved).
                state.pr_err_count += 1;
            }
            Err(err) => return Err(err),
        }
    }
    // 3. the init loop (:5484-5499 — for_each_vmap_node :986-989).
    for i in 0..state.nr_vmap_nodes as usize {
        let vn = &mut state.nodes[i];
        vn.busy.root = 0; // RB_ROOT (:5485 — ≡ the static zero, recorded)
        vn.busy.head_init = true; // INIT_LIST_HEAD (:5486)
        vn.busy.lock = QSpinlock::new(); // spin_lock_init (:5487)
        vn.lazy.root = 0; // RB_ROOT (:5490)
        vn.lazy.head_init = true; // INIT_LIST_HEAD (:5491)
        vn.lazy.lock = QSpinlock::new(); // spin_lock_init (:5492)
        for p in vn.pool.iter_mut() {
            p.head_init = true; // INIT_LIST_HEAD (:5494)
            p.len = 0; // WRITE_ONCE (:5495)
        }
        vn.pool_lock = QSpinlock::new(); // spin_lock_init (:5498)
    }
    Ok(())
}
// =============================================================================
// M-B.20e — the vmap_area wrapper family + the free-space flow
// (design rbtree-slice.md §5/§7 — the M-B.19b stop point unlock).
//
// The list model (OPEN ITEM (i) RESOLVED): the minimal self-linking
// list — the kernel list_head semantics (list.h:165-176 __list_add /
// :189-193 list_add / :331-335 list_del_init / the INIT_LIST_HEAD
// self-link) over the id space. The head sentinel identity =
// [`LIST_HEAD`] (u32::MAX — distinct from every area id); the area
// list nodes are identified by the vmap_area id (the C list_entry <->
// container_of bijection — rb_entry likewise: one list node per area,
// one rb node per area). The C's `struct rb_node **link` slot ↔ the
// (parent, left) pair (the rbtree crate's bijection — find_va_links
// :1206-1210: parent NULL ⟺ the root slot).
//
// The representation decisions (recorded):
// - `subtree_max_size` (vmalloc.h:85) lives in the augment store
//   ([`VmapAugment::subtree`] — the rbtree callbacks are the sole
//   writers; the payload field is not duplicated — the C's single
//   field ↔ the model's store array).
// - The MAX per-node scalar: the C computes `va_size(va)` =
//   va_end - va_start (vmalloc.c:1071-1074) at compute time; the
//   split model's [`VmapAugment::scalar`] mirrors it — the sync
//   points: alloc + the merge field changes (the complete set for
//   the wrapper family; the resize path is a later unit).
// - `kmem_cache_free` (the merge frees) = the LIFO free stack (the
//   slub per-cpu freelist reduction — single-threaded slice).
// - The `WARN_ON_ONCE(!free)` zalloc-failure branch (:5423/:5438):
//   the model's alloc is fail-loud (the corpus-unreachable — design
//   §5). The overlap WARN (:1234) + the __unlink_va WARN_ON (:1322):
//   the model RECORDS (warn counters) + the C's control flow (the
//   overlap → NULL; the unlink-empty → early return).
// =============================================================================

use rbtree::{NODE_NONE, RbAugment, RbTree};

/// The head-sentinel identity (the model's `struct list_head *` head
/// — distinct from every area id; the C's `next != head` comparisons
/// vmalloc.c:1490/:1511).
pub const LIST_HEAD: u32 = u32::MAX;

/// `find_va_links` (vmalloc.c:1198-1243) result: the C's
/// `struct rb_node **` link slot in the model's vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaLinks {
    /// The empty root (:1208-1211 — `*parent = NULL`, the root slot).
    Root,
    /// The placement slot — (parent, left); the C's `*parent =
    /// &tmp_va->rb_node` (:1241) + the link direction.
    Slot(u32, bool),
    /// The overlap (:1233-1238 — the WARN + NULL; the caller records).
    Overlap,
}

/// `struct vmap_area` (vmalloc.h:71-89) — the slice's fields:
/// va_start :72 / va_end :73 / the list node :76 (the model: the ids;
/// the raw zeroed state (0, 0) ≡ the C's {NULL, NULL} — list_add
/// overwrites before any read) / subtree_max_size :85 (the store —
/// the representation decision above). The rb node ↔ the rbtree
/// crate's node id (the bijection).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VmapArea {
    pub va_start: u64,
    pub va_end: u64,
    pub list_next: u32,
    pub list_prev: u32,
}

impl VmapArea {
    /// The kmem_cache_zalloc zero state (the C's zeroed object).
    pub const fn new() -> Self {
        Self {
            va_start: 0,
            va_end: 0,
            list_next: 0,
            list_prev: 0,
        }
    }
}

impl Default for VmapArea {
    fn default() -> Self {
        Self::new()
    }
}

/// The MAX-shape augment store (the RB_DECLARE_CALLBACKS_MAX
/// instantiation — vmalloc.c:1086-1087: subtree_max_size = max va_size
/// over the subtree). The scalar = the va_size mirror (the
/// representation decision above); the subtree = the subtree_max_size
/// home (the rbtree callbacks sole writers).
pub struct VmapAugment<const CAP: usize> {
    pub scalar: [u64; CAP],
    pub subtree: [u64; CAP],
}

impl<const CAP: usize> VmapAugment<CAP> {
    pub const fn new() -> Self {
        Self {
            scalar: [0; CAP],
            subtree: [0; CAP],
        }
    }
}

impl<const CAP: usize> Default for VmapAugment<CAP> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const CAP: usize> RbAugment for VmapAugment<CAP> {
    /// `_copy_single` (rbtree_augmented.h:146-150).
    fn copy(&mut self, old: u32, new: u32) {
        self.subtree[new as usize] = self.subtree[old as usize];
    }

    /// `_compute_max` (rbtree_augmented.h:168-186 — the per-node
    /// scalar (va_size mirror) + the children's augmented values; the
    /// exit-stabilized early return).
    fn compute(&mut self, node: u32, left: u32, right: u32, exit: bool) -> bool {
        let mut max = self.scalar[node as usize];
        if left != NODE_NONE && self.subtree[left as usize] > max {
            max = self.subtree[left as usize];
        }
        if right != NODE_NONE && self.subtree[right as usize] > max {
            max = self.subtree[right as usize];
        }
        if exit && self.subtree[node as usize] == max {
            return true;
        }
        self.subtree[node as usize] = max;
        false
    }
}

/// The free-space state: the tree + the augment store + the area pool,
/// the list head sentinel, the alloc/free bookkeeping, the WARN
/// counters. CAP = the pool bound (the fail-loud exhaustion — the
/// corpus-unreachable, design §5).
pub struct VmapAreaState<const CAP: usize> {
    /// The topology (the rbtree crate — the free_vmap_area_root
    /// analogue).
    pub tree: RbTree<CAP>,
    /// The augment store (the subtree_max_size home).
    pub store: VmapAugment<CAP>,
    /// The area pool (the vmap_area cache objects — the ids 0..CAP).
    pub areas: [VmapArea; CAP],
    /// The head sentinel (the free_vmap_area_list analogue —
    /// self-linked: next = prev = LIST_HEAD).
    pub head_next: u32,
    pub head_prev: u32,
    /// The next bump slot (the alloc).
    pub used: u32,
    /// The free stack (the kmem_cache_free model — LIFO recorded).
    free: [u32; CAP],
    free_len: u32,
    /// The overlap WARN counter (vmalloc.c:1234).
    pub warn_overlap: u32,
    /// The __unlink_va WARN_ON counter (vmalloc.c:1322).
    pub warn_unlink_empty: u32,
}

impl<const CAP: usize> VmapAreaState<CAP> {
    /// The fresh state (the head sentinel self-linked — the
    /// INIT_LIST_HEAD state; the areas zeroed — the static zero).
    pub const fn new() -> Self {
        Self {
            tree: RbTree::new(),
            store: VmapAugment::new(),
            areas: [VmapArea::new(); CAP],
            head_next: LIST_HEAD,
            head_prev: LIST_HEAD,
            used: 0,
            free: [0; CAP],
            free_len: 0,
            warn_overlap: 0,
            warn_unlink_empty: 0,
        }
    }

    // -- the alloc/free (the kmem_cache_zalloc/free model) --

    /// `kmem_cache_zalloc(vmap_area_cachep, GFP_NOWAIT)` (:5422/:5437)
    /// — the free stack first, then the bump; exhaustion = fail-loud
    /// (the WARN_ON_ONCE(!free) branch — design §5 recorded).
    pub fn alloc_va(&mut self, va_start: u64, va_end: u64) -> u32 {
        let id = if self.free_len > 0 {
            self.free_len -= 1;
            self.free[self.free_len as usize]
        } else {
            assert!(
                self.used < CAP as u32,
                "the vmap_area pool exhaustion (the corpus-unreachable — design §5)"
            );
            let id = self.used;
            self.used += 1;
            id
        };
        let a = &mut self.areas[id as usize];
        a.va_start = va_start;
        a.va_end = va_end;
        // The zalloc zero: the list fields (0, 0) ≡ {NULL, NULL}
        // (list_add overwrites before any read); subtree = 0 (the
        // store — the zalloc zero).
        a.list_next = 0;
        a.list_prev = 0;
        self.store.subtree[id as usize] = 0;
        self.sync_scalar(id);
        id
    }

    /// `kmem_cache_free(vmap_area_cachep, va)` (:1496/:1527) — the
    /// LIFO free stack (the slub per-cpu freelist reduction —
    /// recorded).
    fn free_va(&mut self, id: u32) {
        self.free[self.free_len as usize] = id;
        self.free_len += 1;
    }

    /// The scalar mirror sync (the va_size = va_end - va_start —
    /// vmalloc.c:1071-1074; the sync points: alloc + the merge field
    /// changes — the representation decision above).
    fn sync_scalar(&mut self, id: u32) {
        let a = &self.areas[id as usize];
        self.store.scalar[id as usize] = a.va_end - a.va_start;
    }

    // -- the list ops (the kernel list.h semantics) --

    /// `list_add(new, head)` = `__list_add(new, head, head->next)`
    /// (list.h:189-193/:165-176 — the C's write order: next->prev,
    /// new->next, new->prev, prev->next; the head = the LIST_HEAD
    /// sentinel or an area's list node).
    fn list_add(&mut self, new: u32, head: u32) {
        let next = if head == LIST_HEAD {
            self.head_next
        } else {
            self.areas[head as usize].list_next
        };
        if next == LIST_HEAD {
            self.head_prev = new;
        } else {
            self.areas[next as usize].list_prev = new;
        }
        self.areas[new as usize].list_next = next;
        self.areas[new as usize].list_prev = head;
        if head == LIST_HEAD {
            self.head_next = new;
        } else {
            self.areas[head as usize].list_next = new;
        }
    }

    /// `list_del_init(entry)` (list.h:331-335 — __list_del_entry +
    /// INIT_LIST_HEAD self-link; the __unlink_va :1331).
    fn list_del_init(&mut self, e: u32) {
        let p = self.areas[e as usize].list_prev;
        let n = self.areas[e as usize].list_next;
        if p == LIST_HEAD {
            self.head_next = n;
        } else {
            self.areas[p as usize].list_next = n;
        }
        if n == LIST_HEAD {
            self.head_prev = p;
        } else {
            self.areas[n as usize].list_prev = p;
        }
        self.areas[e as usize].list_next = e;
        self.areas[e as usize].list_prev = e;
    }

    // -- the wrapper family (vmalloc.c) --

    /// `find_va_links` (:1198-1243 — the range-comparison descent +
    /// the overlap check). `from` = NODE_NONE → the root path; else
    /// the from-slot path (:1212-1214 — the C dereferences `from`;
    /// the model fails loud on NONE).
    pub fn find_va_links(&self, id: u32, from: u32) -> VaLinks {
        let mut n = if from == NODE_NONE {
            self.tree.root()
        } else {
            assert!(from != NODE_NONE, "find_va_links: from NONE (the C UB)");
            from
        };
        if from == NODE_NONE && n == NODE_NONE {
            return VaLinks::Root; // :1208-1211
        }
        // The do-while (:1221-1239) — the last node + the last
        // direction (the C's link slot ↔ the (parent, left) pair);
        // the loop body assigns both before any exit.
        let mut last: u32;
        let mut last_dir: bool;
        loop {
            last = n;
            let tmp = &self.areas[last as usize];
            let va = &self.areas[id as usize];
            if va.va_end <= tmp.va_start {
                n = self.tree.child(last, true);
                last_dir = true;
            } else if va.va_start >= tmp.va_end {
                n = self.tree.child(last, false);
                last_dir = false;
            } else {
                return VaLinks::Overlap; // :1233-1238
            }
            if n == NODE_NONE {
                break;
            }
        }
        // :1241-1242 — *parent = the last node; the link = the slot.
        VaLinks::Slot(last, last_dir)
    }

    /// `get_va_next_sibling` (:1245-1261 — the C NULL ⟺ parent NONE;
    /// the right slot → the parent's list->next; the left slot → the
    /// parent's own list node).
    pub fn get_va_next_sibling(&self, parent: u32, left: bool) -> Option<u32> {
        if parent == NODE_NONE {
            return None; // :1250-1257
        }
        Some(if left {
            parent
        } else {
            self.areas[parent as usize].list_next
        })
    }

    /// `__link_va` (:1263-1301 — the future-prev head computation
    /// :1272-1276 + the rb_link_node/insert :1278-1297 + the list_add
    /// :1300 "Address-sort this list").
    fn link_va(&mut self, id: u32, parent: u32, left: bool, head: u32, augment: bool) {
        // The head computation (:1272-1276): parent NONE → the
        // caller's head; the left slot → the parent's list->prev; the
        // right slot → the parent's own list node.
        let list_head = if parent == NODE_NONE {
            head
        } else if left {
            self.areas[parent as usize].list_prev
        } else {
            parent
        };
        // The insert (:1278-1297).
        self.tree.link_node(id, parent, left); // rb_link_node :1279
        if augment {
            self.tree.insert_augmented(id, &mut self.store); // :1292-1293
            self.store.subtree[id as usize] = 0; // :1294
        } else {
            self.tree.insert_color(id); // :1296
        }
        // :1300 — list_add(&va->list, head).
        self.list_add(id, list_head);
    }

    /// `unlink_va` (:1335-1339 — the non-augmented) +
    /// `unlink_va_augment` (:1341-1345 — the augmented; the corpus's
    /// U op).
    pub fn unlink_va(&mut self, id: u32) {
        self.unlink_va_internal(id, false);
    }

    pub fn unlink_va_augment(&mut self, id: u32) {
        self.unlink_va_internal(id, true);
    }

    /// `__unlink_va` (:1319-1333 — the WARN_ON empty guard + the
    /// erase + the list_del_init :1331 + the RB_CLEAR_NODE :1332).
    fn unlink_va_internal(&mut self, id: u32, augment: bool) {
        if self.tree.is_empty_node(id) {
            // WARN_ON(RB_EMPTY_NODE) (:1322-1323) — record + the C's
            // early return.
            self.warn_unlink_empty += 1;
            return;
        }
        if augment {
            self.tree.erase_augmented(id, &mut self.store); // :1326-1327
        } else {
            self.tree.erase(id);
        }
        self.list_del_init(id); // :1331
        self.tree.clear_node(id); // :1332
    }

    /// `__merge_or_add_vmap_area` (:1458-1540 — the forward coalescing
    /// :1490-1502 + the backward :1511-1533 + the insert :1535-1537).
    /// The C's NULL (the overlap) → None; the returned area = the C's
    /// `va` (the fresh or the merged sibling).
    pub fn merge_or_add(&mut self, id: u32, augment: bool) -> Option<u32> {
        // :1472-1474.
        let (parent, left) = match self.find_va_links(id, NODE_NONE) {
            VaLinks::Root => (NODE_NONE, false),
            VaLinks::Slot(p, l) => (p, l),
            VaLinks::Overlap => {
                self.warn_overlap += 1; // :1234 (the caller's WARN)
                return None;
            }
        };
        let mut merged = false;
        let mut va = id;
        // :1479-1481 — next == NULL → goto insert.
        if let Some(next) = self.get_va_next_sibling(parent, left) {
            // The forward coalescing (:1490-1502).
            if next != LIST_HEAD {
                let sibling = next;
                if self.areas[sibling as usize].va_start == self.areas[va as usize].va_end {
                    self.areas[sibling as usize].va_start = self.areas[va as usize].va_start;
                    self.sync_scalar(sibling);
                    self.free_va(va); // :1496
                    va = sibling; // :1499
                    merged = true; // :1500
                }
            }
            // The backward coalescing (:1511-1533) — next->prev !=
            // head (the C dereferences next — valid: the sentinel or
            // an area node).
            let np = if next == LIST_HEAD {
                self.head_prev
            } else {
                self.areas[next as usize].list_prev
            };
            if np != LIST_HEAD {
                let sibling2 = np;
                if self.areas[sibling2 as usize].va_end == self.areas[va as usize].va_start {
                    // The va_end capture BEFORE the unlink+free (the
                    // C's order: :1522 unlink → :1524 extend → :1527
                    // free).
                    let va_end = self.areas[va as usize].va_end;
                    if merged {
                        self.unlink_va_internal(va, augment); // :1521-1522
                    }
                    self.areas[sibling2 as usize].va_end = va_end; // :1524
                    self.sync_scalar(sibling2);
                    self.free_va(va); // :1527
                    va = sibling2; // :1530
                    merged = true; // :1531
                }
            }
        }
        // :1535-1537 — insert (the head = the state's sentinel — the
        // slice's head is always free_vmap_area_list, recorded).
        if !merged {
            self.link_va(va, parent, left, LIST_HEAD, augment);
        }
        Some(va)
    }

    /// `merge_or_add_vmap_area` (:1542-1547 — the non-augmented).
    pub fn merge_or_add_vmap_area(&mut self, id: u32) -> Option<u32> {
        self.merge_or_add(id, false)
    }

    /// `merge_or_add_vmap_area_augment` (:1549-1558 — the augmented +
    /// the propagate_from :1555).
    pub fn merge_or_add_vmap_area_augment(&mut self, id: u32) -> Option<u32> {
        let va = self.merge_or_add(id, true)?;
        self.augment_tree_propagate_from(va);
        Some(va)
    }

    /// `augment_tree_propagate_from` (:1401-1414 — the propagate
    /// :1409; the DEBUG check :1411-1413 compile-dead — design §3).
    pub fn augment_tree_propagate_from(&mut self, id: u32) {
        self.tree.propagate_augmented(&mut self.store, id, NODE_NONE);
    }

    /// `insert_vmap_area` (:1416-1426 — the non-augmented).
    pub fn insert_vmap_area(&mut self, id: u32) {
        match self.find_va_links(id, NODE_NONE) {
            VaLinks::Root => self.link_va(id, NODE_NONE, false, LIST_HEAD, false),
            VaLinks::Slot(p, l) => self.link_va(id, p, l, LIST_HEAD, false),
            VaLinks::Overlap => self.warn_overlap += 1,
        }
    }

    /// `insert_vmap_area_augment` (:1428-1445 — the from-slot variant
    /// :1436-1437 + the root path :1438-1439 + the link/propagate
    /// :1441-1444).
    pub fn insert_vmap_area_augment(&mut self, id: u32, from: u32) {
        let links = if from != NODE_NONE {
            self.find_va_links(id, from)
        } else {
            self.find_va_links(id, NODE_NONE)
        };
        match links {
            VaLinks::Root => {
                self.link_va(id, NODE_NONE, false, LIST_HEAD, true);
                self.augment_tree_propagate_from(id); // :1443
            }
            VaLinks::Slot(p, l) => {
                self.link_va(id, p, l, LIST_HEAD, true);
                self.augment_tree_propagate_from(id); // :1443
            }
            VaLinks::Overlap => self.warn_overlap += 1,
        }
    }

    /// `vmap_init_free_space` (:5407-5447 — the vmlist gap loop
    /// :5420-5434 + the final-gap branch :5436-5446). The vmlist
    /// parameter = the busy areas (addr, size) — the payload's vmlist
    /// ≡ empty (design §5; the mechanism lands faithfully). The
    /// ULONG_MAX bound :5410; the `vmap_end - vmap_start > 0` gate
    /// :5436 (wrapping — the C's unsigned arithmetic).
    pub fn vmap_init_free_space(&mut self, vmlist: &[(u64, u64)]) {
        let mut vmap_start: u64 = 1; // :5409
        const VMAP_END: u64 = u64::MAX; // ULONG_MAX :5410
        for &(addr, size) in vmlist {
            // :5421 — (unsigned long)busy->addr - vmap_start > 0.
            if addr.wrapping_sub(vmap_start) > 0 {
                let free = self.alloc_va(vmap_start, addr); // :5422
                self.insert_vmap_area_augment(free, NODE_NONE); // :5427-5429
            }
            vmap_start = addr.wrapping_add(size); // :5433
        }
        if VMAP_END.wrapping_sub(vmap_start) > 0 {
            // :5436-5446 — the final gap.
            let free = self.alloc_va(vmap_start, VMAP_END); // :5437
            self.insert_vmap_area_augment(free, NODE_NONE); // :5442-5444
        }
    }
}

impl<const CAP: usize> Default for VmapAreaState<CAP> {
    fn default() -> Self {
        Self::new()
    }
}

// ===========================================================================
// M-B.18f.2: the first per-cpu variables — the vmalloc_init tail's
// per-cpu state (design docs/design/percpu-slice.md §7.3 f.2). The
// payload places these as zero-filled templates in its .data..percpu
// section (link.ld); the C counterparts are the DEFINE_PER_CPU
// declarations with EMPTY initializers (zero bytes), initialized at
// runtime by the vbq loop body (vmalloc.c:5542-5552 — the loop BODY
// stays blocked on the llist/workqueue/xarray primitives; recorded).
// The layouts below are layout-faithful to the frozen C (sizes/offsets
// host-tested in tests/percpu_var_tests.rs); the semantic fields land
// with the loop body (f.4+).
// ===========================================================================

/// `struct vmap_block_queue` (vmalloc.c:2609-2619) — 40 bytes, align 8
/// (the C struct's natural alignment: pointers; the C `DEFINE_PER_CPU`
/// :2634 keeps it).
///
/// Field layout (the C field order; the pad is the list_head's align 8):
///
/// - `lock` :2610 — spinlock_t = 4 B (the qspinlock union,
///   include/asm-generic/qspinlock_types.h:14-44; !CONFIG_DEBUG_SPINLOCK
///   / !CONFIG_DEBUG_LOCK_ALLOC — defconfig :5310/:5314).
/// - `_pad` 4..8 — the gap before list_head (align 8).
/// - `free` :2611 — struct list_head = 16 B (two pointers, list.h; the
///   C's INIT_LIST_HEAD (vbq loop :5548) overwrites before any read —
///   the zeroed template ≡ the C's zeroed static).
/// - `vmap_blocks` :2618 — struct xarray = 16 B (xarray.h:300-305:
///   xa_lock 4 + xa_flags 4 + xa_head 8). The XARRAY PRIMITIVE is
///   deferred (the loop body xa_init :5552) — layout-only fields.
#[repr(C, align(8))]
pub struct VmapBlockQueue {
    /// spinlock_t lock (vmalloc.c:2610).
    pub lock: QSpinlock,
    /// The pad before list_head (align 8; never read — the C's implicit
    /// struct padding).
    _pad: u32,
    /// struct list_head free (vmalloc.c:2611) — next/prev.
    pub free_next: u64,
    pub free_prev: u64,
    /// struct xarray vmap_blocks (vmalloc.c:2618; xarray.h:300-305):
    /// xa_lock/xa_flags/xa_head — the xarray primitive deferred.
    pub xa_lock: QSpinlock,
    pub xa_flags: u32,
    pub xa_head: u64,
}

impl VmapBlockQueue {
    /// The zero state — the C's empty DEFINE_PER_CPU initializer
    /// (zero bytes; the loop body :5546-5552 initializes at runtime).
    pub const fn new() -> Self {
        Self {
            lock: QSpinlock::new(),
            _pad: 0,
            free_next: 0,
            free_prev: 0,
            xa_lock: QSpinlock::new(),
            xa_flags: 0,
            xa_head: 0,
        }
    }
}

impl Default for VmapBlockQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// `struct vfree_deferred` (vmalloc.c:89-93) — 40 bytes, align 8 (the
/// C `DEFINE_PER_CPU` :93 keeps it).
///
/// Field layout (the C field order):
///
/// - `list` :90 — struct llist_head = 8 B (llist.h:56-58: one pointer).
///   The LLIST PRIMITIVE is deferred (the loop body init_llist_head
///   :5550) — layout-only field.
/// - `wq` :91 — struct work_struct = 32 B (workqueue_types.h:16-23:
///   atomic_long_t data 8 + list_head entry 16 + work_func_t func 8;
///   !CONFIG_LOCKDEP). The WORKQUEUE PRIMITIVE is deferred (the loop
///   body INIT_WORK :5551) — layout-only fields.
#[repr(C, align(8))]
pub struct VfreeDeferred {
    /// struct llist_head list (vmalloc.c:90; llist.h:56-58) — first.
    pub list_first: u64,
    /// struct work_struct wq (vmalloc.c:91; workqueue_types.h:16-23) —
    /// data/entry/func.
    pub wq_data: u64,
    pub wq_entry_next: u64,
    pub wq_entry_prev: u64,
    pub wq_func: u64,
}

impl VfreeDeferred {
    /// The zero state — the C's empty DEFINE_PER_CPU initializer
    /// (zero bytes; the loop body :5549-5551 initializes at runtime).
    pub const fn new() -> Self {
        Self {
            list_first: 0,
            wq_data: 0,
            wq_entry_next: 0,
            wq_entry_prev: 0,
            wq_func: 0,
        }
    }
}

impl Default for VfreeDeferred {
    fn default() -> Self {
        Self::new()
    }
}
