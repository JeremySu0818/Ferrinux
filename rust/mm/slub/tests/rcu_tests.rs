// SPDX-License-Identifier: GPL-2.0-only
//! RCU deferred reclamation pins: deferred sheaves/slabs stay
//! present until `synchronize_rcu` runs a grace period, then
//! the upstream callbacks fire in FIFO order.

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::cache::{KmemCache, SLAB_TYPESAFE_BY_RCU};
use slub::geometry::KmemCacheOrderObjects;
use slub::gfp;
use slub::rcu::{flush_rcu_free, free_slab_deferred, synchronize_rcu, RcuKind};
use slub::sheaf::{new_slab, SlubState, SHEAF_NONE};
use slub::slab::{NUMA_NO_NODE, SLAB_ALLOC_DEFAULT};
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
    memory.add(0, 256 << 20).unwrap();
    let spans = zone_spans(&memory, 0x10000);
    let arena = PageArena::new(sparse_backing(&memory));
    let mut m = BuddyObjModel::new(ZONE_BASE, arena, page_window(), &spans, false);
    m.memmap_init(&memory, 0x10000).unwrap();
    m.memmap_init_reserved_pages(&RegionList::new(), 0x10000)
        .unwrap();
    m
}

fn test_cache(flags: u32) -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = "rcu";
    c.object_size = 64;
    c.size = 64;
    c.offset = 32;
    c.flags = flags;
    c.allocflags = gfp::GFP_COMP;
    c.oo = KmemCacheOrderObjects { x: 64 };
    c.min = c.oo;
    c
}

#[test]
fn rcu_slab_deferred_until_grace_period() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 800)
        .unwrap();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let id = state
        .registry
        .insert(test_cache(SLAB_TYPESAFE_BY_RCU))
        .unwrap();
    let alloc = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        id,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("slab");
    assert_eq!(alloc.base_pfn, 800);
    assert_eq!(state.vmstat.unreclaimable_b, 4096);

    // Deferred: the slab stays in the table, vmstat unchanged.
    free_slab_deferred(&mut state, &mut model, id, 800).unwrap();
    assert_eq!(state.rcu.pending_len(), 1);
    assert!(slabmem::is_slab(&model, 800));
    assert_eq!(state.vmstat.unreclaimable_b, 4096);

    // Grace period: the callback frees it.
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(state.rcu.pending_len(), 0);
    assert_eq!(state.rcu.completed_gp, 1);
    assert!(!slabmem::is_slab(&model, 800));
    assert_eq!(state.vmstat.unreclaimable_b, 0);
}

#[test]
fn rcu_burst_dispatches_blimit_quanta() {
    // M-B.33 (design slub-rcuqueue-machine.md P1): rcu_do_batch
    // (tree.c:2613-2615) dispatches at most max(blimit=10, len>>7)
    // DONE callbacks per pass; the quantum excess stays queued for
    // the next advance. A single dispatch freeing all 11 is the
    // retired full-drain model.
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 4, MIGRATE_UNMOVABLE as usize, 800)
        .unwrap();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let id = state
        .registry
        .insert(test_cache(SLAB_TYPESAFE_BY_RCU))
        .unwrap();
    let mut pfns = Vec::new();
    for _ in 0..11 {
        let alloc = new_slab(
            &mut state,
            &mut model,
            &zonelist,
            id,
            0,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE,
        )
        .unwrap()
        .expect("slab");
        pfns.push(alloc.base_pfn);
    }
    for pfn in &pfns {
        free_slab_deferred(&mut state, &mut model, id, *pfn).unwrap();
    }
    assert_eq!(state.rcu.pending_len(), 11);
    assert_eq!(state.vmstat.unreclaimable_b, 11 * 4096);

    // One advance dispatches the blimit quantum; the DONE
    // remainder stays charged and queued (DONE is not released).
    // The RETURN is the rcu_do_batch invoked-count leg (tree.c:2684).
    let dispatched = synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(
        dispatched,
        slub::rcu::DEFAULT_RCU_BLIMIT,
        "the advance returns its dispatched count"
    );
    assert_eq!(
        state.rcu.pending_len(),
        11 - slub::rcu::DEFAULT_RCU_BLIMIT,
        "quantum 10 dispatched, the FIFO tail carried"
    );
    assert_eq!(
        state.rcu.pending_slice()[0].map(|(kind, _)| kind),
        Some(RcuKind::Slab(pfns[10], id)),
        "the carried entry is the FIFO tail, still stamped"
    );
    assert_eq!(state.vmstat.unreclaimable_b, 4096, "still charged");

    // The next advance frees it (its stamp completed with the
    // first one: the carried batch needs no new grace period).
    let dispatched = synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(dispatched, 1, "the carried FIFO tail dispatches");
    assert_eq!(state.rcu.pending_len(), 0);
    for pfn in &pfns {
        assert!(!slabmem::is_slab(&model, *pfn), "slab {pfn} freed");
    }
    assert_eq!(state.vmstat.unreclaimable_b, 0);
}

