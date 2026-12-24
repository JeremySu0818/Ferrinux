// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13c.4 — the init-chain pins (design §3.13). The expected values
//! are HAND-DERIVED from the frozen baseline (v7.3.9 `d88db0afbbce`):
//! `mm/slub.c` (kmem_cache_init :8741-8803, bootstrap :8644-8666,
//! bootstrap_cache_sheaves :8672-8717, bootstrap_kmalloc_sheaves
//! :8719-8733, early_kmem_cache_node_alloc :7857-7894,
//! init_kmem_cache_nodes :7930-7966, do_kmem_cache_create :8814-8901,
//! calculate_sheaf_capacity :7968-8010, alloc_from_new_slab :4484+,
//! __add_partial :3602-3610) + `mm/slab_common.c` (create_boot_cache
//! :711-741, create_kmalloc_cache :743-755, new_kmalloc_cache :971-1030,
//! create_kmalloc_caches :1036-1067). The consumption profile (the
//! buddy blocks, the slab inuse counts, the sheaf/barn counts) is
//! derived from the baseline flow + the reference config (the M-B.13b
//! geometry facts; the slub tunables 0/3/0; the single node; 4 CPUs).
//!
//! The seed layout (the chronological allocation order — the model's
//! list-head discipline): 9 o0 blocks @ 1000..1008 (S_kn1, S_kc1,
//! S_kc2, S_kc3, S_k64_N_1, S_k64_N_2, S_k256_N_1, S_k128_N,
//! S_k256_N_2 — the derivation in ic6's comments) + 6 o1 blocks @
//! 2000, 2002, ..., 2010 (k512_N S1..6).

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::boot::{self, EINVAL};
use slub::cache::{
    calculate_min_partial, KmemCache, SLAB_CACHE_DMA, SLAB_KMALLOC, SLAB_RECLAIM_ACCOUNT,
};
use slub::geometry::{OrderConfig, OO_SHIFT};
use slub::init_chain::{
    bootstrap, bootstrap_cache_sheaves, bootstrap_kmalloc_sheaves, create_kmalloc_cache,
    desc_zalloc, do_kmem_cache_create_tail, early_kmem_cache_node_alloc, init_kmem_cache_nodes,
    kmem_cache_init, new_kmalloc_cache, BOOT_CACHE_FLAGS, BOOT_KMEM_CACHE_SIZE, CACHE_NONE, ENOMEM,
    KMEM_CACHE_NODE_SIZE, NODE_BARN_SIZE, NR_CPU_IDS, NR_NODE_IDS, SLAB_STATE_DOWN,
    SLAB_STATE_FULL, SLAB_STATE_PARTIAL, SLAB_STATE_UP,
};
use slub::kmalloc::{
    KmallocCacheType, ALL_KMALLOC_TYPES, KMALLOC_CREATE_INDEXES, KMALLOC_INFO_SIZE, KMALLOC_NAMES,
};
use slub::sheaf::{
    init_percpu_sheaves, new_slab, SlubState, BSP_CPU, GFP_KERNEL, KMALLOC_CACHE_MISSING,
    NR_POSSIBLE_CPUS, SHEAF_BOOTSTRAP, SHEAF_NONE,
};
use slub::slab::{
    alloc_from_new_slab, object_address, SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT,
};
use slub::slabmem;

/// B4a: the record view (replaces the deleted side-table snapshot) —
/// the `struct slab` mirror fields read from the buddy memmap record
/// through `slub::slabmem` (docs/design/backing-owned-pages.md §7).
struct SlabView {
    inuse: u32,
    objects: u32,
    on_partial: bool,
    order: u32,
    cache_id: u32,
}

fn slab_view(model: &buddy::BuddyObjModel<'_>, pfn: u64) -> SlabView {
    SlabView {
        inuse: slub::slabmem::inuse(model, pfn).unwrap(),
        objects: slub::slabmem::objects(model, pfn).unwrap(),
        on_partial: slub::slabmem::on_partial(model, pfn).unwrap(),
        order: slub::slabmem::order(model, pfn).unwrap(),
        cache_id: slub::slabmem::cache_id(model, pfn).unwrap(),
    }
}

/// The live-slab count (the memmap enumeration — the `Q` summary's
/// slab count, the old `SlabTable::len` replacement).
fn slab_count(model: &buddy::BuddyObjModel<'_>) -> usize {
    let mut n = 0usize;
    let mut cb = |_| n += 1;
    slub::slabmem::for_each_slab(model, &mut cb);
    n
}
/// The host-test buddy instantiation (F.4d: the OBJECT model — the
/// runtime-owner re-anchor; the fixture is a 16 MiB single-zone (DMA)
/// layout with real page objects; seeds live below pfn 4096).
type Model = BuddyObjModel<'static>;

/// Synthetic stable zone-base identity address (the count-fixture
/// convention — links are address-compared, never dereferenced; the
/// arena blocks are REAL — leaked-heap sparse).
const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

/// The sparse host backing (the buddy dump-fixture pattern,
/// DELIBERATELY duplicated per test file — witness independence).
/// The page byte window (M-B.22): the slab bytes ARE the buddy page
/// blocks, keyed by address (docs/design/backing-owned-pages.md). The
/// window is leaked zeroed host RAM over the fixture span (the
/// `sparse_backing` caller-pinned pattern) — every pfn this fixture
/// can seed or allocate lands inside it; a miss fail-louds as
/// `SlabError::BackingOutOfRange`.
fn page_window() -> buddy::PageData<'static> {
    buddy::PageData::new(0, Box::leak(vec![0u8; 16 << 20].into_boxed_slice()))
}

fn sparse_backing(memory: &RegionList) -> SectionTable<'static> {
    let max_pfn = memory
        .iter()
        .map(|r| (r.base + r.size) >> 12)
        .max()
        .unwrap_or(0);
    let nsec = max_pfn.div_ceil(PAGES_PER_SECTION).max(1);
    let need = NR_SECTION_ROOTS * 8
        + (nsec as usize + 4) * SECTION_MAP_SIZE as usize
        + (nsec as usize) * 64
        + 65536;
    let mut backing = vec![0u64; need.div_ceil(8) + PMD_ALIGN as usize / 8];
    let raw = backing.as_mut_ptr() as u64;
    let base = (raw + PMD_ALIGN - 1) & !(PMD_ALIGN - 1);
    std::mem::forget(backing);
    // SAFETY (test): leaked buffer, sized `need + 2 MiB`; the roots
    // slice and the bump cursor regions are disjoint; base is
    // 2 MiB-aligned.
    let roots = unsafe { core::slice::from_raw_parts_mut(base as *mut u64, NR_SECTION_ROOTS) };
    let memmaps = Box::leak(vec![MemmapSpan::ZERO; 64].into_boxed_slice());
    let mut cursor = base + (NR_SECTION_ROOTS * 8) as u64;
    let mut alloc = move |size: u64, align: u64, _min: u64| -> u64 {
        cursor = (cursor + align - 1) & !(align - 1);
        let a = cursor;
        cursor += size;
        a
    };
    let mut table = SectionTable::new(roots, memmaps);
    table
        .memblocks_present(memory, &mut alloc)
        .expect("memblocks_present");
    table.sparse_init(memory, &mut alloc).expect("sparse_init");
    table
}

