// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13c.4 — the init-chain wiring (`kmem_cache_init` assembly —
//! design §3.13, the c.2/c.3 refinement's remainder).
//!
//! The baseline assembly (frozen v7.3.9 `d88db0afbbce`):
//! `kmem_cache_init` (mm/slub.c:8741-8803) wires the slab era into
//! service:
//!
//! 1. the two static `__initdata` boot descriptors (`boot_kmem_cache`,
//!    `boot_kmem_cache_node` — slub.c:8743-8744) become the globals
//!    (`kmem_cache`, `kmem_cache_node` — :8748-8749);
//! 2. `create_boot_cache(kmem_cache_node, "kmem_cache_node", 64,
//!    0x20010, ...)` (:8768-8770) — the self-hosted bootstrap: its
//!    `do_kmem_cache_create` → `init_kmem_cache_nodes` runs the DOWN
//!    branch → `early_kmem_cache_node_alloc` (:7857-7894) — the cache's
//!    FIRST slab provides its OWN per-node struct (obj0), which hosts
//!    the slab's partial-list head;
//! 3. `slab_state = PARTIAL` (:8776);
//! 4. `create_boot_cache(kmem_cache, "kmem_cache", 200, 0x20010, ...)`
//!    (:8778-8782) — the PARTIAL branch allocates its per-node struct
//!    from the kmem_cache_node cache (obj1);
//! 5. `bootstrap` ×2 (:8644-8666 — called :8784-8785): the descriptor
//!    MOVES from the static `__initdata` struct to a slab object —
//!    the `kmem_cache_zalloc(kmem_cache, GFP_NOWAIT)` + the `memcpy`
//!    of the static contents + the partial-slab RE-PARENT
//!    (`p->slab_cache = s`) + the `list_add(&s->list, &slab_caches)`;
//! 6. `create_kmalloc_caches` (slab_common.c:1036-1067 — :8789): the
//!    39 caches (13 indexes × 3 types) via `new_kmalloc_cache` →
//!    `create_kmalloc_cache` (:971-1030, :743-755 — the descriptor
//!    zalloc + the boot-cache geometry + `SLAB_KMALLOC`); the trailing
//!    `slab_state = UP` (:1060 — "Kmalloc array is now usable");
//! 7. `bootstrap_kmalloc_sheaves` (:8791 — :8719-8733): per cache
//!    `bootstrap_cache_sheaves` (:8672-8717 — the capacity computation,
//!    the barn kmalloc, the per-CPU main sheafs; the capacity is
//!    assigned LAST — :8716 — the charging during the bootstrap runs
//!    with `s->sheaf_capacity == 0`);
//! 8. the banner `pr_info("SLUB: HWalign=..., Order=...-..., ...")`
//!    (:8799-8802 — the golden target line).
//!
//! The model conventions (all recorded):
//! - the descriptor IDENTITY = the cache registry id; the zalloc'd
//!   descriptor OBJECT ADDRESS is discarded (the baseline's descriptor
//!   pointer = the object address — not observable within the slice);
//! - the per-node struct (`struct kmem_cache_node` object) identity =
//!   the `node_lists[cache_id]` slot; the struct OBJECT ADDRESS is
//!   discarded (the object consumption — the kmem_cache_node cache's
//!   slab inuse — IS observable and modeled);
//! - the barn identity = the `barns[cache_id]` slot; the kmalloc'd
//!   `sizeof(node_barn)` address is discarded (the charging path is the
//!   observable accounting — the c.2 sheaf-pool discipline);
//! - `bootstrap`'s descriptor move: the static slot's `node_lists` /
//!   `cache_sheaves` / `barns` state MOVES to the new id; the static
//!   slot resets to fresh (the baseline's static struct is dead after
//!   the bootstrap — nothing references it; the reset is the closest
//!   observable equivalent — recorded);
//! - the `slab_state` global is modeled as [`SlubState::slab_state`]
//!   (the transitions: DOWN → PARTIAL (:8776) → UP (slab_common.c:1060);
//!   FULL only via `slab_late_init` (:9977-9990 — sysfs/kset — OUT OF
//!   SLICE — recorded));
//! - the boot-window panics (`create_boot_cache`'s creation panic —
//!   slab_common.c:734-736; `create_kmalloc_cache`'s zalloc-OOM panic —
//!   :746-748; `bootstrap_cache_sheaves`' OOM panic — :8713-8715; the
//!   `early_kmem_cache_node_alloc` BUG_ONs — :7863/7867/7873) are
//!   mirrored as `panic!` (the outcome — halt — faithful; the exact
//!   printk formats are the console layer's — M-B.13e); the Err
//!   PROPAGATION (the model-violation fail-loud discipline — the slice
//!   convention): the faithful-NULL paths (the baseline's NULL/OOM
//!   outcomes) panic; the invariant-violation Errs propagate to the
//!   caller (the test harness / the payload layer).
//! - the DEAD/OUT-OF-SLICE inventory (the `kmem_cache_init` prologue +
//!   epilogue): `slab_obj_ext_has_codetag_init` (SLAB_OBJ_EXT unset →
//!   the stub — slub.c:2496), `debug_guardpage_minorder` (CONFIG_DEBUG_
//!   GUARD_PAGE unset → 0 — slub_max_order unchanged),
//!   `hash_pointers_finalize` (CONFIG_SLAB_FREELIST_HARDENED unset →
//!   the stub), `hotplug_node_notifier` (:8772 — the registration side
//!   effect out of scope; no memory hotplug in the window),
//!   `setup_kmalloc_cache_index_table` (:8788 — NO-OP — recorded),
//!   `init_freelist_randomization` (:8794 — CONFIG_SLAB_FREELIST_RANDOM
//!   unset → the stub), `cpuhp_setup_state_nocalls` (:8796-8797 — the
//!   model: the registration flag
//!   [`SlubState::cpuhp_slub_dead_registered`] at step 13, the
//!   callbacks landed in [`crate::flush`]; the cpuhp core's dispatch
//!   has no hotplug events in the window), the sysfs/debugfs paths (`slab_state <= UP` → skipped —
//!   :8895-8897; the FULL-state `slab_late_init` — out of slice),
//!   `CONFIG_SLAB_BUCKETS` unset (the `kmalloc_buckets` cache — not
//!   created), `CONFIG_KMALLOC_PARTITION_RANDOM` unset (the seed —
//!   not drawn), `CONFIG_MEMCG` unset (`mem_cgroup_kmem_disabled()` ≡
//!   true — the SLAB_NO_MERGE/SLAB_MAY_ACCOUNT block skipped —
//!   slab_common.c:1011-1016 + memcontrol.h:1827-1830),
//!   `CONFIG_HARDENED_USERCOPY` unset (the useroffset/usersize —
//!   dropped — M-B.13b), `CONFIG_SLUB_STATS` unset (the cpu_stats —
//!   not allocated).
//!
//! Every item cites the frozen baseline.