#[test]
fn rcu_defer_stamps_the_awaited_grace_period() {
    // M-B.33 (P5): the entry stamp is the generation the callback
    // WAITS FOR (__call_rcu_common's rcu_seq_snap: a deferral while
    // no GP is open kicks completed+1), not the completed
    // generation at enqueue time.
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 1, MIGRATE_UNMOVABLE as usize, 800)
        .unwrap();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let id = state
        .registry
        .insert(test_cache(SLAB_TYPESAFE_BY_RCU))
        .unwrap();
    let first = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        id,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("slab");
    free_slab_deferred(&mut state, &mut model, id, first.base_pfn).unwrap();
    assert_eq!(
        state.rcu.pending_slice()[0],
        Some((RcuKind::Slab(first.base_pfn, id), 1)),
        "stamp = the GP it waits for (0 completed + 1, the kick)"
    );
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(state.rcu.completed_gp, 1);
    let second = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        id,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("slab");
    free_slab_deferred(&mut state, &mut model, id, second.base_pfn).unwrap();
    assert_eq!(
        state.rcu.pending_slice()[0],
        Some((RcuKind::Slab(second.base_pfn, id), 2)),
        "the next kick waits completed + 1"
    );
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(state.rcu.completed_gp, 2);
    assert_eq!(state.rcu.pending_len(), 0);
}

#[test]
fn rcu_slab_non_typesafe_frees_immediately() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 801)
        .unwrap();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let id = state.registry.insert(test_cache(0)).unwrap();
    new_slab(
        &mut state,
        &mut model,
        &zonelist,
        id,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap();
    free_slab_deferred(&mut state, &mut model, id, 801).unwrap();
    assert_eq!(state.rcu.pending_len(), 0);
    assert!(!slabmem::is_slab(&model, 801));
}

#[test]
fn rcu_sheaf_flush_rcu_free_deferred() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 802, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let id = state.registry.insert(test_cache(0)).unwrap();
    state.registry.get_mut(id).unwrap().min_partial = 5;
    state.barns[id as usize].allocated = true;
    // A sheaf holding one real object (taken from a slab).
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        id,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("slab");
    let mut out = [0u64; 1];
    slub::slab::alloc_from_new_slab(
        &mut model,
        &mut state.node_lists[id as usize],
        &test_cache(0),
        slab.base_pfn,
        &mut out,
        1,
    )
    .unwrap();
    let sheaf = state.sheaf_pool.alloc(id, 4).unwrap();
    state.sheaf_pool.get_mut(sheaf).unwrap().objects[0] = out[0];
    state.sheaf_pool.get_mut(sheaf).unwrap().size = 1;
    state.cache_sheaves[id as usize].percpu[0].rcu_free = sheaf;

    assert!(flush_rcu_free(&mut state, id).unwrap());
    assert_eq!(
        state.cache_sheaves[id as usize].percpu[0].rcu_free,
        SHEAF_NONE
    );
    // Deferred: the sheaf is still in the pool, object not flushed.
    assert_eq!(state.sheaf_pool.get(sheaf).unwrap().size, 1);
    assert_eq!(state.rcu.pending_len(), 1);

    // Grace period: flushed + freed (barn full put is bypassed by
    // the nobarn form: the sheaf slot is released).
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert!(state.sheaf_pool.get(sheaf).is_err(), "sheaf freed after GP");
    assert_eq!(slabmem::inuse(&model, slab.base_pfn).unwrap(), 0);
}