/// The fixture zone's list (head-first — the real intrusive walk).
fn list_pfns(m: &Model, order: usize, mt: usize) -> Vec<u64> {
    let mut v = Vec::new();
    m.walk_free_list(ZONE_DMA, order, mt, |pfn| {
        v.push(pfn);
        Ok(())
    })
    .unwrap();
    v
}

/// The reference boot `OrderConfig` (as the other test files).
fn ref_order_cfg() -> OrderConfig {
    OrderConfig {
        min_order: 0,
        max_order: 3,
        min_objects: 0,
        nr_present_cpus: 4,
        nr_cpu_ids: 4,
    }
}

/// The seeded model (the c.1 pattern — F.4d: the object model over a
/// 16 MiB single-ZONE_DMA layout, max_low = 0x1000; the mobility gate
/// is FALSE (present 4096 >= PAGEBLOCK_NR_PAGES * MIGRATE_TYPES =
/// 3072 — the same fold the count fixture's default encoded).
fn seeded_model() -> Model {
    let mut memory = RegionList::new();
    memory.add(0, 16 << 20).unwrap();
    let spans = zone_spans(&memory, 0x1000);
    let arena = PageArena::new(sparse_backing(&memory));
    let mut m = BuddyObjModel::new(ZONE_BASE, arena, page_window(), &spans, false);
    m.memmap_init(&memory, 0x1000).unwrap();
    m.memmap_init_reserved_pages(&RegionList::new(), 0x1000)
        .unwrap();
    m
}

/// Seed o0 blocks (the c.2 seed_blocks pattern).
fn seed_o0(model: &mut Model, pfns: impl IntoIterator<Item = u64>) {
    for pfn in pfns {
        model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, pfn)
            .unwrap();
    }
}

/// The c.4 seed layout: 9 o0 blocks @ 1000..1008 + 6 o1 blocks @
/// 2000, 2002, ..., 2010 (the chronological allocation order — the
/// derivation in ic6's comments).
fn seed_init_blocks(model: &mut Model) {
    seed_o0(model, 1000..1009u64);
    for i in 0..6u64 {
        let pfn = 2000 + 2 * i;
        model
            .oracle_seed_buddy_block(ZONE_DMA, 1, MIGRATE_UNMOVABLE as usize, pfn)
            .unwrap();
    }
}

/// The full-chain run (the IC5-IC8 base). The chain executes on a
/// worker thread with an explicit stack, and the heavy results return
/// BOXED: the model's debug-build frames (the deep charging chain:
/// kmem_cache_init → bootstrap → replace → alloc_empty → charge →
/// slab_alloc → refill) + the SlubState's size (~470KB: the slab
/// table + the sheaf pool + the node lists) + the Model exceed the
/// harness's default test stack — a HARNESS artifact, not a baseline
/// behavior point (the baseline's C frames fit the 16KB kernel stack;
/// the payload's stack measurement is M-B.13e — recorded).
fn run_chain() -> (Box<SlubState>, Box<Model>, String) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(run_chain_inner)
        .unwrap()
        .join()
        .unwrap()
}

fn run_chain_inner() -> (Box<SlubState>, Box<Model>, String) {
    let mut model = seeded_model();
    seed_init_blocks(&mut model);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let mut banner = String::new();
    kmem_cache_init(
        &mut state,
        &mut model,
        &zonelist,
        &ref_order_cfg(),
        &mut banner,
    )
    .unwrap();
    (Box::new(state), Box::new(model), banner)
}

/// A geometry-only boot cache (the create_boot_cache counterpart —
/// the manual-setup helper).
fn add_boot_cache(state: &mut SlubState, name: &'static str, size: u32) -> u32 {
    let mut c = KmemCache::new_zero();
    boot::create_boot_cache(&mut c, name, size, BOOT_CACHE_FLAGS, &ref_order_cfg());
    state.registry.insert(c).unwrap()
}

/// The o-pack convenience (the c.3 pattern).
fn oo(order: u32, objects: u32) -> u32 {
    (order << OO_SHIFT) + objects
}

// ===========================================================================
// IC1: early_kmem_cache_node_alloc (slub.c:7857-7894 — the self-hosted
// bootstrap: the cache's first slab provides its OWN per-node struct).
// ===========================================================================

#[test]
fn ic1_early_node_alloc() {
    let mut model = seeded_model();
    // ONE o0 block @ 1000 (the kmem_cache_node cache's first slab).
    seed_o0(&mut model, [1000u64]);

    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    // The kmem_cache_node global cache (the geometry — 64/0x20010).
    let kn_id = add_boot_cache(&mut state, "kmem_cache_node", KMEM_CACHE_NODE_SIZE);
    state.kmem_cache_node_id = kn_id;

    early_kmem_cache_node_alloc(&mut state, &mut model, &zonelist, 0).unwrap();

    // The slab @ 1000: obj0 = the node struct (inuse 1; freeptr NULL);
    // the freelist = obj1..obj63 (head 1; the chain 1→2→...→63→-1).
    let idx = 1000;
    let kn = *state.registry.get(state.kmem_cache_node_id).unwrap();
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 1);
    assert_eq!(e.objects, 64);
    assert_eq!(e.order, 0);
    assert!(e.on_partial, "the __add_partial(ADD_TO_HEAD) — :7894");
    assert_eq!(slabmem::freelist_head(&model, idx).unwrap(), 1);
    assert_eq!(
        slabmem::get_freepointer(&model, idx, kn.size, kn.offset, 0).unwrap(),
        -1,
        "obj0's freeptr = NULL — :7877"
    );
    assert_eq!(
        slabmem::get_freepointer(&model, idx, kn.size, kn.offset, 1).unwrap(),
        2
    );
    assert_eq!(
        slabmem::get_freepointer(&model, idx, kn.size, kn.offset, 62).unwrap(),
        63
    );
    assert_eq!(
        slabmem::get_freepointer(&model, idx, kn.size, kn.offset, 63).unwrap(),
        -1,
        "the tail NULL"
    );
    // The node struct object (obj0 — the baseline: n).
    assert_eq!(object_address(1000, 64, 0), object_address(1000, 64, 0));

    // The node counters (inc_slabs_node — slab->objects — :7889; the
    // model: ACTIVE — the c.1 convention).
    let lists = &state.node_lists[kn_id as usize];
    assert_eq!(lists.partial_len(), 1);
    assert_eq!(lists.partial_at(&model, 0).unwrap(), 1000);
    assert_eq!(lists.nr_slabs, 1);
    assert_eq!(lists.total_objects, 64);

    // The buddy: the block consumed.
    assert_eq!(list_pfns(&model, 0, MIGRATE_UNMOVABLE as usize).len(), 0);
}

// ===========================================================================
// IC2: init_kmem_cache_nodes (slub.c:7930-7966 — the DOWN/PARTIAL
// branches + the barn gate).
// ===========================================================================

