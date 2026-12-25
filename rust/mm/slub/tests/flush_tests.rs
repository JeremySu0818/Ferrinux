// SPDX-License-Identifier: GPL-2.0-only
//! `pcs_flush_all` / `__pcs_flush_all_cpu` pins
//! (mm/slub.c:3048, 3075): spare/rcu_free detach under the
//! sheaf lock, main flush, RCU deferral of `rcu_free`, and
//! the dead-CPU flush without a lock.

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::cache::KmemCache;
use slub::flush::{__pcs_flush_all_cpu, pcs_flush_all, slub_cpu_dead, slub_cpu_setup};
use slub::geometry::{KmemCacheOrderObjects, OO_SHIFT};
use slub::gfp;
use slub::rcu::{synchronize_rcu, RcuKind};
use slub::sheaf::{new_slab, SlubState, SHEAF_NONE};
use slub::shrink::kmem_cache_shrink;
use slub::slab::{alloc_from_new_slab, SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT};
use slub::slabmem;

type Model = BuddyObjModel<'static>;
const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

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

fn oo(order: u32, objects: u32) -> KmemCacheOrderObjects {
    KmemCacheOrderObjects {
        x: (order << OO_SHIFT) + objects,
    }
}

fn test_cache(name: &'static str, capacity: u32) -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = name;
    c.object_size = 64;
    c.size = 64;
    c.allocflags = gfp::GFP_COMP;
    c.oo = oo(0, 64);
    c.min = oo(0, 64);
    c.sheaf_capacity = capacity;
    c
}

/// Cache `a` with a slab at `base_pfn` and `count` objects
/// taken from it. Returns (cache_id, objects).
fn setup_slab(
    state: &mut SlubState,
    model: &mut Model,
    base_pfn: u64,
    count: u32,
) -> (u32, Vec<u64>) {
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, base_pfn)
        .unwrap();
    let zonelist = [ZONE_DMA];
    let a = state.registry.insert(test_cache("flush-a", 4)).unwrap();
    state.barns[a as usize].allocated = true;
    let slab = new_slab(
        state,
        model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("seeded slab");
    assert_eq!(slab.base_pfn, base_pfn);
    let mut out = vec![0u64; count as usize];
    let s = *state.registry.get(a).unwrap();
    alloc_from_new_slab(
        &mut *model,
        &mut state.node_lists[a as usize],
        &s,
        base_pfn,
        &mut out,
        count,
    )
    .unwrap();
    (a, out)
}

/// Put `objs` into a fresh pool sheaf and return its id.
fn fill_sheaf(state: &mut SlubState, cache_id: u32, objs: &[u64]) -> u32 {
    let id = state.sheaf_pool.alloc(cache_id, 4).unwrap();
    let sheaf = state.sheaf_pool.get_mut(id).unwrap();
    sheaf.objects[..objs.len()].copy_from_slice(objs);
    sheaf.size = objs.len() as u32;
    id
}

#[test]
fn pcs_flush_all_detaches_and_flushes() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, objs) = setup_slab(&mut state, &mut model, 950, 4);
    // main: 2 objects, spare: 1, rcu_free: 1.
    let main = fill_sheaf(&mut state, a, &objs[..2]);
    let spare = fill_sheaf(&mut state, a, &objs[2..3]);
    let rcu_free = fill_sheaf(&mut state, a, &objs[3..4]);
    state.cache_sheaves[a as usize].percpu[0].main = main;
    state.cache_sheaves[a as usize].percpu[0].spare = spare;
    state.cache_sheaves[a as usize].percpu[0].rcu_free = rcu_free;

    pcs_flush_all(&mut state, &mut model, &zonelist, a).unwrap();

    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.spare, SHEAF_NONE);
    assert_eq!(pcs.rcu_free, SHEAF_NONE);
    assert_eq!(pcs.main, main, "main id retained");
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);
    assert!(state.sheaf_pool.get(spare).is_err(), "spare memory freed");
    assert_eq!(state.rcu.pending_len(), 1, "rcu_free deferred");
    // 3 objects back on the slab; the rcu_free object is still
    // held by the deferred sheaf.
    let idx = 950;
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 1);

    // The grace period frees the rcu_free sheaf and its object.
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(state.rcu.pending_len(), 0);
    assert!(state.sheaf_pool.get(rcu_free).is_err());
    assert!(!slabmem::is_slab(&model, 950), "slab discarded empty");
}