use buddy::BuddyObjModel;
use core::fmt::Write;

use crate::boot::{self, EINVAL};
use crate::cache::{
    calculate_min_partial, calculate_sheaf_capacity, KmemCache, KmemCacheArgs, SlabFlags,
    SLAB_HWCACHE_ALIGN, SLAB_NO_SHEAVES,
};
use crate::geometry::OrderConfig;
use crate::init::{self, cache_line_size, SLUB_MAX_ORDER, SLUB_MIN_OBJECTS, SLUB_MIN_ORDER};
use crate::kmalloc::{
    self, KmallocCacheType, KMALLOC_CREATE_INDEXES, KMALLOC_INFO_SIZE, KMALLOC_NAMES,
    KMALLOC_SHIFT_HIGH,
};
use crate::sheaf::{
    self, __alloc_empty_sheaf, init_percpu_sheaves, new_slab, Barn, SlabAllocContext, SlubState,
    KMALLOC_CACHE_MISSING, NR_POSSIBLE_CPUS,
};
use crate::slab::{
    build_slab_freelist, NodeLists, SlabError, SlabObjIter, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT,
};

// ---------------------------------------------------------------------------
// The init-window constants.
// ---------------------------------------------------------------------------

/// `slab_state` enum values (include/linux/slab.h:389-394 — the
/// `enum slab_state { DOWN, PARTIAL, UP, FULL }`).
pub const SLAB_STATE_DOWN: u32 = 0;
/// `PARTIAL` (slab.h:391 — "Able to allocate the per node structures"
/// — slub.c:8775-8776).
pub const SLAB_STATE_PARTIAL: u32 = 1;
/// `UP` (slab.h:392 — "Kmalloc array is now usable" — slab_common.c:
/// 1059-1060).
pub const SLAB_STATE_UP: u32 = 2;
/// `FULL` (slab.h:393 — the `slab_late_init` transition — slub.c:9989 —
/// OUT OF SLICE: the sysfs/kset era — recorded).
pub const SLAB_STATE_FULL: u32 = 3;

/// The global-cache-id sentinel (the baseline's NULL `kmem_cache` /
/// `kmem_cache_node` pointers before the statics are wired — slub.c:
/// 8748-8749; fail-loud boundary — the baseline would oops on a NULL
/// dereference).
pub const CACHE_NONE: u32 = u32::MAX;

/// The boot-cache flags (slub.c:8768-8770 + :8778-8782 —
/// `SLAB_HWCACHE_ALIGN | SLAB_NO_SHEAVES | SLAB_NO_OBJ_EXT`): the
/// `SLAB_NO_OBJ_EXT` MEMBER IS ABSENT in this baseline (CONFIG_SLAB_
/// OBJ_EXT unset — the flag does not exist — the M-B.13b disassembly
/// evidence: `docs/evidence/mb13b-boot-cache-geometry-20261217/`) →
/// the value = 0x20010.
pub const BOOT_CACHE_FLAGS: SlabFlags = SLAB_HWCACHE_ALIGN | SLAB_NO_SHEAVES;

/// `sizeof(struct kmem_cache_node)` = 64 (the reference-binary
/// disassembly fact — the M-B.13b evidence; the `kmem_cache_node` boot
/// cache's size input — slub.c:8769 + the `early_kmem_cache_node_alloc`
/// BUG_ON floor — :7863).
pub const KMEM_CACHE_NODE_SIZE: u32 = 64;

/// The `kmem_cache` boot-cache size input (slub.c:8780-8781 —
/// `offsetof(struct kmem_cache, per_node) + nr_node_ids * sizeof(struct
/// kmem_cache_per_node_ptrs)`): 184 + 1 × 16 = 200 (the reference-
/// binary disassembly fact — the M-B.13b evidence: offsetof(per_node)
/// 184; per_node_ptrs = {node, barn} = 2 pointers = 16; nr_node_ids 1).
pub const BOOT_KMEM_CACHE_SIZE: u32 = 200;

/// `sizeof(struct node_barn)` = 56 (slub.c:421-428 — the derivation:
/// lock 4 + sheaves_full 16 + sheaves_empty 16 + sheaf_partial 8 +
/// nr_full 4 + nr_empty 4 = 52 → the 8-alignment → 56; the
/// `bootstrap_cache_sheaves` barn charging size — :8691 + the
/// `init_kmem_cache_nodes` barn charging — :7957).
pub const NODE_BARN_SIZE: u32 = 56;

/// `nr_cpu_ids` = 4 (the harness smp=4 — the banner input — slub.c:
/// 8801; the slice convention — the same source as
/// [`NR_POSSIBLE_CPUS`]).
pub const NR_CPU_IDS: u32 = 4;

/// `nr_node_ids` = 1 (the single-node slice — the banner input —
/// slub.c:8801; the boot-cache size input — :8780-8781).
pub const NR_NODE_IDS: u32 = 1;

/// `ENOMEM` (include/uapi/asm-generic/errno-base.h — 12): the
/// `do_kmem_cache_create` sheaf-init error (slub.c:8888-8889), reported
/// by the `create_boot_cache` panic.
pub const ENOMEM: i32 = 12;

// ---------------------------------------------------------------------------
// The descriptor zalloc (the `kmem_cache_zalloc(kmem_cache, ...)`
// counterpart).
// ---------------------------------------------------------------------------