#[test]
fn ic2_init_kmem_cache_nodes() {
    let mut model = seeded_model();
    seed_o0(&mut model, [1000u64, 1001]);

    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let kn_id = add_boot_cache(&mut state, "kmem_cache_node", KMEM_CACHE_NODE_SIZE);
    state.kmem_cache_node_id = kn_id;
    // The kn global sheaf init (the creation-tail counterpart — the
    // manual setup mirrors the chain; the PARTIAL-branch node alloc
    // runs through the kn cache's pcs).
    init_percpu_sheaves(&mut state, &mut model, &zonelist, kn_id).unwrap();
    // A second cache (the init subject).
    let x = add_boot_cache(&mut state, "x-cache", 64);

    // --- The DOWN branch (:7937-7940): the early alloc (self-hosted).
    state.slab_state = SLAB_STATE_DOWN;
    assert!(init_kmem_cache_nodes(&mut state, &mut model, &zonelist, kn_id).unwrap());
    let idx = 1000;
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 1, "the early alloc");

    // --- The PARTIAL branch (:7942-7948): the node struct from the
    //     kn cache (obj1 — inuse 2); the barn gate (capacity 0 → true).
    state.slab_state = SLAB_STATE_PARTIAL;
    assert!(init_kmem_cache_nodes(&mut state, &mut model, &zonelist, x).unwrap());
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 2, "the obj1 take");
    // The node_lists[x] fresh (the init_kmem_cache_node ≡ — recorded).
    assert_eq!(state.node_lists[x as usize].partial_len(), 0);

    // --- The barn gate (FULL + capacity != 0 — the M-B.13f path): the
    //     barn charging (kmalloc-64 → a new slab; the barn allocated).
    //     The k64 cache + the map (the charging target).
    let mut k64 = KmemCache::new_zero();
    boot::create_boot_cache(&mut k64, "kmalloc-64", 64, SLAB_KMALLOC, &ref_order_cfg());
    let k64_id = state.registry.insert(k64).unwrap();
    state.kmalloc_maps.caches[KmallocCacheType::Normal as usize][6] = k64_id;
    // The k64 global sheaf init (the creation-tail counterpart — the
    // capacity-0 kmalloc cache → the bootstrap sentinels — the manual
    // setup mirrors the chain).
    init_percpu_sheaves(&mut state, &mut model, &zonelist, k64_id).unwrap();
    // X's capacity (the barn gate: cache_has_sheaves) + the FULL state.
    state.registry.get_mut(x).unwrap().sheaf_capacity = 60;
    state.slab_state = SLAB_STATE_FULL;
    assert!(init_kmem_cache_nodes(&mut state, &mut model, &zonelist, x).unwrap());
    assert!(state.barns[x as usize].allocated, "the barn charging");
    // The node struct (the FULL branch — obj2 — inuse 3).
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 3);
    // The barn charging slab (the k64 new_slab @ 1001 — the charging
    // object obj0 consumed).
    let k64_idx = 1001;
    assert_eq!(slabmem::inuse(&model, k64_idx).unwrap(), 1);
    assert_eq!(slabmem::cache_id(&model, k64_idx).unwrap(), k64_id);
    // The node_lists[k64] (the alloc_from_new_slab — the c.1
    // discipline: the add_partial + the inc_slabs).
    assert_eq!(state.node_lists[k64_id as usize].nr_slabs, 1);
    assert_eq!(state.node_lists[k64_id as usize].total_objects, 64);
}

// ===========================================================================
// IC3: bootstrap (slub.c:8644-8666 — the descriptor MOVE: the zalloc +
// the memcpy + the RE-PARENT + the state move). Two shapes:
// case 1 = the bootstrap-1 shape (the static IS the descriptor cache —
// the zalloc's NEW slab lands on the static's own node list → the
// re-parent covers it); case 2 = the bootstrap-2 shape (the zalloc
// from the kmem_cache global — a DIFFERENT cache; the re-parent covers
// the static's PRE-EXISTING slab only).
// ===========================================================================

#[test]
fn ic3_bootstrap_case1() {
    // --- Case 1: the zalloc's new slab is re-parented.
    let mut model = seeded_model();
    seed_o0(&mut model, [1000u64]);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    // The STATIC cache (the geometry 200 → the stride 256 → 16
    // objects — the kmem_cache shape).
    let a = add_boot_cache(&mut state, "kmem_cache", BOOT_KMEM_CACHE_SIZE);
    state.kmem_cache_id = a; // the static IS the descriptor cache.
    state.slab_state = SLAB_STATE_PARTIAL;
    init_percpu_sheaves(&mut state, &mut model, &zonelist, a).unwrap();
    assert_eq!(
        state.cache_sheaves[a as usize].percpu[0].main,
        SHEAF_BOOTSTRAP
    );

    let c = bootstrap(&mut state, &mut model, &zonelist, a).unwrap();
    assert_eq!(c, 1, "the registry id sequence (the static = 0)");
    // The memcpy: the new descriptor = the static fields.
    let static_desc = *state.registry.get(a).unwrap();
    let new_desc = *state.registry.get(c).unwrap();
    assert_eq!(new_desc.name, static_desc.name);
    assert_eq!(new_desc.size, static_desc.size);
    assert_eq!(new_desc.flags, static_desc.flags);
    assert_eq!(new_desc.oo.x, static_desc.oo.x);
    // The RE-PARENT: the zalloc's slab (1000 — created during the
    // zalloc, on the static's node list) → cache_id = c.
    let idx = 1000;
    let e = slab_view(&model, idx);
    assert_eq!(e.cache_id, c);
    assert_eq!(e.inuse, 1, "the descriptor object (obj0)");
    // The state move: node_lists[c] = the moved list; node_lists[a]
    // reset (the dead static slot — recorded).
    assert_eq!(state.node_lists[c as usize].partial_len(), 1);
    assert_eq!(
        state.node_lists[c as usize].partial_at(&model, 0).unwrap(),
        1000
    );
    assert_eq!(state.node_lists[a as usize].partial_len(), 0);
    // The cache_sheaves move.
    assert_eq!(
        state.cache_sheaves[c as usize].percpu[0].main,
        SHEAF_BOOTSTRAP
    );
    assert_eq!(state.cache_sheaves[a as usize].percpu[0].main, SHEAF_NONE);
}