#[test]
fn pcs_flush_all_capacity_zero_is_noop() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let a = state.registry.insert(test_cache("flush-zero", 0)).unwrap();
    pcs_flush_all(&mut state, &mut model, &zonelist, a).unwrap();
    assert_eq!(state.rcu.pending_len(), 0);
}

#[test]
fn pcs_flush_all_cpu_dead_flush() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, objs) = setup_slab(&mut state, &mut model, 951, 3);
    let main = fill_sheaf(&mut state, a, &objs[..1]);
    let spare = fill_sheaf(&mut state, a, &objs[1..2]);
    let rcu_free = fill_sheaf(&mut state, a, &objs[2..3]);
    state.cache_sheaves[a as usize].percpu[1].main = main;
    state.cache_sheaves[a as usize].percpu[1].spare = spare;
    state.cache_sheaves[a as usize].percpu[1].rcu_free = rcu_free;

    __pcs_flush_all_cpu(&mut state, &mut model, &zonelist, a, 1).unwrap();

    let pcs = &state.cache_sheaves[a as usize].percpu[1];
    assert_eq!(pcs.main, main, "main id retained, now empty");
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);
    assert_eq!(pcs.spare, SHEAF_NONE);
    assert_eq!(pcs.rcu_free, SHEAF_NONE);
    assert!(state.sheaf_pool.get(spare).is_err());
    assert_eq!(state.rcu.pending_len(), 1);
    // The BSP percpu state is untouched.
    assert_eq!(state.cache_sheaves[a as usize].percpu[0].main, SHEAF_NONE);

    assert_eq!(
        __pcs_flush_all_cpu(&mut state, &mut model, &zonelist, a, 4),
        Err(SlabError::CpuOutOfRange(4))
    );
}

/// The `slub_cpu_dead` cpuhp driver (slub.c:4255-4266): the
/// registry walk drains EVERY sheaf cache's dead-CPU sheaves, in
/// the `slab_caches` LIST order — `list_add` head-inserts
/// (slab_common.c:257) so the newest-created cache is visited
/// first; the `cache_has_sheaves` gate skips capacity-0 caches.
#[test]
fn slub_cpu_dead_drains_every_cache_newest_first() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    state.cpuhp_slub_dead_registered = true;
    let zonelist = [ZONE_DMA];
    // Cache a (created FIRST — upstream visits it LAST).
    let (a, objs_a) = setup_slab(&mut state, &mut model, 960, 3);
    let a_main = fill_sheaf(&mut state, a, &objs_a[..1]);
    let a_spare = fill_sheaf(&mut state, a, &objs_a[1..2]);
    let a_rcu = fill_sheaf(&mut state, a, &objs_a[2..3]);
    state.cache_sheaves[a as usize].percpu[1].main = a_main;
    state.cache_sheaves[a as usize].percpu[1].spare = a_spare;
    state.cache_sheaves[a as usize].percpu[1].rcu_free = a_rcu;
    // Cache b (created SECOND — upstream visits it FIRST).
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 961)
        .unwrap();
    let b = state.registry.insert(test_cache("flush-b", 4)).unwrap();
    state.barns[b as usize].allocated = true;
    let slab_b = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        b,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("seeded slab");
    assert_eq!(slab_b.base_pfn, 961);
    let mut objs_b = vec![0u64; 3];
    let sb = *state.registry.get(b).unwrap();
    alloc_from_new_slab(
        &mut model,
        &mut state.node_lists[b as usize],
        &sb,
        961,
        &mut objs_b,
        3,
    )
    .unwrap();
    let b_main = fill_sheaf(&mut state, b, &objs_b[..1]);
    let b_spare = fill_sheaf(&mut state, b, &objs_b[1..2]);
    let b_rcu = fill_sheaf(&mut state, b, &objs_b[2..3]);
    state.cache_sheaves[b as usize].percpu[1].main = b_main;
    state.cache_sheaves[b as usize].percpu[1].spare = b_spare;
    state.cache_sheaves[b as usize].percpu[1].rcu_free = b_rcu;
    // A no-sheaves cache (capacity 0 — the cache_has_sheaves gate).
    let c = state
        .registry
        .insert(test_cache("flush-nosheaf", 0))
        .unwrap();

    slub_cpu_dead(&mut state, &mut model, &zonelist, 1).unwrap();
    assert!(!state.cpu_online[1]);

    // EVERY sheaf cache drained: main id retained but empty, spare
    // freed and cleared, rcu_free deferred and cleared.
    for (id, main, spare) in [(a, a_main, a_spare), (b, b_main, b_spare)] {
        let pcs = &state.cache_sheaves[id as usize].percpu[1];
        assert_eq!(pcs.main, main, "cache {id}: main id retained");
        assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);
        assert_eq!(pcs.spare, SHEAF_NONE);
        assert_eq!(pcs.rcu_free, SHEAF_NONE);
        assert!(state.sheaf_pool.get(spare).is_err(), "spare freed");
        // The main+spare objects returned to the slab; the rcu_free
        // object is still held by the deferred sheaf.
        let base = if id == a { 960 } else { 961 };
        let idx = base;
        assert_eq!(slabmem::inuse(&model, idx).unwrap(), 1);
    }
    // The gate cache is untouched (no sheaves existed).
    assert_eq!(state.cache_sheaves[c as usize].percpu[1].main, SHEAF_NONE);
    // The LIST ORDER pin: b's rcu_free handoff precedes a's in the
    // RCU queue (newest-created first, per list_add head-insert).
    let pending: Vec<RcuKind> = state
        .rcu
        .pending_slice()
        .iter()
        .flatten()
        .map(|(kind, _)| *kind)
        .collect();
    assert_eq!(
        pending,
        vec![
            RcuKind::SheafNoBarn(b_rcu, b),
            RcuKind::SheafNoBarn(a_rcu, a)
        ],
        "slab_caches visit order is newest-first"
    );
    // The BSP sheaves are untouched (the dead CPU was 1).
    assert_eq!(state.cache_sheaves[a as usize].percpu[0].main, SHEAF_NONE);
    assert_eq!(state.cache_sheaves[b as usize].percpu[0].main, SHEAF_NONE);
}