/// `kmem_cache_zalloc(kmem_cache, GFP_NOWAIT)` (include/linux/slab.h —
/// the `__kmem_cache_alloc_node(k, gfp, NUMA_NO_NODE)` + the
/// `memset(object, 0, k->object_size)`) for the DESCRIPTOR caches
/// (`bootstrap` — slub.c:8646; `create_kmalloc_cache` — slab_common.c:
/// 746).
///
/// The model: the descriptor OBJECT is allocated from the `kmem_cache`
/// global cache (the consumption — the slab inuse — observable); the
/// object ADDRESS is DISCARDED (the descriptor identity = the registry
/// id — recorded); the zeroing = [`KmemCache::new_zero`] (the full
/// `object_size` = 200 bytes — the whole descriptor).
///
/// The baseline's NULL (the allocation failure): the caller's OOM path
/// (`create_kmalloc_cache` — the panic — slab_common.c:746-748;
/// `bootstrap` — NO check — the memcpy-to-NULL oops — slub.c:8646 +
/// :8649 — the outcome-equivalent halt — recorded). Err
/// [`SlabError::ZallocOom`] signals the NULL; the invariant-violation
/// Errs propagate (the fail-loud discipline — recorded).
pub fn desc_zalloc(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
) -> Result<u32, SlabError> {
    // The kmem_cache global (fail-loud: CACHE_NONE → the baseline's
    // NULL dereference oops — unreachable within the chain: the
    // callers run after the global is wired).
    let kc_id = state.kmem_cache_id;
    if kc_id == CACHE_NONE {
        return Err(SlabError::CacheIdOutOfRange(kc_id));
    }
    let kc = sheaf::cache_snapshot(state, kc_id)?;
    // __kmem_cache_alloc_node: ac = { .orig_size = k->object_size,
    // .alloc_flags = SLAB_ALLOC_DEFAULT } (the slab.h counterpart —
    // the orig_size observably inert — the c.2 recording).
    let ac = SlabAllocContext {
        orig_size: kc.object_size,
        alloc_flags: SLAB_ALLOC_DEFAULT,
    };
    let obj = sheaf::slab_alloc_node(
        state,
        model,
        zonelist,
        kc_id,
        crate::sheaf::GFP_NOWAIT,
        NUMA_NO_NODE,
        ac,
    )?;
    // The baseline's NULL → the caller's OOM path (recorded above).
    if obj.is_none() {
        return Err(SlabError::ZallocOom);
    }
    // [obj — the descriptor ADDRESS — discarded (recorded).]
    // The memset(0, object_size) → the zeroed descriptor:
    let id = state.registry.insert(KmemCache::new_zero())?;
    Ok(id)
}

// ---------------------------------------------------------------------------
// do_kmem_cache_create — the tail (the M-B.13b geometry's remainder).
// ---------------------------------------------------------------------------