#[test]
fn rcu_queue_overflow_fails_loud() {
    let mut state = SlubState::new();
    for _ in 0..slub::rcu::RCU_QUEUE_CAP {
        state.rcu.call_rcu(RcuKind::Slab(0, 0)).unwrap();
    }
    assert_eq!(
        state.rcu.call_rcu(RcuKind::Slab(0, 0)),
        Err(slub::slab::SlabError::RcuQueueOverflow)
    );
}

/// Fill the queue to `RCU_QUEUE_CAP` with real empty sheaves of
/// `fill_id` (a grace period releases every one of them).
fn fill_rcu_queue(state: &mut SlubState, fill_id: u32) {
    for _ in 0..slub::rcu::RCU_QUEUE_CAP {
        let sheaf = state.sheaf_pool.alloc(fill_id, 4).unwrap();
        state
            .rcu
            .call_rcu(RcuKind::SheafNoBarn(sheaf, fill_id))
            .unwrap();
    }
    assert_eq!(state.rcu.pending_len(), slub::rcu::RCU_QUEUE_CAP);
}

/// A cache with one slab, one object in a sheaf parked in
/// `percpu[0].rcu_free`. Returns (cache id, sheaf id, base pfn).
fn slot_sheaf_with_object(
    state: &mut SlubState,
    model: &mut Model,
    zonelist: &[usize],
    base_pfn: u64,
    min_partial: u32,
) -> (u32, u32, u64) {
    seed_blocks(model, base_pfn, 1);
    let id = state.registry.insert(test_cache(0)).unwrap();
    state.registry.get_mut(id).unwrap().min_partial = min_partial;
    let slab = new_slab(
        state,
        model,
        zonelist,
        id,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("slab");
    let mut out = [0u64; 1];
    let s = *state.registry.get(id).unwrap();
    slub::slab::alloc_from_new_slab(
        &mut *model,
        &mut state.node_lists[id as usize],
        &s,
        slab.base_pfn,
        &mut out,
        1,
    )
    .unwrap();
    let sheaf = state.sheaf_pool.alloc(id, 4).unwrap();
    state.sheaf_pool.get_mut(sheaf).unwrap().objects[0] = out[0];
    state.sheaf_pool.get_mut(sheaf).unwrap().size = 1;
    state.cache_sheaves[id as usize].percpu[0].rcu_free = sheaf;
    (id, sheaf, slab.base_pfn)
}

/// Overflow handoff retention (slub.c:3069-3070 `call_rcu` —
/// upstream infallible; the bounded model queue must return
/// ownership, not clear the `pcs->rcu_free` slot).
#[test]
fn flush_rcu_free_overflow_retains_slot() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let fill = state.registry.insert(test_cache(0)).unwrap();
    fill_rcu_queue(&mut state, fill);
    let (id, sheaf, _) = slot_sheaf_with_object(&mut state, &mut model, &zonelist, 803, 5);

    assert_eq!(
        flush_rcu_free(&mut state, id),
        Err(slub::slab::SlabError::RcuQueueOverflow)
    );
    assert_eq!(
        state.cache_sheaves[id as usize].percpu[0].rcu_free, sheaf,
        "the rejected handoff returns ownership to the slot"
    );
    assert_eq!(state.rcu.pending_len(), slub::rcu::RCU_QUEUE_CAP);
    assert_eq!(state.sheaf_pool.get(sheaf).unwrap().size, 1);
}