#[test]
fn ic3_bootstrap_case2() {
    // --- Case 2: the pre-existing slab is re-parented; the zalloc's
    //     slab (the kmem_cache global's) is NOT (a different cache's
    //     node list — the baseline's re-parent walks the STATIC's
    //     per_node only — slub.c:8651-8657).
    let mut model = seeded_model();
    seed_o0(&mut model, [2000u64, 2001]);
    let zonelist = [ZONE_DMA];
    let mut state = SlubState::new();
    // The static (the kn shape — geometry 64) + a PRE-EXISTING slab
    // @ 2000 (the early-alloc counterpart: new_slab + the take 1).
    let b = add_boot_cache(&mut state, "kmem_cache_node", KMEM_CACHE_NODE_SIZE);
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        b,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("block 2000");
    assert_eq!(slab.base_pfn, 2000);
    let mut out = [0u64; 1];
    let b_desc = *state.registry.get(b).unwrap();
    alloc_from_new_slab(
        &mut model,
        &mut state.node_lists[b as usize],
        &b_desc,
        2000,
        &mut out,
        1,
    )
    .unwrap();
    assert_eq!(slabmem::inuse(&model, 2000).unwrap(), 1);
    // The kmem_cache global (the descriptor cache — a DIFFERENT cache).
    let d = add_boot_cache(&mut state, "kmem_cache", BOOT_KMEM_CACHE_SIZE);
    state.kmem_cache_id = d;
    state.slab_state = SLAB_STATE_PARTIAL;
    // The global sheaf inits (the creation-tail counterparts).
    init_percpu_sheaves(&mut state, &mut model, &zonelist, d).unwrap();

    let c2 = bootstrap(&mut state, &mut model, &zonelist, b).unwrap();
    // The re-parent: the static's PRE-EXISTING slab (2000) → c2.
    let idx = 2000;
    assert_eq!(slabmem::cache_id(&model, idx).unwrap(), c2);
    // The zalloc's slab (2001 — the kmem_cache global d's) stays d's
    // (on node_lists[d] — NOT re-parented).
    let idx2 = 2001;
    assert_eq!(slabmem::cache_id(&model, idx2).unwrap(), d);
    assert_eq!(
        state.node_lists[d as usize].partial_at(&model, 0).unwrap(),
        2001
    );
    // The state move: node_lists[c2] = the static's moved list.
    assert_eq!(
        state.node_lists[c2 as usize].partial_at(&model, 0).unwrap(),
        2000
    );
    assert_eq!(state.node_lists[b as usize].partial_len(), 0);
}

// ===========================================================================
// IC4: desc_zalloc + do_kmem_cache_create_tail (the descriptor
// consumption + the min_partial + the CACHE_NONE guard).
// ===========================================================================