/// The cpuhp contract: `slub_cpu_dead` can only be dispatched
/// AFTER `cpuhp_setup_state_nocalls(CPUHP_SLUB_DEAD, ...)`
/// (slub.c:8796-8797 — init_chain step 13). The model fails loud
/// and touches nothing.
#[test]
fn slub_cpu_dead_before_registration_fails_loud() {
    let mut model = seeded_model();
    let mut state = SlubState::new(); // flag unset — pre-step-13.
    let zonelist = [ZONE_DMA];
    let (a, objs) = setup_slab(&mut state, &mut model, 962, 3);
    let main = fill_sheaf(&mut state, a, &objs[..1]);
    let spare = fill_sheaf(&mut state, a, &objs[1..2]);
    let rcu_free = fill_sheaf(&mut state, a, &objs[2..3]);
    state.cache_sheaves[a as usize].percpu[1].main = main;
    state.cache_sheaves[a as usize].percpu[1].spare = spare;
    state.cache_sheaves[a as usize].percpu[1].rcu_free = rcu_free;

    assert_eq!(
        slub_cpu_dead(&mut state, &mut model, &zonelist, 1),
        Err(SlabError::SlubCpuhpNotRegistered)
    );
    // Nothing drained: every slot intact, nothing deferred.
    let pcs = &state.cache_sheaves[a as usize].percpu[1];
    assert_eq!(pcs.main, main);
    assert_eq!(pcs.spare, spare);
    assert_eq!(pcs.rcu_free, rcu_free);
    assert_eq!(state.rcu.pending_len(), 0);

    // After the registration (step 13 side effect) it dispatches.
    state.cpuhp_slub_dead_registered = true;
    slub_cpu_dead(&mut state, &mut model, &zonelist, 1).unwrap();
    assert!(!state.cpu_online[1]);
    assert_eq!(state.cache_sheaves[a as usize].percpu[1].spare, SHEAF_NONE);
}