/// Overflow retention + a single successful retry: the deferred
/// sheaf is flushed and freed exactly once.
#[test]
fn flush_rcu_free_overflow_retry_defers_and_frees_once() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let fill = state.registry.insert(test_cache(0)).unwrap();
    fill_rcu_queue(&mut state, fill);
    let (id, sheaf, base_pfn) = slot_sheaf_with_object(&mut state, &mut model, &zonelist, 804, 5);

    assert_eq!(
        flush_rcu_free(&mut state, id),
        Err(slub::slab::SlabError::RcuQueueOverflow)
    );
    assert_eq!(state.cache_sheaves[id as usize].percpu[0].rcu_free, sheaf);

    // The advances drain the backlog in blimit quanta (M-B.33);
    // the retained sheaf is untouched (still held by the slot,
    // object still in use).
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    while state.rcu.pending_len() != 0 {
        synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    }
    assert_eq!(state.rcu.pending_len(), 0);
    assert_eq!(state.sheaf_pool.get(sheaf).unwrap().size, 1);
    let idx = base_pfn;
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 1);

    // The single retry defers it once.
    assert!(flush_rcu_free(&mut state, id).unwrap());
    assert_eq!(
        state.cache_sheaves[id as usize].percpu[0].rcu_free,
        SHEAF_NONE
    );
    assert_eq!(state.rcu.pending_len(), 1);

    // The next grace period frees the sheaf and flushes its only
    // object exactly once.
    let gp_before = state.rcu.completed_gp;
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(state.rcu.pending_len(), 0);
    assert_eq!(
        state.rcu.completed_gp,
        gp_before + 1,
        "exactly one further advance freed it"
    );
    assert!(state.sheaf_pool.get(sheaf).is_err(), "sheaf freed once");
    let idx = base_pfn;
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 0);
}

/// Nested discard progress: a grace-period callback that empties
/// a `SLAB_TYPESAFE_BY_RCU` slab nests a `free_slab_deferred`
/// `call_rcu` (sheaf.rs slab_empty ← `__slab_free`); the nested
/// entry waits for the NEXT grace period and then completes.
#[test]
fn sync_rcu_nested_slab_free_waits_next_gp() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 805, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let mut c = test_cache(SLAB_TYPESAFE_BY_RCU);
    c.oo = KmemCacheOrderObjects { x: 2 };
    c.min = c.oo;
    let id = state.registry.insert(c).unwrap();
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        id,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("slab");
    let mut out = [0u64; 2];
    let s = *state.registry.get(id).unwrap();
    slub::slab::alloc_from_new_slab(
        &mut model,
        &mut state.node_lists[id as usize],
        &s,
        slab.base_pfn,
        &mut out,
        2,
    )
    .unwrap();
    let sheaf = state.sheaf_pool.alloc(id, 4).unwrap();
    state.sheaf_pool.get_mut(sheaf).unwrap().objects[..2].copy_from_slice(&out);
    state.sheaf_pool.get_mut(sheaf).unwrap().size = 2;
    state.cache_sheaves[id as usize].percpu[0].rcu_free = sheaf;
    assert!(flush_rcu_free(&mut state, id).unwrap());

    // GP1: the sheaf callback frees the sheaf; the object flush
    // empties the slab, whose deferred free nests into the queue.
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(state.rcu.completed_gp, 1);
    assert!(state.sheaf_pool.get(sheaf).is_err(), "sheaf freed in GP1");
    assert_eq!(state.rcu.pending_len(), 1, "the nested slab free waits");
    assert_eq!(
        state.rcu.pending_slice()[0].map(|(kind, _)| kind),
        Some(RcuKind::Slab(slab.base_pfn, id))
    );
    assert!(
        slabmem::is_slab(&model, slab.base_pfn),
        "the slab survives until the next grace period"
    );

    // GP2: the nested entry runs; the slab is released.
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(state.rcu.completed_gp, 2);
    assert_eq!(state.rcu.pending_len(), 0);
    assert!(!slabmem::is_slab(&model, slab.base_pfn));
    assert_eq!(state.vmstat.unreclaimable_b, 0);
}