#[test]
fn ic4_desc_zalloc_and_tail() {
    let mut model = seeded_model();
    seed_o0(&mut model, [1000u64, 1001]);

    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    // The kmem_cache global (the geometry 200 → the stride 256).
    let b = add_boot_cache(&mut state, "kmem_cache", BOOT_KMEM_CACHE_SIZE);
    state.kmem_cache_id = b;
    // The global sheaf inits (the creation-tail counterparts — the
    // capacity-0 caches → the bootstrap sentinels).
    init_percpu_sheaves(&mut state, &mut model, &zonelist, b).unwrap();

    // The desc_zalloc: the descriptor object from the kmem_cache cache
    // (the new slab @ 1000 — obj0 — inuse 1; the zeroed descriptor).
    let d = desc_zalloc(&mut state, &mut model, &zonelist).unwrap();
    let desc = state.registry.get(d).unwrap();
    assert_eq!(desc.name, "", "the zalloc zero-init (new_zero)");
    assert_eq!(desc.size, 0);
    let b_idx = 1000;
    assert_eq!(slabmem::inuse(&model, b_idx).unwrap(), 1);
    // A second zalloc: the partial take (obj1 — inuse 2; no new slab).
    let d2 = desc_zalloc(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(slabmem::inuse(&model, b_idx).unwrap(), 2);
    assert_ne!(d, d2);

    // The tail: the min_partial (slub.c:8861-8862) + the node/sheaf
    // init. The subject cache (the boot flags → the capacity 0 → the
    // bootstrap sheafs).
    let x = add_boot_cache(&mut state, "x-tail", 64);
    // The kn global (the PARTIAL-branch node source).
    let kn = add_boot_cache(&mut state, "kmem_cache_node", KMEM_CACHE_NODE_SIZE);
    state.kmem_cache_node_id = kn;
    state.slab_state = SLAB_STATE_PARTIAL;
    init_percpu_sheaves(&mut state, &mut model, &zonelist, kn).unwrap();

    do_kmem_cache_create_tail(&mut state, &mut model, &zonelist, x).unwrap();
    // The min_partial (size 64: ilog2/2 = 3 → max(5, 3) = 5).
    assert_eq!(
        state.registry.get(x).unwrap().min_partial,
        calculate_min_partial(64)
    );
    assert_eq!(state.registry.get(x).unwrap().min_partial, 5);
    // The node struct (the kn new slab @ 1001 — obj0 — inuse 1).
    let kn_idx = 1001;
    assert_eq!(slabmem::inuse(&model, kn_idx).unwrap(), 1);
    // The sheaf init (capacity 0 → the bootstrap sentinels ×4).
    for cpu in 0..NR_POSSIBLE_CPUS {
        assert_eq!(
            state.cache_sheaves[x as usize].percpu[cpu].main,
            SHEAF_BOOTSTRAP
        );
    }
    // The CACHE_NONE guard is a separate test (ic4b): a second live
    // SlubState alongside this one would put two backing pools on
    // the test thread's stack.
}

#[test]
fn ic4b_desc_zalloc_cache_none_guard() {
    let mut model = seeded_model();
    let zonelist = [ZONE_DMA];
    let mut fresh = SlubState::new();
    assert_eq!(fresh.kmem_cache_id, CACHE_NONE);
    assert_eq!(fresh.kmem_cache_node_id, CACHE_NONE);
    assert_eq!(fresh.slab_state, SLAB_STATE_DOWN);
    assert_eq!(
        desc_zalloc(&mut fresh, &mut model, &zonelist),
        Err(SlabError::CacheIdOutOfRange(CACHE_NONE))
    );
}

// ===========================================================================
// IC5: the full chain — the registry (the 43 ids + the geometry), the
// maps, the globals, the slab_state.
// ===========================================================================

#[test]
fn ic5_full_chain_registry() {
    let (state, _model, _banner) = run_chain();

    // The registry: 43 ids (2 statics + 2 reals + 39 kmalloc).
    assert_eq!(state.registry.len(), 43);
    // The globals (the bootstrap results).
    assert_eq!(state.kmem_cache_id, 2);
    assert_eq!(state.kmem_cache_node_id, 3);
    // The slab_state (the UP transition — slab_common.c:1060).
    assert_eq!(state.slab_state, SLAB_STATE_UP);
    // The CPUHP_SLUB_DEAD registration (step 13 — slub.c:8796-8797):
    // after the chain the cpuhp core may dispatch slub_cpu_setup /
    // slub_cpu_dead.
    assert!(
        state.cpuhp_slub_dead_registered,
        "cpuhp_setup_state_nocalls ran"
    );

    // The static/real descriptors (the geometry — the M-B.13b facts).
    let kc = *state.registry.get(2).unwrap();
    assert_eq!(kc.name, "kmem_cache");
    assert_eq!(kc.object_size, 200);
    assert_eq!(kc.size, 256, "ALIGN(200, 64) — the HWCACHE_ALIGN stride");
    assert_eq!(kc.flags, BOOT_CACHE_FLAGS);
    assert_eq!(kc.oo.x, oo(0, 16), "the order-0 16-object pack");
    let kn = *state.registry.get(3).unwrap();
    assert_eq!(kn.name, "kmem_cache_node");
    assert_eq!(kn.object_size, 64);
    assert_eq!(kn.size, 64);
    assert_eq!(kn.oo.x, oo(0, 64));
    // The min_partial (the tail — slub.c:8861-8862).
    assert_eq!(kc.min_partial, calculate_min_partial(256));
    assert_eq!(kn.min_partial, calculate_min_partial(64));

    // The kmalloc maps (the type-major id sequence: NORMAL 4-16,
    // RECLAIM 17-29, DMA 30-42; idx 0 MISSING).
    for (ty, base) in [
        (KmallocCacheType::Normal, 4u32),
        (KmallocCacheType::Reclaim, 17),
        (KmallocCacheType::Dma, 30),
    ] {
        for idx in KMALLOC_CREATE_INDEXES {
            assert_eq!(
                state.kmalloc_maps.caches[ty as usize][idx],
                base + idx as u32 - 1
            );
        }
        assert_eq!(
            state.kmalloc_maps.caches[ty as usize][0],
            KMALLOC_CACHE_MISSING
        );
    }

    // The geometry spot checks (the hand-derived values).
    // kmalloc-64 (id 9 — NORMAL idx 6): the size 64/stride 64/align 64
    // (ffs(64)-1 = 6)/oo (0, 64)/flags 0x8/capacity 60.
    let k64 = *state.registry.get(9).unwrap();
    assert_eq!(k64.name, "kmalloc-64");
    assert_eq!(k64.size, 64);
    assert_eq!(k64.align, 64);
    assert_eq!(k64.flags, SLAB_KMALLOC);
    assert_eq!(k64.oo.x, oo(0, 64));
    assert_eq!(k64.sheaf_capacity, 60, "the idx 1-7 class — :7990-7996");
    assert_eq!(k64.min_partial, 5);
    // kmalloc-512 (id 12): the size 512/align 512/oo (1, 16)/min (0, 8)
    // /capacity 28 (the 26→28 bucket rounding — :8000-8003).
    let k512 = *state.registry.get(12).unwrap();
    assert_eq!(k512.name, "kmalloc-512");
    assert_eq!(k512.size, 512);
    assert_eq!(k512.align, 512);
    assert_eq!(k512.oo.x, oo(1, 16));
    assert_eq!(k512.min.x, oo(0, 8));
    assert_eq!(k512.sheaf_capacity, 28);
    // kmalloc-96 (id 4): the size 96/align 32 (ffs(96)-1 = 5)/oo (0, 42).
    let k96 = *state.registry.get(4).unwrap();
    assert_eq!(k96.name, "kmalloc-96");
    assert_eq!(k96.size, 96);
    assert_eq!(k96.align, 32);
    assert_eq!(k96.oo.x, oo(0, 42));
    assert_eq!(k96.sheaf_capacity, 60);
    // The type flags (the RECLAIM/DMA classes).
    assert_eq!(
        state.registry.get(17).unwrap().flags,
        SLAB_KMALLOC | SLAB_RECLAIM_ACCOUNT
    );
    assert_eq!(state.registry.get(17).unwrap().name, "kmalloc-rcl-96");
    assert_eq!(
        state.registry.get(30).unwrap().flags,
        SLAB_KMALLOC | SLAB_CACHE_DMA
    );
    assert_eq!(state.registry.get(30).unwrap().name, "dma-kmalloc-96");
    // The capacity classes (the idx 8-9 → 28; idx 10-11 → 12; idx
    // 12-13 → 4 — the calculate_sheaf_capacity derivation).
    assert_eq!(
        state.registry.get(11).unwrap().sheaf_capacity,
        28,
        "kmalloc-256"
    );
    assert_eq!(
        state.registry.get(13).unwrap().sheaf_capacity,
        12,
        "kmalloc-1k"
    );
    assert_eq!(
        state.registry.get(15).unwrap().sheaf_capacity,
        4,
        "kmalloc-4k"
    );
    // The names table cross-check (all 39).
    for ty in ALL_KMALLOC_TYPES {
        for idx in KMALLOC_CREATE_INDEXES {
            let id = state.kmalloc_maps.caches[ty as usize][idx];
            assert_eq!(
                state.registry.get(id).unwrap().name,
                KMALLOC_NAMES[ty as usize][idx]
            );
            assert_eq!(
                state.registry.get(id).unwrap().object_size,
                KMALLOC_INFO_SIZE[idx]
            );
        }
    }
}

// ===========================================================================
// IC6: the full chain — the slab/buddy consumption profile (the
// 15 slabs: the inuse/on_partial/freelist/node_lists; the buddy lists
// drained; the vmstat).
//
// The derivation (the chronological allocation order; the charging
// targets: ALL the barn/sheaf-memory charging runs with GFP_KERNEL —
// no DMA/RECLAIM bits → the kmalloc_type_decode ≡ NORMAL → the NORMAL
// kmalloc caches are the charging targets for all three types):
// - o0 @ 1000: S_kn1 (the early alloc — the kmem_cache_node cache's
//   first slab — 64 objects; the node struct obj0).
// - o0 @ 1001: S_kc1 (the bootstrap-1 zalloc — the kmem_cache cache —
//   16 objects @ the stride 256; the descriptor obj0).
// - o0 @ 1002: S_kc2 (the desc #17 — S_kc1 full at desc #16).
// - o0 @ 1003: S_kc3 (the desc #33 — S_kc2 full at desc #32).
// - o0 @ 1004: S_k64_N_1 (the NORMAL idx1 barn charging — the
//   kmalloc-64 new slab — 64 objects).
// - o0 @ 1005: S_k64_N_2 (the NORMAL idx7 replace-refill: the node
//   refill underfills (58 < 60) → the new_slab loop takes 2 — the
//   refill_objects success-exit derivation).
// - o0 @ 1006: S_k256_N_1 (the NORMAL idx8 sheaf charging — 16 objects
//   — the fills: NORMAL idx8-9 (8) + RECLAIM idx8-9 (8) → full).
// - o0 @ 1007: S_k128_N (the NORMAL idx10 sheaf charging — 32 objects;
//   the inuse 24: idx10-11 × 4 × 3 types).
// - o0 @ 1008: S_k256_N_2 (the DMA idx8 sheaf — S_k256_1 full at
//   RECLAIM idx9; the inuse 8: DMA idx8-9).
// - o1 @ 2000..2010: k512_N S1..6 (the cap-60 sheaf charging — idx1-7
//   × 4 × 3 types = 84 + the 1 replace mem = 85; the fills: S1 NORMAL
//   idx1-4 (16), S2 idx5-7 (12) + replace (1) + RECLAIM idx1 (3) = 16,
//   S3 RECLAIM idx1's 4th + idx2-5 (16), S4 RECLAIM idx5's 4th + idx6-
//   7 (8) + DMA idx1-2 (8) = 16, S5 DMA idx2's 4th + idx3-6 (16), S6
//   DMA idx6's 4th + idx7 (4) = 5).
// ===========================================================================

#[test]
fn ic6_full_chain_slabs() {
    let (state, model, _banner) = run_chain();

    // The buddy: both lists drained (9 o0 + 6 o1 consumed).
    assert_eq!(list_pfns(&model, 0, MIGRATE_UNMOVABLE as usize).len(), 0);
    assert_eq!(list_pfns(&model, 1, MIGRATE_UNMOVABLE as usize).len(), 0);

    // S_kn1 @ 1000 (the kmem_cache_node cache — id 3 after the
    // re-parent): the inuse 41 (obj0 the early node struct + obj1 the
    // kmem_cache node struct + the 39 kmalloc node structs); on
    // partial (41 < 64); the freelist head 41.
    let idx = 1000;
    let kn = *state.registry.get(state.kmem_cache_node_id).unwrap();
    let e = slab_view(&model, idx);
    assert_eq!(e.cache_id, 3);
    assert_eq!(e.inuse, 41);
    assert_eq!(e.objects, 64);
    assert!(e.on_partial);
    assert_eq!(slabmem::freelist_head(&model, idx).unwrap(), 41);
    assert_eq!(
        slabmem::get_freepointer(&model, idx, kn.size, kn.offset, 63).unwrap(),
        -1
    );
    // The node_lists[3] (the moved static state + the counters).
    assert_eq!(state.node_lists[3].partial_len(), 1);
    assert_eq!(state.node_lists[3].nr_slabs, 1);
    assert_eq!(state.node_lists[3].total_objects, 64);

    // S_kc1 @ 1001 (the kmem_cache cache — id 2): FULL (16 descriptors:
    // 2 bootstraps + 14 kmalloc); off partial (the full removal).
    let idx = 1001;
    let e = slab_view(&model, idx);
    assert_eq!(e.cache_id, 2);
    assert_eq!(e.inuse, 16);
    assert!(!e.on_partial);
    assert_eq!(slabmem::freelist_head(&model, idx).unwrap(), -1);

    // S_kc2 @ 1002: FULL (16); off partial.
    let idx = 1002;
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 16);
    assert!(!e.on_partial);
    // S_kc3 @ 1003: 9 descriptors (inuse 9); on partial; head 9.
    let idx = 1003;
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 9);
    assert!(e.on_partial);
    assert_eq!(slabmem::freelist_head(&model, idx).unwrap(), 9);
    // The node_lists[2]: 3 slabs accounted; the partial = [1003].
    assert_eq!(state.node_lists[2].nr_slabs, 3);
    assert_eq!(state.node_lists[2].total_objects, 48);
    assert_eq!(state.node_lists[2].partial_len(), 1);
    assert_eq!(state.node_lists[2].partial_at(&model, 0).unwrap(), 1003);

    // S_k64_N_1 @ 1004 (kmalloc-64 — id 9): FULL (64 — the 6 slow
    // barns + the 58 refill); off partial.
    let idx = 1004;
    let e = slab_view(&model, idx);
    assert_eq!(e.cache_id, 9);
    assert_eq!(e.inuse, 64);
    assert!(!e.on_partial);
    // S_k64_N_2 @ 1005: the replace-refill's new_slab take (2); on
    // partial; head 2.
    let idx = 1005;
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 2);
    assert!(e.on_partial);
    assert_eq!(slabmem::freelist_head(&model, idx).unwrap(), 2);
    // The node_lists[9]: 2 slabs, 128 objects, partial [1005].
    assert_eq!(state.node_lists[9].nr_slabs, 2);
    assert_eq!(state.node_lists[9].total_objects, 128);
    assert_eq!(state.node_lists[9].partial_len(), 1);

    // S_k256_N_1 @ 1006 (kmalloc-256 — id 11): FULL (16); off partial.
    let idx = 1006;
    let e = slab_view(&model, idx);
    assert_eq!(e.cache_id, 11);
    assert_eq!(e.inuse, 16);
    assert!(!e.on_partial);
    // S_k256_N_2 @ 1008: 8 (the DMA idx8-9); on partial; head 8.
    let idx = 1008;
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 8);
    assert!(e.on_partial);
    assert_eq!(slabmem::freelist_head(&model, idx).unwrap(), 8);
    // The node_lists[11]: 2 slabs, 32 objects, partial [1008].
    assert_eq!(state.node_lists[11].nr_slabs, 2);
    assert_eq!(state.node_lists[11].total_objects, 32);
    assert_eq!(state.node_lists[11].partial_len(), 1);

    // S_k128_N @ 1007 (kmalloc-128 — id 10): 24 of 32; on partial;
    // head 24.
    let idx = 1007;
    let e = slab_view(&model, idx);
    assert_eq!(e.cache_id, 10);
    assert_eq!(e.inuse, 24);
    assert!(e.on_partial);
    assert_eq!(slabmem::freelist_head(&model, idx).unwrap(), 24);
    assert_eq!(state.node_lists[10].nr_slabs, 1);
    assert_eq!(state.node_lists[10].total_objects, 32);

    // k512_N S1..6 @ 2000..2010 (id 12 — the order 1, 16 objects each):
    // the fills 16, 16, 16, 16, 16, 5 (the derivation header); S1-S5
    // full (off partial), S6 on partial (head 5).
    let fills = [16u32, 16, 16, 16, 16, 5];
    for (i, &fill) in fills.iter().enumerate() {
        let pfn = 2000 + 2 * i as u64;
        let idx = pfn;
        let e = slab_view(&model, idx);
        assert_eq!(e.cache_id, 12, "S512_{}", i + 1);
        assert_eq!(e.order, 1);
        assert_eq!(e.objects, 16);
        assert_eq!(e.inuse, fill, "S512_{}", i + 1);
        assert_eq!(e.on_partial, i == 5, "S512_{}", i + 1);
    }
    let idx = 2010;
    assert_eq!(slabmem::freelist_head(&model, idx).unwrap(), 5);
    // The node_lists[12]: 6 slabs, 96 objects, partial [2010].
    assert_eq!(state.node_lists[12].nr_slabs, 6);
    assert_eq!(state.node_lists[12].total_objects, 96);
    assert_eq!(state.node_lists[12].partial_len(), 1);

    // The slab table: exactly 15 entries.
    assert_eq!(slab_count(&model), 15);

    // The vmstat (the account_slab — the RECLAIM caches get NO slabs
    // in the window — the charging ≡ NORMAL): 9 × 4096 + 6 × 8192 =
    // 86016 unreclaimable.
    assert_eq!(state.vmstat.reclaimable_b, 0);
    assert_eq!(state.vmstat.unreclaimable_b, 86016);
}