/// A model-only abort mid-walk must not lose or half-flush
/// anything: the CPU bounds check runs before ANY mutation at the
/// `__pcs_flush_all_cpu` entry, so the first attempted (newest)
/// cache aborts the whole walk with zero side effects.
#[test]
fn slub_cpu_dead_out_of_range_cpu_flushes_nothing() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    state.cpuhp_slub_dead_registered = true;
    let zonelist = [ZONE_DMA];
    let (a, objs_a) = setup_slab(&mut state, &mut model, 963, 2);
    let a_main = fill_sheaf(&mut state, a, &objs_a[..1]);
    let a_spare = fill_sheaf(&mut state, a, &objs_a[1..2]);
    state.cache_sheaves[a as usize].percpu[1].main = a_main;
    state.cache_sheaves[a as usize].percpu[1].spare = a_spare;

    assert_eq!(
        slub_cpu_dead(&mut state, &mut model, &zonelist, 4),
        Err(SlabError::CpuOutOfRange(4))
    );
    let pcs = &state.cache_sheaves[a as usize].percpu[1];
    assert_eq!(pcs.main, a_main);
    assert_eq!(state.sheaf_pool.get(a_main).unwrap().size, 1);
    assert_eq!(pcs.spare, a_spare);
    assert_eq!(state.rcu.pending_len(), 0);
}

/// `slub_cpu_setup` (slub.c:4206-4253): the `node_isset(nid,
/// slab_barn_nodes)` early return is the whole function in the
/// single-node configuration (`slab_barn_nodes = {0}`,
/// slub.c:8757-8761; `cpu_to_node` ≡ 0) — success, no state
/// touched, for every CPU.
#[test]
fn slub_cpu_setup_noop_single_node() {
    slub_cpu_setup(0).unwrap();
    slub_cpu_setup(1).unwrap();
    slub_cpu_setup(slub::sheaf::NR_POSSIBLE_CPUS - 1).unwrap();
}

/// Overflow through the real caller: `kmem_cache_shrink` →
/// `pcs_flush_all` with a full `RcuQueue`. Upstream `call_rcu` is
/// infallible (slub.c:3070); the bounded model queue must return
/// the `rcu_free` ownership to its slot on the failed handoff,
/// and a retry after a grace period must defer + free it exactly
/// once.
#[test]
fn shrink_flush_overflow_retains_and_retries() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, objs) = setup_slab(&mut state, &mut model, 953, 4);
    let main = fill_sheaf(&mut state, a, &objs[..2]);
    let spare = fill_sheaf(&mut state, a, &objs[2..3]);
    let rcu_free = fill_sheaf(&mut state, a, &objs[3..4]);
    state.cache_sheaves[a as usize].percpu[0].main = main;
    state.cache_sheaves[a as usize].percpu[0].spare = spare;
    state.cache_sheaves[a as usize].percpu[0].rcu_free = rcu_free;
    // Fill the queue behind the flush's handoff target.
    let fill = state.registry.insert(test_cache("filler", 4)).unwrap();
    for _ in 0..slub::rcu::RCU_QUEUE_CAP {
        let sheaf = state.sheaf_pool.alloc(fill, 4).unwrap();
        state
            .rcu
            .call_rcu(RcuKind::SheafNoBarn(sheaf, fill))
            .unwrap();
    }

    state.current_cpu = 1;
    // Overflow: the completed spare flush stands, but the
    // rejected `rcu_free` handoff returns to its slot.
    assert_eq!(
        kmem_cache_shrink(&mut state, &mut model, &zonelist, a),
        Err(SlabError::RcuQueueOverflow)
    );
    assert_eq!(state.current_cpu, 1);
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.spare, SHEAF_NONE, "the spare flush completed");
    assert!(state.sheaf_pool.get(spare).is_err());
    assert_eq!(
        pcs.rcu_free, rcu_free,
        "the rejected handoff returns ownership to the slot"
    );
    assert_eq!(pcs.main, main);
    assert_eq!(
        state.sheaf_pool.get(main).unwrap().size,
        2,
        "main untouched"
    );
    assert_eq!(state.sheaf_pool.get(rcu_free).unwrap().size, 1);
    assert_eq!(state.rcu.pending_len(), slub::rcu::RCU_QUEUE_CAP);
    let idx = 953;
    assert_eq!(
        slabmem::inuse(&model, idx).unwrap(),
        3,
        "only the spare flushed"
    );

    // The grace period drains the backlog at the rcu_do_batch
    // quantum (M-B.33: one advance dispatches DEFAULT_RCU_BLIMIT=10
    // and carries the DONE remainder to the next).
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(
        state.rcu.pending_len(),
        slub::rcu::RCU_QUEUE_CAP - slub::rcu::DEFAULT_RCU_BLIMIT,
        "one quantum dispatched, the DONE remainder retained"
    );
    while state.rcu.pending_len() != 0 {
        synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    }
    assert_eq!(state.rcu.pending_len(), 0);
    assert_eq!(
        kmem_cache_shrink(&mut state, &mut model, &zonelist, a),
        Ok(1)
    );
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.rcu_free, SHEAF_NONE);
    assert_eq!(state.rcu.pending_len(), 1, "deferred exactly once");
    assert!(state.sheaf_pool.get(rcu_free).is_ok());
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0, "main flushed");

    // The next grace period frees the sheaf and its object once.
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(state.rcu.pending_len(), 0);
    assert!(
        state.sheaf_pool.get(rcu_free).is_err(),
        "freed exactly once"
    );
    assert!(
        !slabmem::is_slab(&model, 953),
        "the last object flushed: slab discarded empty"
    );
}