/// Callback-failure preservation: a failing callback stops the
/// grace-period dispatch, and the failed entry plus the unrun
/// remainder stay queued in FIFO order (nothing is silently
/// dropped; the failure stays loud on the next attempt).
#[test]
fn sync_rcu_callback_failure_preserves_pending_fifo() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let id = state.registry.insert(test_cache(0)).unwrap();
    // A sheaf whose single object is not in any slab (fail-loud
    // virt_to_slab) and a valid empty sheaf behind it.
    let bad = state.sheaf_pool.alloc(id, 4).unwrap();
    state.sheaf_pool.get_mut(bad).unwrap().objects[0] = ZONE_BASE + 900 * 4096;
    state.sheaf_pool.get_mut(bad).unwrap().size = 1;
    let good = state.sheaf_pool.alloc(id, 4).unwrap();
    state.rcu.call_rcu(RcuKind::SheafNoBarn(bad, id)).unwrap();
    state.rcu.call_rcu(RcuKind::SheafNoBarn(good, id)).unwrap();

    let err = synchronize_rcu(&mut state, &mut model, &zonelist);
    assert!(
        matches!(err, Err(slub::slab::SlabError::SlabNotFound(_))),
        "the flush fails loud: {err:?}"
    );
    assert_eq!(state.rcu.completed_gp, 1);
    assert_eq!(
        state.rcu.pending_slice(),
        &[
            Some((RcuKind::SheafNoBarn(bad, id), 1)),
            Some((RcuKind::SheafNoBarn(good, id), 1)),
        ],
        "the failed entry and the unrun remainder stay queued, FIFO"
    );
    assert!(state.sheaf_pool.get(bad).is_ok());
    assert!(
        state.sheaf_pool.get(good).is_ok(),
        "the unrun sheaf survives"
    );

    // The failure stays loud; the queue is never silently emptied.
    let err = synchronize_rcu(&mut state, &mut model, &zonelist);
    assert!(matches!(err, Err(slub::slab::SlabError::SlabNotFound(_))));
    assert_eq!(state.rcu.pending_len(), 2);
    assert!(state.sheaf_pool.get(good).is_ok());
}

fn seed_blocks(model: &mut Model, base: u64, n: usize) {
    for i in 0..n {
        model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, base + i as u64)
            .unwrap();
    }
}

#[test]
fn current_cpu_flush_locks_and_restores_its_own_slot() {
    let mut st = SlubState::new();
    let id = st.registry.insert(test_cache(0)).unwrap();
    let a = st.sheaf_pool.alloc(id, 4).unwrap();
    let b = st.sheaf_pool.alloc(id, 4).unwrap();
    st.cache_sheaves[id as usize].percpu[0].rcu_free = a;
    st.cache_sheaves[id as usize].percpu[1].rcu_free = b;
    st.current_cpu = 1;
    st.sheaf_lock(id).unwrap();
    assert!(flush_rcu_free(&mut st, id).is_err());
    st.sheaf_unlock(id).unwrap();
    assert!(flush_rcu_free(&mut st, id).unwrap());
    assert_eq!(
        st.rcu.pending_slice()[0],
        Some((RcuKind::SheafNoBarn(b, id), 1))
    );
    assert_eq!(st.cache_sheaves[id as usize].percpu[0].rcu_free, a);
    assert!(!flush_rcu_free(&mut st, id).unwrap());
    st.cache_sheaves[id as usize].percpu[1].rcu_free = st.sheaf_pool.alloc(id, 4).unwrap();
    let saved = st.cache_sheaves[id as usize].percpu[1].rcu_free;
    for _ in 1..slub::rcu::RCU_QUEUE_CAP {
        let x = st.sheaf_pool.alloc(id, 4).unwrap();
        st.rcu.call_rcu(RcuKind::SheafNoBarn(x, id)).unwrap();
    }
    assert_eq!(
        flush_rcu_free(&mut st, id),
        Err(slub::slab::SlabError::RcuQueueOverflow)
    );
    assert_eq!(st.cache_sheaves[id as usize].percpu[1].rcu_free, saved);
    assert_eq!(st.cpus[1].preempt_depth, 0);
}

