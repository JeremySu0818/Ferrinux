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
//! - `vmap_init_free_space` (:5577 — the rbtree free-space heap),
//!   `vmap_initialized` (:5578 — set AFTER the free-space init), the
//!   `vmap-node` shrinker (:5580-5583) — DEFERRED (the rbtree/
//!   shrinker primitives).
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
//!   self-linking is list machinery — the pool consumers land with the
//!   rbtree/pool unit); `spin_lock_init` = [`QSpinlock::new`] (the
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