/// Failed-spare-flush cleanup: the spare flush fails loud before
/// the `rcu_free` handoff (a non-slab object); both detached
/// sheaves must return to their pcs slots (upstream has no
/// failure branch to drop them into).
#[test]
fn pcs_flush_all_failed_spare_flush_restores_slots() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, objs) = setup_slab(&mut state, &mut model, 954, 3);
    let main = fill_sheaf(&mut state, a, &objs[..1]);
    // The spare carries one address that is not in any slab:
    // virt_to_slab fails loud before any free is applied.
    let spare = fill_sheaf(&mut state, a, &[ZONE_BASE + 900 * 4096]);
    let rcu_free = fill_sheaf(&mut state, a, &objs[2..3]);
    state.cache_sheaves[a as usize].percpu[0].main = main;
    state.cache_sheaves[a as usize].percpu[0].spare = spare;
    state.cache_sheaves[a as usize].percpu[0].rcu_free = rcu_free;

    let err = pcs_flush_all(&mut state, &mut model, &zonelist, a);
    assert!(
        matches!(err, Err(SlabError::SlabNotFound(_))),
        "the spare flush fails loud: {err:?}"
    );
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.spare, spare, "the failed spare returns to its slot");
    assert_eq!(pcs.rcu_free, rcu_free, "the un-enqueued sheaf is not lost");
    assert_eq!(pcs.main, main);
    assert_eq!(state.rcu.pending_len(), 0, "nothing was deferred");
    assert_eq!(state.sheaf_pool.get(spare).unwrap().size, 1);
    assert_eq!(state.sheaf_pool.get(rcu_free).unwrap().size, 1);
    assert_eq!(
        state.sheaf_pool.get(main).unwrap().size,
        1,
        "main untouched"
    );
    let idx = 954;
    assert_eq!(
        slabmem::inuse(&model, idx).unwrap(),
        3,
        "no partial effects"
    );
}

// ---------------------------------------------------------------------------
// M-B.38 — the flush_all_cpus_locked driver family (docs/design/
// flush-recheck.md): has_pcs_used, the online drain, the rcu-sheaf
// barrier, the mem-offline sweep.
// ---------------------------------------------------------------------------

/// cpu0's pcs with a 2-object main sheaf on cache `a` (the other
/// cpus stay bootstrapped-empty).
fn park_main(state: &mut SlubState, a: u32, cpu: usize, objs: &[u64]) {
    let main = fill_sheaf(state, a, objs);
    state.cache_sheaves[a as usize].percpu[cpu].main = main;
}