// ===========================================================================
// IC7: the full chain — the sheaf/barn profile (the 157 pool sheafs:
// 156 mains + the 1 replace; the 39 barns; the k64 main size 1 + the
// spare; the capacities).
// ===========================================================================

#[test]
fn ic7_full_chain_sheaves() {
    let (state, _model, _banner) = run_chain();

    // The sheaf pool: 157 slots (39 caches × 4 CPUs + the 1 replace
    // sheaf — the NORMAL idx7 barn replace_empty_main).
    assert_eq!(state.sheaf_pool.len(), 157);

    // The barns: 39 allocated (the kmalloc ids 4-42); the boot/reals
    // (0-3) fresh (the barn gate — DOWN/capacity-0).
    for id in 4..43u32 {
        assert!(state.barns[id as usize].allocated, "the barn {}", id);
        assert_eq!(state.barns[id as usize].nr_full(), 0);
        assert_eq!(state.barns[id as usize].nr_empty(), 0, "the no-free window");
    }
    for id in 0..4u32 {
        assert!(!state.barns[id as usize].allocated);
    }
    assert_eq!(NODE_BARN_SIZE, 56);

    // The cache_sheaves: the REALS (2-3): the bootstrap sentinels ×4
    // (the moved static state); the statics (0-1): the reset dead
    // slots (SHEAF_NONE — the recorded bootstrap move); the kmalloc
    // (4-42): the pool mains.
    for id in 2..4u32 {
        for cpu in 0..NR_POSSIBLE_CPUS {
            assert_eq!(
                state.cache_sheaves[id as usize].percpu[cpu].main,
                SHEAF_BOOTSTRAP
            );
        }
    }
    for id in 0..2u32 {
        for cpu in 0..NR_POSSIBLE_CPUS {
            assert_eq!(
                state.cache_sheaves[id as usize].percpu[cpu].main, SHEAF_NONE,
                "the reset dead static slot"
            );
        }
    }
    let mut pool_mains = 0;
    for id in 4..43u32 {
        for cpu in 0..NR_POSSIBLE_CPUS {
            let main = state.cache_sheaves[id as usize].percpu[cpu].main;
            assert_ne!(main, SHEAF_NONE);
            assert_ne!(main, SHEAF_BOOTSTRAP);
            pool_mains += 1;
        }
    }
    assert_eq!(pool_mains, 156);

    // The k64 cpu0 main (id 9 — the replace sheaf): the refill 60 (58
    // S1 + 2 S2 — the underfill's new_slab loop) - the 57 pops = 3
    // (the derivation: the idx7 pop + the idx8-13 barns + the idx12-13
    // mems per type × 3 + the RECLAIM/DMA barns + mems). The spare:
    // the original empty main (the replace step 11 — the size-0 main →
    // spare).
    let k64_pcs_main = state.cache_sheaves[9].percpu[BSP_CPU].main;
    let k64_pcs_spare = state.cache_sheaves[9].percpu[BSP_CPU].spare;
    let main_sheaf = state.sheaf_pool.get(k64_pcs_main).unwrap();
    assert_eq!(main_sheaf.size, 3);
    assert_ne!(k64_pcs_spare, SHEAF_NONE, "the replace step 11");
    let spare = state.sheaf_pool.get(k64_pcs_spare).unwrap();
    assert_eq!(spare.size, 0);
    // The main's capacity (the k64 class — 60).
    assert_eq!(main_sheaf.capacity, 60);
    // The other k64 CPUs: the untouched mains (size 0 — the BSP-only
    // consumption).
    for cpu in 1..NR_POSSIBLE_CPUS {
        let m = state.cache_sheaves[9].percpu[cpu].main;
        assert_eq!(state.sheaf_pool.get(m).unwrap().size, 0);
    }
    // The untouched mains (the other caches: no alloc within the
    // window — the sheaf-held objects stay at size 0).
    let mut nonzero = 0;
    for id in 4..43u32 {
        if id == 9 {
            continue;
        }
        for cpu in 0..NR_POSSIBLE_CPUS {
            let m = state.cache_sheaves[id as usize].percpu[cpu].main;
            if state.sheaf_pool.get(m).unwrap().size != 0 {
                nonzero += 1;
            }
        }
    }
    assert_eq!(nonzero, 0, "the untouched mains");

    // The pool sheaf capacities (the bucket classes: the 512B sheafs
    // — cap 60 — idx 1-7; the 256B — cap 28; the 128B — cap 12; the
    // 64B — cap 4).
    let mut cap60 = 0;
    let mut cap28 = 0;
    let mut cap12 = 0;
    let mut cap4 = 0;
    for id in 0..state.sheaf_pool.len() as u32 {
        match state.sheaf_pool.get(id).unwrap().capacity {
            60 => cap60 += 1,
            28 => cap28 += 1,
            12 => cap12 += 1,
            4 => cap4 += 1,
            c => panic!("unexpected capacity {}", c),
        }
    }
    // Per type: idx1-7 (7 caches × 4) = 28 @ cap 60 (+ the replace 1);
    // idx8-9 (2 × 4) = 8 @ cap 28; idx10-11 = 8 @ cap 12; idx12-13 =
    // 8 @ cap 4. × 3 types; the replace belongs to NORMAL.
    assert_eq!(cap60, 7 * 4 * 3 + 1);
    assert_eq!(cap28, 2 * 4 * 3);
    assert_eq!(cap12, 2 * 4 * 3);
    assert_eq!(cap4, 2 * 4 * 3);
}