#[test]
fn nested_slab_callbacks_progress_at_capacity() {
    for (initial, count, direct) in [
        (31, 2, false),
        (32, 2, false),
        (32, 40, false),
        (31, 2, true),
    ] {
        let mut m = seeded_model();
        seed_blocks(&mut m, 805, count);
        let mut st = SlubState::new();
        let mut c = test_cache(SLAB_TYPESAFE_BY_RCU);
        c.oo.x = 1;
        c.min = c.oo;
        let id = st.registry.insert(c).unwrap();
        let sh = st.sheaf_pool.alloc(id, count as u32).unwrap();
        let mut pfns = Vec::new();
        for i in 0..count {
            let s = new_slab(
                &mut st,
                &mut m,
                &[ZONE_DMA],
                id,
                0,
                SLAB_ALLOC_DEFAULT,
                NUMA_NO_NODE,
            )
            .unwrap()
            .unwrap();
            pfns.push(s.base_pfn);
            let mut out = [0];
            slub::slab::alloc_from_new_slab(
                &mut m,
                &mut st.node_lists[id as usize],
                &c,
                s.base_pfn,
                &mut out,
                1,
            )
            .unwrap();
            st.sheaf_pool.get_mut(sh).unwrap().objects[i] = out[0];
        }
        st.sheaf_pool.get_mut(sh).unwrap().size = count as u32;
        if !direct {
            st.rcu.call_rcu(RcuKind::SheafNoBarn(sh, id)).unwrap();
        }
        for _ in usize::from(!direct)..initial {
            let x = st.sheaf_pool.alloc(id, 4).unwrap();
            st.rcu.call_rcu(RcuKind::SheafNoBarn(x, id)).unwrap();
        }
        if direct {
            // Outside callback dispatch the original capacity gate holds.
            let result = slub::sheaf::sheaf_flush_unused(&mut st, &mut m, id, sh);
            assert_eq!(result, Err(slub::slab::SlabError::RcuQueueOverflow));
            assert_eq!(st.sheaf_pool.get(sh).unwrap().size, 1);
            assert_eq!(slabmem::inuse(&m, pfns[0]).unwrap(), 1);
            assert_eq!(slabmem::inuse(&m, pfns[1]).unwrap(), 0);
            synchronize_rcu(&mut st, &mut m, &[ZONE_DMA]).unwrap();
            // M-B.33: one advance is a blimit quantum, so the
            // flush-time deferral may ride a later batch; drain
            // until THAT slab is freed, then the original pin.
            while slabmem::is_slab(&m, *pfns.last().unwrap()) {
                synchronize_rcu(&mut st, &mut m, &[ZONE_DMA]).unwrap();
            }
            assert!(!slabmem::is_slab(&m, pfns.pop().unwrap()));
            slub::rcu::rcu_free_sheaf_nobarn(&mut st, &mut m, &[ZONE_DMA], sh, id).unwrap();
        } else {
            synchronize_rcu(&mut st, &mut m, &[ZONE_DMA]).unwrap();
        }
        // The continuation: the deferred slabs queued (inline or on
        // the linked chain) in retire order, stamped for the next
        // open GP. M-B.33: an advance dispatches one blimit quantum,
        // so the continuation rides BEHIND the empty-sheaf backlog
        // instead of standing alone after one full drain - the
        // FIFO-suffix snapshot preserves the original queue-content
        // and stamp pins.
        let stamp = if direct {
            st.rcu.completed_gp + 1 // the outside-dispatch deferral kicked it
        } else {
            2 // opened by the first advance's callbacks
        };
        let expected: Vec<_> = pfns
            .iter()
            .rev()
            .map(|&pfn| (RcuKind::Slab(pfn, id), stamp))
            .collect();
        let q: Vec<_> = st
            .rcu
            .pending(&m)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(
            q.len() >= expected.len(),
            "the nested deferrals stayed queued"
        );
        assert_eq!(
            &q[q.len() - expected.len()..],
            &expected[..],
            "FIFO suffix: retire order, awaited-GP stamps"
        );
        assert!(st.sheaf_pool.get(sh).is_err());
        // Quantum drain to full release (the original final pins).
        while st.rcu.pending_len() != 0 {
            synchronize_rcu(&mut st, &mut m, &[ZONE_DMA]).unwrap();
        }
        assert_eq!(st.rcu.pending_len(), 0);
        assert_eq!(st.vmstat.unreclaimable_b, 0);
    }
}