/// `do_kmem_cache_create` (slub.c:8814-8901) — the TAIL: the parts
/// AFTER the M-B.13b geometry path (`create_boot_cache` /
/// `create_kmalloc_cache_geometry` — the name/size/object_size/flags/
/// align + `calculate_sizes`).
///
/// The baseline flow (cited):
///
/// 1. `s->min_partial = min_t(unsigned long, MAX_PARTIAL, ilog2(s->size)
///    / 2); s->min_partial = max_t(unsigned long, MIN_PARTIAL,
///    s->min_partial)` (:8861-8862 — the [`calculate_min_partial`]).
/// 2. [the `disable_higher_order_debug` block (:8836-8846): 0 without
///    a slub_debug= cmdline — DEAD — recorded; the
///    `system_has_freelist_aba` block (:8848-8853): CONFIG_SLUB_DEBUG
///    off → dead — recorded.]
/// 3. `s->cpu_sheaves = alloc_percpu(struct slub_percpu_sheaves)`
///    (:8864-8867): the model — [`SlubState::cache_sheaves`] is
///    embedded (the per-CPU area ≡ the SlubState slot — the alloc_percpu
///    counterpart; the zero-init state = `CacheSheaves::ZERO` — the
///    NULL pointers → the [`SHEAF_NONE`](crate::sheaf::SHEAF_NONE)
///    sentinels — recorded; the -ENOMEM failure path unreachable: the
///    embedded area).
/// 4. [the `init_cache_random_seq` (:8870-8872): the `slab_state >= UP`
///    gate + CONFIG_SLAB_FREELIST_RANDOM unset → the stub — DEAD —
///    recorded.]
/// 5. `init_kmem_cache_nodes(s)` (:8880 — false → goto out, err stays
///    -EINVAL — :8817).
/// 6. [CONFIG_SLUB_STATS `alloc_kmem_cache_stats` (:8883-8885): unset —
///    recorded.]
/// 7. `init_percpu_sheaves(s)` (:8888 — the error → -ENOMEM — :8889).
/// 8. `err = 0`; `if (slab_state <= UP) goto out` (:8891-8893 — the
///    sysfs/debugfs skip during init; the FULL-state `slab_late_init`
///    sysfs era — OUT OF SLICE — recorded).
///
/// The callers (the boot window): `create_boot_cache`'s panic
/// (slab_common.c:734-736) / `create_kmalloc_cache`'s panic — the
/// faithful-errno Errs → [`panic_creation`]; the invariant-violation
/// Errs → propagate (the fail-loud discipline — recorded).
pub fn do_kmem_cache_create_tail(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<(), SlabError> {
    // 1. the min_partial (slub.c:8861-8862).
    {
        let s = state
            .registry
            .get_mut(cache_id)
            .map_err(|_| SlabError::CacheIdOutOfRange(cache_id))?;
        s.min_partial = calculate_min_partial(s.size);
    }
    // [2./3./4. — the recorded dead/inert steps above.]
    // 5. the node init (slub.c:8880).
    if !init_kmem_cache_nodes(state, model, zonelist, cache_id)? {
        // The false → goto out (err = -EINVAL — the initial value,
        // slub.c:8817 — the node-failure path never reassigns err).
        return Err(SlabError::NodeInitFailed);
    }
    // 7. the per-CPU sheaf init (slub.c:8888).
    init_percpu_sheaves(state, model, zonelist, cache_id)?;
    // 8. err = 0; the sysfs skip (slab_state <= UP — recorded).
    Ok(())
}

// ---------------------------------------------------------------------------
// init_kmem_cache_nodes / early_kmem_cache_node_alloc
// (slub.c:7930-7966 / :7857-7894).
// ---------------------------------------------------------------------------

/// `init_kmem_cache_nodes(s)` (slub.c:7930-7966) — the per-node struct
/// init + the barn allocation.
///
/// The baseline flow (cited):
///
/// 1. `for_each_node_mask(node, slab_nodes)` — the single node (0 —
///    the slice convention; the mask = {0} — slub.c:8757-8758).
/// 2. the DOWN branch (:7937-7940): `early_kmem_cache_node_alloc(node)`
///    then `continue` — the self-hosted bootstrap (the kmem_cache_node
///    cache's first slab provides its OWN per-node struct).
/// 3. the PARTIAL/UP branch (:7942-7948): `n = kmem_cache_alloc_node(
///    kmem_cache_node, GFP_KERNEL, node)`; `!n` → `return 0` (the
///    FAILURE COLLAPSE — every allocation NULL collapses to the false
///    signal — recorded); `init_kmem_cache_node(n)` (the fresh list
///    init — :7776-7786 — ≡ the model's fresh [`NodeLists`] —
///    recorded); `s->per_node[node].node = n` (the model: the node
///    struct identity = the `node_lists[cache_id]` slot — the object
///    ADDRESS discarded — recorded).
/// 4. the barn gate (:7951-7952): `slab_state == DOWN ||
///    !cache_has_sheaves(s)` → `return 1` — the within-window caches
///    (DOWN/PARTIAL + the kmalloc/boot capacities 0) ALL take this
///    exit; the barn loop (:7954-7964 — the FULL-state creation path —
///    the M-B.13f consumers) modeled faithfully: `barn = kmalloc_node(
///    sizeof(*barn), GFP_KERNEL, node)`; `!barn` → `return 0`;
///    `barn_init(barn)`; `s->per_node[node].barn = barn`.
///
/// The model's node-struct allocation: the object consumption via
/// [`sheaf::slab_alloc_node`] (the kmem_cache_node global cache — the
/// inuse observable); the Err propagation (the baseline collapses the
/// NULL — the slice discipline: the Err = the model violation —
/// fail-loud; the None = the baseline NULL — the false collapse —
/// recorded).
pub fn init_kmem_cache_nodes(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<bool, SlabError> {
    // [1. the for_each_node_mask — the single node (0).]
    if state.slab_state == SLAB_STATE_DOWN {
        // 2. the DOWN branch — the self-hosted bootstrap.
        early_kmem_cache_node_alloc(state, model, zonelist, 0)?;
        // [the continue — the single-node loop ends.]
    } else {
        // 3. the PARTIAL/UP branch.
        let kn_id = state.kmem_cache_node_id;
        if kn_id == CACHE_NONE {
            // The fail-loud boundary (the baseline: the NULL
            // kmem_cache_node global — oops; unreachable: the
            // PARTIAL state is entered only after the statics are
            // wired — slub.c:8748-8749).
            return Err(SlabError::CacheIdOutOfRange(kn_id));
        }
        let kn = sheaf::cache_snapshot(state, kn_id)?;
        let ac = SlabAllocContext {
            orig_size: kn.object_size,
            alloc_flags: SLAB_ALLOC_DEFAULT,
        };
        let n = sheaf::slab_alloc_node(
            state,
            model,
            zonelist,
            kn_id,
            crate::sheaf::GFP_KERNEL,
            0,
            ac,
        )?;
        // The !n collapse (the baseline: return 0 — recorded).
        if n.is_none() {
            return Ok(false);
        }
        // [init_kmem_cache_node(n) — the fresh NodeLists (recorded);
        //  s->per_node[node].node = n — the address discarded
        //  (recorded).]
    }

    // 4. the barn gate (slub.c:7951-7952).
    let s = sheaf::cache_snapshot(state, cache_id)?;
    if state.slab_state == SLAB_STATE_DOWN || s.sheaf_capacity == 0 {
        return Ok(true);
    }

    // The barn loop (slub.c:7954-7964 — the FULL-state path — the
    // M-B.13f consumers; the charging address discarded — recorded).
    match sheaf::kmalloc_charge(
        state,
        model,
        zonelist,
        NODE_BARN_SIZE,
        crate::sheaf::GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        0,
    )? {
        Some(_addr) => {
            // barn_init(barn) (slub.c:3296-3304 — the ≡ fresh Barn +
            // the allocated flag).
            state.barns[cache_id as usize] = Barn::new();
            state.barns[cache_id as usize].allocated = true;
        }
        // The !barn collapse (the baseline: return 0 — recorded).
        None => return Ok(false),
    }
    Ok(true)
}

/// `early_kmem_cache_node_alloc(node)` (slub.c:7857-7894) — the
/// self-hosted bootstrap of the kmem_cache_node cache's per-node
/// struct (the DOWN state — the first slab provides its own node
/// struct).
///
/// The baseline flow (cited):
///
/// 1. `BUG_ON(kmem_cache_node->size < sizeof(struct kmem_cache_node))`
///    (:7863 — 64 < 64 false — the config invariant; mirrored as the
///    fail-loud panic).
/// 2. `slab = new_slab(kmem_cache_node, GFP_NOWAIT, SLAB_ALLOC_DEFAULT,
///    node)` (:7865); `BUG_ON(!slab)` (:7867 — the mirror: the panic;
///    unreachable in the golden window).
/// 3. [the `slab_nid(slab) != node` pr_err (:7868-7871) — the single
///    node: ≡ equal — dead — recorded.]
/// 4. `init_slab_obj_iter(kmem_cache_node, slab, &iter, true)` (:7873),
///    then `n = next_slab_obj(kmem_cache_node, &iter)` (:7875 — obj0),
///    `BUG_ON(!n)` (:7876), `set_freepointer(kmem_cache_node, n, NULL)`
///    (:7877 — obj0's freeptr = NULL — the model: the index space
///    `-1`).
/// 5. `slab->inuse = 1` (:7879) + `build_slab_freelist(kmem_cache_node,
///    slab, &iter)` (:7880 — the iter at obj1 — the chain obj1..obj63,
///    head obj1).
/// 6. [the `init_object` (CONFIG_SLUB_DEBUG — :7882-7884) + the
///    `kasan_slab_alloc` (:7886) — dead — recorded.]
/// 7. `kmem_cache_node->per_node[node].node = n` (:7887 — the model:
///    the node struct identity = the `node_lists[cache_id]` slot — the
///    address discarded — recorded) + `init_kmem_cache_node(n)` (:7888
///    — the fresh NodeLists — recorded).
/// 8. `inc_slabs_node(kmem_cache_node, node, slab->objects)` (:7889 —
///    the model: the counters ACTIVE — the c.1 convention; the
///    reference config's SLUB_DEBUG-off stub (slub.c:2068-2072) is a
///    NO-OP — recorded).
/// 9. `__add_partial(n, slab, ADD_TO_HEAD)` (:7894 — the list head +
///    the nr_partial++; "No locks need to be taken here as it has just
///    been initialized and there is no concurrent access" — :7891-7893
///    — the single-threaded ≡).
pub fn early_kmem_cache_node_alloc(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    node: i32,
) -> Result<(), SlabError> {
    // The kmem_cache_node global (the self-hosted cache — the caller:
    // init_kmem_cache_nodes' DOWN branch).
    let cache_id = state.kmem_cache_node_id;
    if cache_id == CACHE_NONE {
        return Err(SlabError::CacheIdOutOfRange(cache_id));
    }
    let s = sheaf::cache_snapshot(state, cache_id)?;

    // 1. the BUG_ON floor (slub.c:7863).
    if s.size < KMEM_CACHE_NODE_SIZE {
        panic!(
            "BUG: early_kmem_cache_node_alloc: kmem_cache_node->size ({}) < sizeof(struct kmem_cache_node) ({})",
            s.size, KMEM_CACHE_NODE_SIZE
        );
    }

    // 2. the new_slab (the cache's FIRST slab — the buddy).
    let alloc = match new_slab(
        state,
        model,
        zonelist,
        cache_id,
        crate::sheaf::GFP_NOWAIT,
        SLAB_ALLOC_DEFAULT,
        node,
    )? {
        Some(a) => a,
        // The BUG_ON(!slab) (:7867 — the mirror: the halt; the
        // golden-window unreachability recorded).
        None => panic!("BUG: early_kmem_cache_node_alloc: new_slab(kmem_cache_node) returned NULL"),
    };
    let base_pfn = alloc.base_pfn;
    let idx = state.table.find_by_pfn(base_pfn)?;

    // 4. the iter + obj0 (the node struct).
    let mut iter = SlabObjIter::new();
    let _n_addr = iter.next_address(base_pfn, s.size); // obj0 — the iter advances to obj1.
                                                       // [BUG_ON(!n) (:7876) — the iter always yields obj0 (a fresh slab)
                                                       //  — dead.]
                                                       // set_freepointer(kmem_cache_node, n, NULL) (:7877).
    state
        .table
        .set_freepointer(&mut model.page_data, idx, 0, -1)?;

    // 5. the inuse + the freelist build (the iter at obj1).
    state.table.set_inuse(idx, 1)?;
    build_slab_freelist(
        &mut state.table,
        &mut model.page_data,
        idx,
        &mut iter,
        1,
        None,
    )?;

    // [6./7. — the recorded dead/abstracted steps.]
    // 8. the node counters (slab->objects — the full slab).
    let objects = state.table.entry(idx)?.objects;
    state.node_lists[cache_id as usize].inc_slabs(objects);

    // 9. the __add_partial(ADD_TO_HEAD) (slub.c:3602-3610 — the list
    //    head + the nr_partial++ — the model: the NodeLists head push;
    //    the on_partial flag).
    state.node_lists[cache_id as usize].add_partial(base_pfn)?;
    state.table.set_on_partial(idx, true)?;

    Ok(())
}

// ---------------------------------------------------------------------------
// bootstrap (slub.c:8644-8666).
// ---------------------------------------------------------------------------

/// `bootstrap(static_cache)` (slub.c:8644-8666) — the descriptor MOVE
/// from the static `__initdata` struct to a slab object.
///
/// The baseline flow (cited):
///
/// 1. `s = kmem_cache_zalloc(kmem_cache, GFP_NOWAIT)` (:8646 — the
///    [`desc_zalloc`] — the object consumption from the `kmem_cache`
///    global; NO NULL check — the memcpy-to-NULL oops on failure — the
///    mirror: the panic — the outcome-equivalent halt — recorded).
/// 2. `memcpy(s, static_cache, kmem_cache->object_size)` (:8649 — the
///    WHOLE descriptor (200 bytes — the `kmem_cache` cache's
///    object_size): the model — the static descriptor's fields copy to
///    the new registry slot (the KmemCache Copy)).
/// 3. `for_each_kmem_cache_node(s, node, n) { list_for_each_entry(p,
///    &n->partial, slab_list) p->slab_cache = s; }` (:8651-8657 — the
///    RE-PARENT: the static cache's partial slabs re-point to the new
///    descriptor; the SLUB_DEBUG full-list loop (:8659-8662) — dead).
///    The model: the static slot's `node_lists`/`cache_sheaves`/`barns`
///    state MOVES to the new id (the per_node/cpu_sheaves/barn pointer
///    copy counterpart — recorded) + the partial-list slabs'
///    `cache_id` static → new.
/// 4. `list_add(&s->list, &slab_caches)` (:8664 — the model: the
///    registry membership — the desc_zalloc insert IS the membership —
///    recorded).
///
/// Returns the new descriptor's cache id (the baseline's `s` pointer).
pub fn bootstrap(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    static_id: u32,
) -> Result<u32, SlabError> {
    // 1. the zalloc (the faithful-NULL panic / the Err propagation —
    //    recorded).
    let s_id = match desc_zalloc(state, model, zonelist) {
        Ok(id) => id,
        // The baseline: no NULL check — the memcpy-to-NULL oops
        // (outcome-equivalent halt — recorded).
        Err(SlabError::ZallocOom) => panic!(
            "bootstrap: kmem_cache_zalloc(kmem_cache) returned NULL (the baseline: the memcpy-to-NULL oops)"
        ),
        Err(e) => return Err(e),
    };

    // 2. the memcpy (the whole static descriptor → the new slot).
    let static_desc = sheaf::cache_snapshot(state, static_id)?;
    {
        let s = state
            .registry
            .get_mut(s_id)
            .map_err(|_| SlabError::CacheIdOutOfRange(s_id))?;
        *s = static_desc;
    }

    // 3. the state move (the per_node/cpu_sheaves/barn pointer-copy
    //    counterpart — recorded) + the reset of the dead static slot.
    state.node_lists[s_id as usize] = state.node_lists[static_id as usize];
    state.cache_sheaves[s_id as usize] = state.cache_sheaves[static_id as usize];
    state.barns[s_id as usize] = state.barns[static_id as usize];
    state.node_lists[static_id as usize] = NodeLists::new();
    state.cache_sheaves[static_id as usize] = sheaf::CacheSheaves::ZERO;
    state.barns[static_id as usize] = Barn::new();

    // The RE-PARENT walk (slub.c:8651-8657): the moved partial list's
    // slabs → cache_id = s_id. (The baseline walks n->partial under
    // the copied per_node pointer — the model: the moved node_lists
    // slot — the same list contents.)
    let len = state.node_lists[s_id as usize].partial_len();
    for i in 0..len {
        let pfn = state.node_lists[s_id as usize].partial_at(i)?;
        let idx = state.table.find_by_pfn(pfn)?;
        state.table.entry_mut(idx)?.cache_id = s_id;
    }

    // [4. the list_add — the registry membership (recorded).]
    Ok(s_id)
}

// ---------------------------------------------------------------------------
// The kmalloc-cache creation chain (slab_common.c:971-1030, :743-755,
// :1036-1067).
// ---------------------------------------------------------------------------

/// The `create_boot_cache` panic errno mapping (slab_common.c:734-736
/// — "Creation of kmalloc slab %s size=%u failed. Reason %d\n"): the
/// node-init failure → `-EINVAL` (the err INITIAL — slub.c:8817 — the
/// node-failure path never reassigns); the sheaf-init failure →
/// `-ENOMEM` (slub.c:8888-8889 — any `alloc_empty_sheaf` failure).
/// `None`: the invariant-violation Err (the fail-loud propagation —
/// the tail's surface: [`SlabError::NodeInitFailed`] /
/// [`SlabError::SheafBootstrapFailed`] are the faithful-NULL signals;
/// anything else is a model violation — recorded).
fn creation_errno(e: &SlabError) -> Option<i32> {
    match e {
        SlabError::NodeInitFailed => Some(-EINVAL),
        SlabError::SheafBootstrapFailed => Some(-ENOMEM),
        _ => None,
    }
}

/// The `create_kmalloc_cache`/`create_boot_cache` creation-panic
/// counterpart (slab_common.c:734-736): the faithful-errno panic /
/// the Err propagation (recorded above).
fn panic_or_propagate(name: &str, size: u32, e: SlabError) -> Result<(), SlabError> {
    match creation_errno(&e) {
        Some(code) => {
            panic!(
                "Creation of kmalloc slab {} size={} failed. Reason {}\n",
                name, size, code
            )
        }
        None => Err(e),
    }
}

/// `create_kmalloc_cache(name, size, flags)` (slab_common.c:743-755) —
/// the single kmalloc cache's creation.
///
/// The baseline flow (cited):
///
/// 1. `s = kmem_cache_zalloc(kmem_cache, GFP_NOWAIT)` (:746); `!s` →
///    `panic("Out of memory when creating slab %s\n", name)` (:747-748).
/// 2. `create_boot_cache(s, name, size, flags | SLAB_KMALLOC, 0, size)`
///    (:751 — the FULL do_kmem_cache_create; the useroffset/usersize —
///    CONFIG_HARDENED_USERCOPY unset — dropped — M-B.13b). The mirror:
///    the geometry via [`kmalloc::create_kmalloc_cache_geometry`] (the
///    M-B.13b path — the internal panic on the geometry failure) +
///    [`do_kmem_cache_create_tail`].
/// 3. `list_add(&s->list, &slab_caches)` (:752 — the registry
///    membership — recorded).
/// 4. `s->refcount = 1` (:753 — OUT OF SLICE: the merge/lifetime
///    counter — recorded — the same discipline as create_boot_cache's
///    refcount -1).
pub fn create_kmalloc_cache(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    order_cfg: &OrderConfig,
    ty: KmallocCacheType,
    idx: usize,
) -> Result<u32, SlabError> {
    let name = KMALLOC_NAMES[ty as usize][idx];
    // 1. the descriptor zalloc (the faithful-NULL panic / the Err
    //    propagation — recorded).
    let s_id = match desc_zalloc(state, model, zonelist) {
        Ok(id) => id,
        Err(SlabError::ZallocOom) => panic!("Out of memory when creating slab {}", name),
        Err(e) => return Err(e),
    };
    // 2. the geometry + the tail (the panic on the faithful-errno
    //    failure / the Err propagation — recorded).
    {
        let s = state
            .registry
            .get_mut(s_id)
            .map_err(|_| SlabError::CacheIdOutOfRange(s_id))?;
        kmalloc::create_kmalloc_cache_geometry(s, ty, idx, order_cfg);
        // create_kmalloc_cache (slab_common.c:753): refcount = 1 (the
        // mergeable state — overrides create_boot_cache's -1; M-B.13f.2).
        s.refcount = 1;
    }
    if let Err(e) = do_kmem_cache_create_tail(state, model, zonelist, s_id) {
        panic_or_propagate(name, KMALLOC_INFO_SIZE[idx], e)?;
    }
    // [3./4. — the recorded steps.]
    Ok(s_id)
}

/// `new_kmalloc_cache(idx, type)` (slab_common.c:971-1030) — the
/// per-index creation + the map population.
///
/// The baseline flow (cited):
///
/// 1. the type branches (:975-999): MEMCG unset → the CGROUP branch
///    dead; SLAB_OBJ_EXT unset → the NO_OBJ_EXT branch dead; ZONE_DMA=y
///    → the DMA branch (`flags |= SLAB_CACHE_DMA` — via
///    [`kmalloc::kmalloc_cache_type_flags`]). The `!mem_cgroup_kmem_
///    disabled()` block (:1011-1016) — skipped (memcontrol.h:1827-1830
///    — disabled ≡ true — recorded).
/// 2. the minalign re-index (:1018-1021): DEAD — `kmalloc_minalign()`
///    8 == `ARCH_KMALLOC_MINALIGN` (the MIPS-only path — recorded):
///    `aligned_size = kmalloc_info[idx].size`, `aligned_idx = idx`.
/// 3. `if (!kmalloc_caches[type][aligned_idx]) kmalloc_caches[type]
///    [aligned_idx] = create_kmalloc_cache(kmalloc_info[aligned_idx].
///    name[type], aligned_size, flags)` (:1023-1025 — the guard: the
///    slot not yet created — the map population).
/// 4. `if (idx != aligned_idx) kmalloc_caches[type][idx] =
///    kmalloc_caches[type][aligned_idx]` (:1027-1028 — the alias copy —
///    DEAD: idx == aligned_idx — recorded).
pub fn new_kmalloc_cache(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    order_cfg: &OrderConfig,
    ty: KmallocCacheType,
    idx: usize,
) -> Result<(), SlabError> {
    // [1./2. — the recorded dead branches (the flags via the geometry).]
    // 3. the slot guard (the map — the MISSING sentinel).
    if state.kmalloc_maps.caches[ty as usize][idx] != KMALLOC_CACHE_MISSING {
        return Ok(());
    }
    let id = create_kmalloc_cache(state, model, zonelist, order_cfg, ty, idx)?;
    state.kmalloc_maps.caches[ty as usize][idx] = id;
    // [4. the alias copy — DEAD (idx == aligned_idx) — recorded.]
    Ok(())
}

/// `create_kmalloc_caches()` (slab_common.c:1036-1067) — the kmalloc
/// array creation + the `slab_state = UP`.
///
/// The baseline flow (cited):
///
/// 1. `for (type = KMALLOC_NORMAL; type < NR_KMALLOC_TYPES; type++)`
///    (:1043 — the type-major order): idx 1 (`KMALLOC_MIN_SIZE` 8 <= 32
///    — :1045-1046), idx 2 (8 <= 64 — :1047-1048), then
///    `for (i = KMALLOC_SHIFT_LOW; i <= KMALLOC_SHIFT_HIGH; i++)`
///    (:1051-1052 — 3..=13) — the [`KMALLOC_CREATE_INDEXES`] sequence
///    (13 per type; 39 total — type-major).
/// 2. [CONFIG_KMALLOC_PARTITION_RANDOM (:1054-1056): unset — recorded.]
/// 3. `slab_state = UP` (:1059-1060 — "Kmalloc array is now usable").
/// 4. [CONFIG_SLAB_BUCKETS (:1062-1065): unset — the kmalloc_buckets
///    cache NOT created — recorded.]
pub fn create_kmalloc_caches(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    order_cfg: &OrderConfig,
) -> Result<(), SlabError> {
    for ty in kmalloc::ALL_KMALLOC_TYPES {
        for idx in KMALLOC_CREATE_INDEXES {
            new_kmalloc_cache(state, model, zonelist, order_cfg, ty, idx)?;
        }
    }
    // 3. the UP transition.
    state.slab_state = SLAB_STATE_UP;
    Ok(())
}

// ---------------------------------------------------------------------------
// The sheaf bootstrap (slub.c:8672-8733).
// ---------------------------------------------------------------------------

/// `bootstrap_cache_sheaves(s)` (slub.c:8672-8717) — the per-cache
/// sheaf-era bootstrap (the barn + the per-CPU main sheafs).
///
/// The baseline flow (cited):
///
/// 1. `VM_WARN_ON_ONCE(cache_has_sheaves(s))` (:8679 — the caller's
///    gate — [`bootstrap_kmalloc_sheaves`] checks — recorded).
/// 2. `capacity = calculate_sheaf_capacity(s, &empty_args)` (:8681 —
///    the [`calculate_sheaf_capacity`] — the kmalloc-bucket rounding:
///    the capacities 60/28/12/4 per the size class).
/// 3. `if (!capacity) return` (:8684-8686 — "capacity can be 0 due to
///    debugging or SLUB_TINY" — the kmalloc caches: never 0 — recorded).
/// 4. the barn loop (:8688-8699 — `for_each_node_mask(node,
///    slab_barn_nodes)` — node 0): `barn = kmalloc_node(sizeof(*barn),
///    GFP_KERNEL, node)` (:8691 — the NODE_BARN_SIZE 56 → the kmalloc-64
///    charging); `!barn` → `failed = true; goto out` (:8693-8696);
///    `barn_init(barn)`; `s->per_node[node].barn = barn` (:8698-8699 —
///    the model: the `barns[cache_id]` slot — the address discarded —
///    recorded).
/// 5. the sheaf loop (:8701-8711 — `for_each_possible_cpu` —
///    [`NR_POSSIBLE_CPUS`]): `pcs->main = __alloc_empty_sheaf(s,
///    GFP_KERNEL, SLAB_ALLOC_DEFAULT, capacity)` (:8706 — the explicit
///    capacity — the charging during the bootstrap runs with
///    `s->sheaf_capacity == 0` — the capacity assigned LAST — :8716);
///    `!pcs->main` → `failed = true; break` (:8708-8710).
/// 6. `out:` (:8713-8715): `if (failed) panic("Out of memory when
///    creating kmem_cache %s\n", s->name)` — "It's still early in boot
///    so treat this like same as a failure to create the kmalloc cache
///    in the first place" (:8712 — the mirror: the inline panic — the
///    same outcome — recorded; the Err propagation: the model-violation
///    Errs — the slice fail-loud discipline — recorded).
/// 7. `s->sheaf_capacity = capacity` (:8716).
pub fn bootstrap_cache_sheaves(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<(), SlabError> {
    // [1. the VM_WARN gate — the caller's check (recorded).]
    let s = sheaf::cache_snapshot(state, cache_id)?;
    let args = KmemCacheArgs::new(); // empty_args = {} (:8676).
    let capacity = calculate_sheaf_capacity(&s, &args);
    // 3. the zero-capacity exit.
    if capacity == 0 {
        return Ok(());
    }

    // 4. the barn loop (node 0 — the charging; the faithful-NULL
    //    panic / the Err propagation — recorded).
    match sheaf::kmalloc_charge(
        state,
        model,
        zonelist,
        NODE_BARN_SIZE,
        crate::sheaf::GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        0,
    ) {
        Ok(Some(_addr)) => {}
        Ok(None) => panic!("Out of memory when creating kmem_cache {}", s.name),
        Err(e) => return Err(e),
    }
    // barn_init + the per_node[node].barn (the slot — recorded).
    state.barns[cache_id as usize] = Barn::new();
    state.barns[cache_id as usize].allocated = true;

    // 5. the sheaf loop (the per-CPU main — the explicit capacity).
    for cpu in 0..NR_POSSIBLE_CPUS {
        match __alloc_empty_sheaf(
            state,
            model,
            zonelist,
            cache_id,
            crate::sheaf::GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            capacity,
        ) {
            Ok(Some(id)) => {
                state.cache_sheaves[cache_id as usize].percpu[cpu].main = id;
            }
            Ok(None) => panic!("Out of memory when creating kmem_cache {}", s.name),
            Err(e) => return Err(e),
        }
    }
    // [6. the failed panic — inline above (recorded).]
    // 7. the capacity assignment (LAST — recorded).
    state
        .registry
        .get_mut(cache_id)
        .map_err(|_| SlabError::CacheIdOutOfRange(cache_id))?
        .sheaf_capacity = capacity;
    Ok(())
}

/// `bootstrap_kmalloc_sheaves()` (slub.c:8719-8733) — the all-cache
/// sheaf bootstrap.
///
/// The baseline flow (cited): `for (type = KMALLOC_NORMAL; type <
/// NR_KMALLOC_TYPES; type++)` (:8722) + `for (int idx = 0; idx <
/// KMALLOC_SHIFT_HIGH + 1; idx++)` (:8723 — 0..=13): `s =
/// kmalloc_caches[type][idx]`; `if (s && !cache_has_sheaves(s))
/// bootstrap_cache_sheaves(s)` (:8726-8728 — "Do not bootstrap twice
/// when caches are aliased"). The idx 0 slot: never created (the
/// creation loop starts at 1 — slab_common.c:1045-1052) → NULL → skip
/// (recorded). The type-major order = [`kmalloc::ALL_KMALLOC_TYPES`].
pub fn bootstrap_kmalloc_sheaves(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
) -> Result<(), SlabError> {
    for ty in kmalloc::ALL_KMALLOC_TYPES {
        for idx in 0..=(KMALLOC_SHIFT_HIGH as usize) {
            let s_id = state.kmalloc_maps.caches[ty as usize][idx];
            // The s gate (the idx 0 — the MISSING sentinel — recorded).
            if s_id == KMALLOC_CACHE_MISSING {
                continue;
            }
            // The cache_has_sheaves gate (the capacity — the aliasing
            // double-bootstrap prevention — none on the reference boot).
            let s = sheaf::cache_snapshot(state, s_id)?;
            if s.sheaf_capacity != 0 {
                continue;
            }
            bootstrap_cache_sheaves(state, model, zonelist, s_id)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// kmem_cache_init (slub.c:8741-8803) — the assembly.
// ---------------------------------------------------------------------------

/// `kmem_cache_init()` (slub.c:8741-8803) — the slab-era init chain.
///
/// The baseline flow (cited — the module header's inventory):
///
/// 1. [the prologue dead branches — recorded above.]
/// 2. the statics (:8743-8744 — `boot_kmem_cache`, `boot_kmem_cache_node`
///    — the `__initdata` zero structs): the model — the registry inserts
///    (the declaration order: the `kmem_cache` static first — id 0; the
///    `kmem_cache_node` static — id 1 — the registry ids are a model
///    artifact; the statics' relative order is not observable within
///    the slice — recorded).
/// 3. `kmem_cache_node = &boot_kmem_cache_node; kmem_cache =
///    &boot_kmem_cache` (:8748-8749 — the globals — the model:
///    [`SlubState::kmem_cache_id`] / [`SlubState::kmem_cache_node_id`]).
/// 4. [the slab_nodes/slab_barn_nodes masks (:8757-8761 — single node
///    → {0} — the slice convention — recorded).]
/// 5. `create_boot_cache(kmem_cache_node, "kmem_cache_node", 64,
///    0x20010, 0, 0)` (:8768-8770 — the geometry + the tail — the
///    creation panic — recorded).
/// 6. [the `hotplug_node_notifier` (:8772 — recorded).]
/// 7. `slab_state = PARTIAL` (:8776 — "Able to allocate the per node
///    structures").
/// 8. `create_boot_cache(kmem_cache, "kmem_cache", 200, 0x20010, 0, 0)`
///    (:8778-8782).
/// 9. `kmem_cache = bootstrap(&boot_kmem_cache)` (:8784) + `kmem_cache_node
///    = bootstrap(&boot_kmem_cache_node)` (:8785) — the globals update
///    between the calls (the second bootstrap's zalloc runs against the
///    FIRST's result).
/// 10. [the `setup_kmalloc_cache_index_table` (:8788 — NO-OP — recorded).]
/// 11. `create_kmalloc_caches()` (:8789 — "Now we can use the kmem_cache
///     to allocate kmalloc slabs" — :8787).
/// 12. `bootstrap_kmalloc_sheaves()` (:8791).
/// 13. `init_freelist_randomization` (:8794 — CONFIG_SLAB_FREELIST_RANDOM
///     unset → the stub — recorded) + `cpuhp_setup_state_nocalls
///     (CPUHP_SLUB_DEAD, "slub:dead", slub_cpu_setup, slub_cpu_dead)`
///     (:8796-8797 — the model: [`SlubState::cpuhp_slub_dead_registered`]
///     set; the callbacks live in [`crate::flush`], the cpuhp core's
///     dispatch is out of the window).
/// 14. the banner `pr_info` (:8799-8802 — THE golden target line — the
///     model: [`init::write_slub_banner`] to `w`; the inputs:
///     `cache_line_size()` 64, `slub_min_order` 0, `slub_max_order` 3,
///     `slub_min_objects` 0, `nr_cpu_ids` 4, `nr_node_ids` 1).
pub fn kmem_cache_init<W: Write>(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    order_cfg: &OrderConfig,
    w: &mut W,
) -> Result<(), SlabError> {
    // [1. the prologue dead branches — recorded above.]
    // 2. the statics (the declaration order — recorded).
    let static_kc_id = state.registry.insert(KmemCache::new_zero())?;
    let static_kn_id = state.registry.insert(KmemCache::new_zero())?;
    // 3. the globals.
    state.kmem_cache_id = static_kc_id;
    state.kmem_cache_node_id = static_kn_id;
    // [4. the node masks — the single-node convention — recorded.]

    // 5. the kmem_cache_node boot cache (the self-hosted bootstrap —
    //    the DOWN branch: the early node alloc).
    {
        let s = state
            .registry
            .get_mut(static_kn_id)
            .map_err(|_| SlabError::CacheIdOutOfRange(static_kn_id))?;
        boot::create_boot_cache(
            s,
            "kmem_cache_node",
            KMEM_CACHE_NODE_SIZE,
            BOOT_CACHE_FLAGS,
            order_cfg,
        );
    }
    if let Err(e) = do_kmem_cache_create_tail(state, model, zonelist, static_kn_id) {
        panic_or_propagate("kmem_cache_node", KMEM_CACHE_NODE_SIZE, e)?;
    }
    // [6. the hotplug_node_notifier — recorded.]
    // 7. the PARTIAL transition.
    state.slab_state = SLAB_STATE_PARTIAL;

    // 8. the kmem_cache boot cache (the PARTIAL branch: the per-node
    //    struct from the kmem_cache_node cache — obj1).
    {
        let s = state
            .registry
            .get_mut(static_kc_id)
            .map_err(|_| SlabError::CacheIdOutOfRange(static_kc_id))?;
        boot::create_boot_cache(
            s,
            "kmem_cache",
            BOOT_KMEM_CACHE_SIZE,
            BOOT_CACHE_FLAGS,
            order_cfg,
        );
    }
    if let Err(e) = do_kmem_cache_create_tail(state, model, zonelist, static_kc_id) {
        panic_or_propagate("kmem_cache", BOOT_KMEM_CACHE_SIZE, e)?;
    }

    // 9. the bootstraps (the globals update between the calls).
    state.kmem_cache_id = bootstrap(state, model, zonelist, static_kc_id)?;
    state.kmem_cache_node_id = bootstrap(state, model, zonelist, static_kn_id)?;

    // [10. the setup_kmalloc_cache_index_table — NO-OP — recorded.]
    // 11. the kmalloc caches (+ the UP transition).
    create_kmalloc_caches(state, model, zonelist, order_cfg)?;
    // 12. the sheaf bootstrap.
    bootstrap_kmalloc_sheaves(state, model, zonelist)?;
    // [13a. the randomization (:8794 — CONFIG off → the stub —
    // recorded.)]
    // 13b. cpuhp_setup_state_nocalls(CPUHP_SLUB_DEAD, "slub:dead",
    // slub_cpu_setup, slub_cpu_dead) (:8796-8797): the registration
    // side effect the window keeps as a live flag — the callbacks are
    // the crate::flush drivers.
    state.cpuhp_slub_dead_registered = true;

    // 14. the banner (the golden target line). The baseline's pr_info
    //     has no failure path; the model writer's fmt error = the
    //     harness/console-layer violation (the console layer — M-B.13e)
    //     → the halt (the boot-window fail-loud discipline — recorded).
    let banner_res = init::write_slub_banner(
        w,
        cache_line_size(),
        SLUB_MIN_ORDER,
        SLUB_MAX_ORDER,
        SLUB_MIN_OBJECTS,
        NR_CPU_IDS,
        NR_NODE_IDS,
    );
    if banner_res.is_err() {
        panic!(
            "kmem_cache_init: the SLUB banner write failed (the harness/console-layer violation)"
        );
    }
    Ok(())
}