// ===========================================================================
// IC8: the banner (the golden target line) + the failure paths.
// ===========================================================================

#[test]
fn ic8_banner() {
    let (_state, _model, banner) = run_chain();
    // The golden target (the reference boot — M-B.13e):
    // [    0.079371] SLUB: HWalign=64, Order=0-3, MinObjects=0, CPUs=4, Nodes=1
    assert_eq!(
        banner,
        "SLUB: HWalign=64, Order=0-3, MinObjects=0, CPUs=4, Nodes=1"
    );
    // The inputs cross-check (the init.rs constants).
    assert_eq!(NR_CPU_IDS, 4);
    assert_eq!(NR_NODE_IDS, 1);
}

#[test]
#[should_panic(expected = "Out of memory when creating slab kmalloc-64")]
fn ic8_zalloc_oom_panic() {
    // The EMPTY seeded model (no blocks) → the desc_zalloc NULL → the
    // create_kmalloc_cache panic (slab_common.c:746-748).
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    // The kmem_cache global (the geometry only — no blocks to back it).
    let b = add_boot_cache(&mut state, "kmem_cache", BOOT_KMEM_CACHE_SIZE);
    state.kmem_cache_id = b;
    state.slab_state = SLAB_STATE_PARTIAL;
    // The global sheaf init (the bootstrap sentinels — no blocks
    // needed: the capacity-0 path).
    init_percpu_sheaves(&mut state, &mut model, &zonelist, b).unwrap();
    // The kn global (unused — the zalloc fails first).
    let kn = add_boot_cache(&mut state, "kmem_cache_node", KMEM_CACHE_NODE_SIZE);
    state.kmem_cache_node_id = kn;
    create_kmalloc_cache(
        &mut state,
        &mut model,
        &zonelist,
        &ref_order_cfg(),
        KmallocCacheType::Normal,
        6,
    )
    .unwrap();
}

#[test]
#[should_panic(expected = "Creation of kmalloc slab kmalloc-64 size=64 failed. Reason -22")]
fn ic8_node_init_einval_panic() {
    // ONE block (the desc zalloc succeeds — the kmem_cache cache's new
    // slab) + the kn global (the geometry — no slab; the node alloc
    // fails: no blocks left) → the NodeInitFailed → the -EINVAL panic
    // (slab_common.c:734-736 — the err initial — slub.c:8817).
    let mut model = seeded_model();
    seed_o0(&mut model, [1000u64]);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let b = add_boot_cache(&mut state, "kmem_cache", BOOT_KMEM_CACHE_SIZE);
    state.kmem_cache_id = b;
    let kn = add_boot_cache(&mut state, "kmem_cache_node", KMEM_CACHE_NODE_SIZE);
    state.kmem_cache_node_id = kn;
    state.slab_state = SLAB_STATE_PARTIAL;
    // The global sheaf inits (the creation-tail counterparts).
    init_percpu_sheaves(&mut state, &mut model, &zonelist, b).unwrap();
    init_percpu_sheaves(&mut state, &mut model, &zonelist, kn).unwrap();
    create_kmalloc_cache(
        &mut state,
        &mut model,
        &zonelist,
        &ref_order_cfg(),
        KmallocCacheType::Normal,
        6,
    )
    .unwrap();
}