#[test]
fn has_pcs_used_reads_every_slot() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, objs) = setup_slab(&mut state, &mut model, 960, 4);
    let zero = state.registry.insert(test_cache("hu-zero", 0)).unwrap();
    // Capacity 0: never used (the mem-offline gate witness).
    assert!(!slub::flush::has_pcs_used(&state, zero, 0));
    // Bootstrapped pcs: main exists but EMPTY, no spare/rcu_free.
    let main = fill_sheaf(&mut state, a, &[]);
    state.cache_sheaves[a as usize].percpu[0].main = main;
    assert!(!slub::flush::has_pcs_used(&state, a, 0));
    assert!(!slub::flush::has_pcs_used(&state, a, 1), "out-of-slot cpu");
    // NON-EMPTY main → used.
    state.sheaf_pool.get_mut(main).unwrap().size = 1;
    assert!(slub::flush::has_pcs_used(&state, a, 0));
    state.sheaf_pool.get_mut(main).unwrap().size = 0;
    // spare → used.
    let spare = fill_sheaf(&mut state, a, &objs[1..2]);
    state.cache_sheaves[a as usize].percpu[0].spare = spare;
    assert!(slub::flush::has_pcs_used(&state, a, 0));
    state.cache_sheaves[a as usize].percpu[0].spare = SHEAF_NONE;
    // rcu_free → used.
    let rcu_free = fill_sheaf(&mut state, a, &objs[2..3]);
    state.cache_sheaves[a as usize].percpu[0].rcu_free = rcu_free;
    assert!(slub::flush::has_pcs_used(&state, a, 0));
}

#[test]
fn flush_all_cpus_locked_drains_online_skips_unused_and_dead() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, objs) = setup_slab(&mut state, &mut model, 962, 4);
    park_main(&mut state, a, 0, &objs[..1]); // cpu0 used
    park_main(&mut state, a, 2, &objs[1..2]); // cpu2 used (ONLINE)
    park_main(&mut state, a, 3, &objs[2..3]); // cpu3 used but OFFLINE
    state.cpu_online[3] = false;
    // cpu1 stays bootstrapped-empty → gate skips it.

    slub::flush::flush_all_cpus_locked(&mut state, &mut model, &zonelist, a).unwrap();

    assert!(
        !state.slub_flush[0].skip && !state.slub_flush[2].skip,
        "used ONLINE cpus drained"
    );
    assert!(state.slub_flush[1].skip, "unused cpu skipped");
    assert_eq!(
        state.slub_flush[3].s,
        slub::init_chain::CACHE_NONE,
        "dead cpu never visited"
    );
    assert_eq!(state.current_cpu, 0, "the acting cpu is restored");
    assert_eq!(
        state
            .sheaf_pool
            .get(state.cache_sheaves[a as usize].percpu[0].main)
            .unwrap()
            .size,
        0
    );
    assert_eq!(
        state
            .sheaf_pool
            .get(state.cache_sheaves[a as usize].percpu[2].main)
            .unwrap()
            .size,
        0
    );
    assert_eq!(
        state
            .sheaf_pool
            .get(state.cache_sheaves[a as usize].percpu[3].main)
            .unwrap()
            .size,
        1,
        "the DEAD cpu's sheaf survives (its teardown owned the drain)"
    );
}

#[test]
fn flush_rcu_sheaves_on_cache_is_unconditional_and_keeps_skip() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, objs) = setup_slab(&mut state, &mut model, 964, 2);
    // cpu1 owns an rcu_free sheaf; cpu0 owns nothing.
    let rcu_free = fill_sheaf(&mut state, a, &objs[..1]);
    state.cache_sheaves[a as usize].percpu[1].rcu_free = rcu_free;
    // A stale skip decision must SURVIVE (the pin's INIT_WORK
    // writes only the work and sfw->s — P3's contrast to the
    // flush_all_cpus_locked gate).
    state.slub_flush[1].skip = true;

    slub::flush::flush_rcu_sheaves_on_cache(&mut state, a).unwrap();

    assert_eq!(
        state.cache_sheaves[a as usize].percpu[1].rcu_free,
        SHEAF_NONE
    );
    assert!(state.slub_flush[1].skip, "the drain leg never touches skip");
    for cpu in 0..slub::sheaf::NR_POSSIBLE_CPUS {
        if state.cpu_online[cpu] {
            assert_eq!(state.slub_flush[cpu].s, a, "EVERY online cpu was targeted");
        }
    }
    assert_eq!(
        state.rcu.pending_len(),
        1,
        "the detached sheaf reached call_rcu"
    );
    assert!(
        matches!(state.rcu.pending_slice()[0], Some((RcuKind::SheafNoBarn(s, c), _)) if s == rcu_free && c == a)
    );
}