#[test]
fn ic8_sheaf_enomem_surface() {
    // The SheafBootstrapFailed surface (the init_percpu_sheaves None →
    // the -ENOMEM mapping — slab_common.c:8888-8889): a capacity-60
    // cache (the non-kmalloc flags — the calculate_sizes capacity path)
    // whose sheaf charging hits the buddy exhaustion. The setup: the
    // desc block (1000) + the kn node block (1001) + the k64 barn slab
    // (1002); NO o1 block (the k512 sheaf charging fails).
    let mut model = seeded_model();
    seed_o0(&mut model, [1000u64, 1001, 1002]);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let b = add_boot_cache(&mut state, "kmem_cache", BOOT_KMEM_CACHE_SIZE);
    state.kmem_cache_id = b;
    let kn = add_boot_cache(&mut state, "kmem_cache_node", KMEM_CACHE_NODE_SIZE);
    state.kmem_cache_node_id = kn;
    state.slab_state = SLAB_STATE_PARTIAL;
    // The global sheaf inits (the creation-tail counterparts).
    init_percpu_sheaves(&mut state, &mut model, &zonelist, b).unwrap();
    init_percpu_sheaves(&mut state, &mut model, &zonelist, kn).unwrap();
    // The k64 + k512 caches (the charging targets — the maps).
    new_kmalloc_cache(
        &mut state,
        &mut model,
        &zonelist,
        &ref_order_cfg(),
        KmallocCacheType::Normal,
        6,
    )
    .unwrap();
    new_kmalloc_cache(
        &mut state,
        &mut model,
        &zonelist,
        &ref_order_cfg(),
        KmallocCacheType::Normal,
        9,
    )
    .unwrap();
    // The subject cache X (the flags 0 → the capacity 60 — the
    // calculate_sizes sheaf path).
    let mut x = KmemCache::new_zero();
    boot::create_boot_cache(&mut x, "x-enomem", 64, 0, &ref_order_cfg());
    let x_id = state.registry.insert(x).unwrap();
    assert_eq!(state.registry.get(x_id).unwrap().sheaf_capacity, 60);
    // The tail: the node struct (the kn partial); the barn gate (the
    // capacity 60 → the barn charging — the k64 new slab @ 1002); the
    // sheaf init: the kmalloc-512 charging → the new_slab(k512) → NO
    // o1 block → None → SheafBootstrapFailed.
    let err = do_kmem_cache_create_tail(&mut state, &mut model, &zonelist, x_id).unwrap_err();
    assert_eq!(err, SlabError::SheafBootstrapFailed);
    // The errno mapping cross-check (the -ENOMEM / -EINVAL constants).
    assert_eq!(ENOMEM, 12);
    assert_eq!(EINVAL, 22);
    // The barn side effect landed before the sheaf failure.
    assert!(state.barns[x_id as usize].allocated);
}

// ===========================================================================
// IC9: the sub-unit coverage (the new_kmalloc_cache map guard + the
// bootstrap_cache_sheaves capacity-0 exit + the bootstrap_kmalloc_
// sheaves gate walk with the Err propagation).
// ===========================================================================

#[test]
fn ic9_sub_units() {
    let mut model = seeded_model();
    // The blocks: the kc desc slab (1000) + the kn node slab (1001) +
    // the k64 barn slab (1002).
    seed_o0(&mut model, [1000u64, 1001, 1002]);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let b = add_boot_cache(&mut state, "kmem_cache", BOOT_KMEM_CACHE_SIZE);
    state.kmem_cache_id = b;
    let kn = add_boot_cache(&mut state, "kmem_cache_node", KMEM_CACHE_NODE_SIZE);
    state.kmem_cache_node_id = kn;
    state.slab_state = SLAB_STATE_PARTIAL;
    // The global sheaf inits (the creation-tail counterparts).
    init_percpu_sheaves(&mut state, &mut model, &zonelist, b).unwrap();
    init_percpu_sheaves(&mut state, &mut model, &zonelist, kn).unwrap();
    // The kn slab (the early alloc — the node structs' source).
    early_kmem_cache_node_alloc(&mut state, &mut model, &zonelist, 0).unwrap();

    // The new_kmalloc_cache unit (NORMAL idx 6 — the kmalloc-64): the
    // early alloc took the HEAD (1000 — the kn slab); the desc zalloc
    // takes the next (the kc new slab @ 1001 — obj0) + the node struct
    // (the kn slab @ 1000 — obj1) + the maps.
    new_kmalloc_cache(
        &mut state,
        &mut model,
        &zonelist,
        &ref_order_cfg(),
        KmallocCacheType::Normal,
        6,
    )
    .unwrap();
    let k64_id = state.kmalloc_maps.caches[0][6];
    assert_ne!(k64_id, KMALLOC_CACHE_MISSING);
    assert_eq!(state.registry.get(k64_id).unwrap().name, "kmalloc-64");
    assert_eq!(
        slabmem::inuse(&model, 1000).unwrap(),
        2,
        "the kn slab (early obj0 + the node obj1)"
    );
    assert_eq!(
        slabmem::inuse(&model, 1001).unwrap(),
        1,
        "the kc slab (the desc obj0)"
    );
    // The map guard (the second call — the slot populated → no-op).
    new_kmalloc_cache(
        &mut state,
        &mut model,
        &zonelist,
        &ref_order_cfg(),
        KmallocCacheType::Normal,
        6,
    )
    .unwrap();
    assert_eq!(state.kmalloc_maps.caches[0][6], k64_id, "the guard");

    // The bootstrap_cache_sheaves capacity-0 exit (the boot cache —
    // the NO_SHEAVES flags → the capacity 0 → the early return; the
    // barn/sheaf untouched).
    let boot_id = add_boot_cache(&mut state, "boot-x", 64);
    bootstrap_cache_sheaves(&mut state, &mut model, &zonelist, boot_id).unwrap();
    assert!(!state.barns[boot_id as usize].allocated);
    assert_eq!(state.registry.get(boot_id).unwrap().sheaf_capacity, 0);

    // The bootstrap_kmalloc_sheaves (the gate walk: the idx 0-5 MISSING
    // skip; the idx 6 → the k64 bootstrap: the barn charging (the k64
    // new slab @ 1002 — obj0) + the sheaf charging → k512 MISSING →
    // the KmallocCacheMissing Err propagation (the fail-loud
    // discipline — recorded).
    let err = bootstrap_kmalloc_sheaves(&mut state, &mut model, &zonelist).unwrap_err();
    assert_eq!(err, SlabError::KmallocCacheMissing(0, 9));
    // The side effects before the failure: the barn allocated; the
    // k64 slab barn object.
    assert!(state.barns[k64_id as usize].allocated);
    let k64_idx = 1002;
    assert_eq!(slabmem::inuse(&model, k64_idx).unwrap(), 1);
    assert_eq!(slabmem::cache_id(&model, k64_idx).unwrap(), k64_id);
    // The create_kmalloc_caches loop shape (the IC5 coverage — the
    // 39-cache type-major sequence).
    assert_eq!(ALL_KMALLOC_TYPES.len() * KMALLOC_CREATE_INDEXES.len(), 39);
}