#[test]
fn flush_all_rcu_sheaves_barriers_first_and_dispatches_all() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, objs) = setup_slab(&mut state, &mut model, 966, 2);
    // The dpw leg: a full rcu_free sheaf QUEUED by the gated path.
    let queued = fill_sheaf(&mut state, a, &objs[..1]);
    state.deferred[0].llist_add_sheaf(a, queued).unwrap();
    // The pcs leg: a second sheaf sitting in cpu1's rcu_free slot.
    let slotted = fill_sheaf(&mut state, a, &objs[1..2]);
    state.cache_sheaves[a as usize].percpu[1].rcu_free = slotted;

    slub::flush::flush_all_rcu_sheaves(&mut state, &mut model, &zonelist).unwrap();

    assert_eq!(
        state.deferred[0].sheaf_pending_len(),
        0,
        "the barrier delivered FIRST"
    );
    assert_eq!(
        state.rcu.pending_len(),
        0,
        "rcu_barrier dispatched both preceding callbacks"
    );
    assert_eq!(
        state.rcu.n_cbs_invoked, 2,
        "both sheaf handoffs counted (tree.c:2685)"
    );
    // The dpw handoff rode the BARN kind: a non-empty sheaf with
    // barn room is RETAINED on the full list (pin reuse). The
    // flush_rcu_sheaf handoff rode the NOBARN kind: flush + free.
    assert_eq!(
        state.barns[a as usize].nr_full(),
        1,
        "the barn kept the full sheaf"
    );
    assert!(
        state.sheaf_pool.get(slotted).is_err(),
        "the nobarn sheaf was freed"
    );
}

#[test]
fn deferred_work_barrier_runs_possible_cpus() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, objs) = setup_slab(&mut state, &mut model, 968, 1);
    // Pending work on a DEAD cpu (the pin's for_each_possible_cpu):
    state.cpu_online[2] = false;
    let sh = fill_sheaf(&mut state, a, &objs[..1]);
    state.deferred[2].llist_add_sheaf(a, sh).unwrap();

    slub::flush::deferred_work_barrier(&mut state, &mut model, &zonelist).unwrap();

    assert_eq!(
        state.deferred[2].sheaf_pending_len(),
        0,
        "dead cpu's work ran too"
    );
    assert!(!state.deferred[2].irq_work_queued());
    assert_eq!(state.current_cpu, 0, "acting cpu restored");
}

#[test]
fn slab_mem_going_offline_sweeps_every_cache_and_returns_zero() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    // Two caches: `a` (sheaves, cpu0 sheaf parked) + `b` (capacity
    // 0, one fully-held slab).
    let (a, mut objs) = setup_slab(&mut state, &mut model, 970, 4);
    let b_slab = {
        model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 972)
            .unwrap();
        let b = state
            .registry
            .insert(test_cache("flush-b-nosheaf", 0))
            .unwrap();
        state.barns[b as usize].allocated = true;
        let slab = new_slab(
            &mut state,
            &mut model,
            &zonelist,
            b,
            0,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE,
        )
        .unwrap()
        .expect("seeded slab");
        let s = *state.registry.get(b).unwrap();
        let mut out = vec![0u64; 2];
        slub::slab::alloc_from_new_slab(
            &mut model,
            &mut state.node_lists[b as usize],
            &s,
            slab.base_pfn,
            &mut out,
            2,
        )
        .unwrap();
        slab.base_pfn
    };
    park_main(&mut state, a, 0, &objs.drain(..2).collect::<Vec<_>>());
    // Free the two remaining `a` objects directly to the slab
    // (cpu0 sheaf lock HELD would route around — here straight).
    let held = objs.clone();
    for o in held {
        slub::free::kmem_cache_free(&mut state, &mut model, &zonelist, a, o).unwrap();
    }

    let ret =
        slub::flush::slab_mem_going_offline_callback(&mut state, &mut model, &zonelist).unwrap();

    assert_eq!(ret, 0, "the callback's constant 0");
    // Cache a: sheaf drained into the slab → all four objects free
    // → the slab DISCARDED by the sweep's do-shrink/drain legs.
    assert!(!slabmem::is_slab(&model, 970), "the fully free a-slab died");
    // Cache b: capacity 0 — the sweep STILL did its node shrink; the
    // two held objects keep the slab alive.
    assert!(
        slabmem::is_slab(&model, b_slab),
        "held objects survive the sweep"
    );
}
