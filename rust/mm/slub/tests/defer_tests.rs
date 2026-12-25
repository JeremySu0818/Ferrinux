// SPDX-License-Identifier: GPL-2.0-only
//! `kfree_nolock` / `defer_free` / `deferred_percpu_work_fn` /
//! `__kfree_rcu_sheaf` pins (mm/slub.c:6557, 6509, 6193, 6903):
//! the NOLOCK fast path pushes to the main sheaf; under
//! sheaf-lock contention the object defers and only
//! `run_deferred_work` frees it. M-B.37 (the irq row) adds the
//! `rcu_sheaves` queue (shared `irq_work`, llist drain order,
//! the `irqs_disabled()` fork, the delivery retention pin) and
//! the `__kfree_rcu_sheaf` bootstrap/decline legs.

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::cache::KmemCache;
use slub::defer::{defer_free, defer_rcu_sheaf, kfree_nolock, run_deferred_work, DEFER_QUEUE_CAP};
use slub::free::__kfree_rcu_sheaf;
use slub::geometry::{KmemCacheOrderObjects, OO_SHIFT};
use slub::gfp;
use slub::rcu::RcuKind;
use slub::sheaf::{new_slab, SlubState, SHEAF_NONE};
use slub::slab::{
    alloc_from_new_slab, object_address, object_index, SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT,
    SLAB_FREE_NOLOCK,
};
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

fn test_cache(name: &'static str) -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = name;
    c.object_size = 64;
    c.size = 64;
    c.flags = 0;
    c.allocflags = gfp::GFP_COMP;
    c.oo = oo(0, 64);
    c.min = oo(0, 64);
    c.sheaf_capacity = 4;
    c
}

fn seed(model: &mut Model, base: u64) {
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, base)
        .unwrap();
}

/// Cache `a` (sheaf_capacity 4) with a pool main sheaf, one
/// slab at `base_pfn`, and `count` objects taken from it.
/// Returns (cache_id, main, objects).
fn setup_with_objects(
    state: &mut SlubState,
    model: &mut Model,
    base_pfn: u64,
    count: u32,
) -> (u32, u32, Vec<u64>) {
    seed(model, base_pfn);
    let zonelist = [ZONE_DMA];
    let a = state.registry.insert(test_cache("defer-a")).unwrap();
    let main = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].main = main;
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
    (a, main, out)
}

#[test]
fn kfree_nolock_fast_path_pushes_to_main() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, main, objs) = setup_with_objects(&mut state, &mut model, 900, 1);
    let zonelist = [ZONE_DMA];
    kfree_nolock(&mut state, &mut model, &zonelist, a, objs[0]).unwrap();
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 1);
    assert_eq!(state.sheaf_pool.get(main).unwrap().objects[0], objs[0]);
    assert_eq!(state.deferred[0].pending_len(), 0);
    assert!(!state.deferred[0].irq_work_queued());
}

#[test]
fn kfree_nolock_null_and_unknown_are_noops() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, _objs) = setup_with_objects(&mut state, &mut model, 901, 0);
    let zonelist = [ZONE_DMA];
    kfree_nolock(&mut state, &mut model, &zonelist, a, 0).unwrap();
    // Unknown slab (the large_kmalloc WARN_ONCE + return).
    kfree_nolock(&mut state, &mut model, &zonelist, a, 0xdead_beef).unwrap();
    assert_eq!(state.deferred[0].pending_len(), 0);
    assert!(!state.deferred[0].irq_work_queued());
}

#[test]
fn kfree_nolock_defers_under_lock_contention() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, main, objs) = setup_with_objects(&mut state, &mut model, 902, 2);
    let zonelist = [ZONE_DMA];
    // A competing holder: the trylock declines, so both frees
    // defer instead of touching the slab.
    state.sheaf_lock(a).unwrap();
    kfree_nolock(&mut state, &mut model, &zonelist, a, objs[0]).unwrap();
    kfree_nolock(&mut state, &mut model, &zonelist, a, objs[1]).unwrap();
    assert_eq!(state.deferred[0].pending_len(), 2);
    assert!(state.deferred[0].irq_work_queued());
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);
    let idx = 902;
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 2, "not yet freed");
    state.sheaf_unlock(a).unwrap();

    // IRQ exit: the deferred work frees both objects.
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        (2, 0)
    );
    assert_eq!(state.deferred[0].pending_len(), 0);
    assert!(!state.deferred[0].irq_work_queued());
    // Both objects freed: the slab is empty and (min_partial 0)
    // discarded by __slab_free, so its table entry is gone.
    assert!(!slabmem::is_slab(&model, 902));
    // Draining an empty queue is a no-op (and the UNQUEUED work
    // never delivers: the gate, the pin's `M` handler).
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        (0, 0)
    );
}

#[test]
fn defer_free_queues_irq_work_only_on_first_add() {
    let mut state = SlubState::new();
    assert!(defer_free(&mut state, 0, object_address(910, 64, 0)).unwrap());
    assert!(!defer_free(&mut state, 0, object_address(910, 64, 1)).unwrap());
    assert_eq!(state.deferred[0].pending_len(), 2);
    assert!(state.deferred[0].irq_work_queued());
    // The preempt guard is balanced.
    assert_eq!(state.cpus[0].preempt_depth, 0);
}

#[test]
fn defer_free_overflow_fails_loud() {
    let mut state = SlubState::new();
    for i in 0..DEFER_QUEUE_CAP as u64 {
        defer_free(&mut state, 0, object_address(920, 64, i as u32)).unwrap();
    }
    assert_eq!(
        defer_free(&mut state, 0, object_address(920, 64, 0)),
        Err(SlabError::DeferredQueueOverflow)
    );
}

#[test]
fn kfree_nolock_cache_mismatch_fails_loud() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 903, 1);
    let b = state.registry.insert(test_cache("defer-b")).unwrap();
    let zonelist = [ZONE_DMA];
    assert_eq!(
        kfree_nolock(&mut state, &mut model, &zonelist, b, objs[0]),
        Err(SlabError::ObjectCacheMismatch(objs[0], b, a))
    );
    assert_eq!(state.deferred[0].pending_len(), 0);
}

// ---------------------------------------------------------------------------
// M-B.37 (the irq row) — the rcu_sheaves queue, the shared irq_work,
// the `__kfree_rcu_sheaf` legs.
// ---------------------------------------------------------------------------

/// The `local_trylock` decline → `fail:` false (slub.c:6207-6208):
/// no queue grows, the model lock stays exactly as the holder left
/// it.
#[test]
fn kfree_rcu_sheaf_trylock_decline_fails() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 904, 1);
    let zonelist = [ZONE_DMA];
    state.sheaf_lock(a).unwrap();
    assert!(!__kfree_rcu_sheaf(
        &mut state,
        &mut model,
        &zonelist,
        a,
        objs[0],
        SLAB_FREE_NOLOCK
    )
    .unwrap());
    state.sheaf_unlock(a).unwrap();
    assert_eq!(state.deferred[0].sheaf_pending_len(), 0);
    assert_eq!(state.rcu.pending_len(), 0);
}

/// `!cache_has_sheaves(s)` (the bootstrap/debug cache): unlock +
/// fail (slub.c:6215-6218); the unlock is witnessed by the
/// blocking lock then succeeding.
#[test]
fn kfree_rcu_sheaf_declines_without_sheaves() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (_a, _main, objs) = setup_with_objects(&mut state, &mut model, 905, 1);
    let mut c = test_cache("defer-nosheaf");
    c.sheaf_capacity = 0;
    let b = state.registry.insert(c).unwrap();
    let zonelist = [ZONE_DMA];
    assert!(!__kfree_rcu_sheaf(
        &mut state,
        &mut model,
        &zonelist,
        b,
        objs[0],
        SLAB_FREE_NOLOCK
    )
    .unwrap());
    state.sheaf_lock(b).unwrap();
    state.sheaf_unlock(b).unwrap();
}

/// The bootstrap `pcs->spare && pcs->spare->size == 0` take-over
/// (slub.c:6221-6225) — the spare MOVES to rcu_free.
#[test]
fn kfree_rcu_sheaf_bootstrap_empty_spare_takeover() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 906, 1);
    let zonelist = [ZONE_DMA];
    let spare = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].spare = spare;
    assert!(__kfree_rcu_sheaf(
        &mut state,
        &mut model,
        &zonelist,
        a,
        objs[0],
        SLAB_FREE_NOLOCK
    )
    .unwrap());
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.rcu_free, spare);
    assert_eq!(pcs.spare, SHEAF_NONE);
    let sh = state.sheaf_pool.get(spare).unwrap();
    assert_eq!(sh.size, 1);
    assert_eq!(sh.objects[0], objs[0]);
    assert_eq!(state.deferred[0].sheaf_pending_len(), 0);
}

/// The bootstrap `barn_get_empty_sheaf(barn, allow_spin)` arm
/// (slub.c:6231-6233): the barn's empty sheaf is taken (the
/// `allow_spin=false` trylock path — the barn is uncontended
/// here).
#[test]
fn kfree_rcu_sheaf_bootstrap_barn_get() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 907, 1);
    let zonelist = [ZONE_DMA];
    let empty = state.sheaf_pool.alloc(a, 4).unwrap();
    state.barns[a as usize].put_empty_sheaf(empty).unwrap();
    assert_eq!(state.barns[a as usize].nr_empty(), 1);
    assert!(__kfree_rcu_sheaf(
        &mut state,
        &mut model,
        &zonelist,
        a,
        objs[0],
        SLAB_FREE_NOLOCK
    )
    .unwrap());
    assert_eq!(state.cache_sheaves[a as usize].percpu[0].rcu_free, empty);
    assert_eq!(state.barns[a as usize].nr_empty(), 0);
}

/// The capacity detach with IRQs ENABLED: the direct
/// `call_rcu(&rcu_sheaf->rcu_head, rcu_free_sheaf)` arm
/// (slub.c:6299-6301) — the rcu queue takes a SHEAF entry, the
/// dpw stays empty.
#[test]
fn kfree_rcu_sheaf_detach_direct_callrcu_arm() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 908, 4);
    let zonelist = [ZONE_DMA];
    let s1 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].rcu_free = s1;
    for o in &objs {
        assert!(
            __kfree_rcu_sheaf(&mut state, &mut model, &zonelist, a, *o, SLAB_FREE_NOLOCK).unwrap()
        );
    }
    assert_eq!(
        state.cache_sheaves[a as usize].percpu[0].rcu_free,
        SHEAF_NONE
    );
    let sh = state.sheaf_pool.get(s1).unwrap();
    assert_eq!(sh.size, 4);
    assert_eq!(sh.node, 0); // `numa_node_id()`
    assert_eq!(state.rcu.pending_len(), 1);
    assert!(
        matches!(state.rcu.pending_slice()[0],
                 Some((RcuKind::Sheaf(s, c), _)) if s == s1 && c == a),
        "the direct arm enqueues the SHEAF kind"
    );
    assert_eq!(state.deferred[0].sheaf_pending_len(), 0);
    assert!(!state.deferred[0].irq_work_queued());
}

/// The capacity detach with IRQs DISABLED (the
/// `!allow_spin && irqs_disabled()` fork): the full sheaf joins
/// `dpw->rcu_sheaves` (the rcu queue does NOT grow); only the
/// delivery enqueues it.
#[test]
fn kfree_rcu_sheaf_detach_irqs_defer_arm() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 909, 4);
    let zonelist = [ZONE_DMA];
    state.cpus[0].interrupts_enabled = false;
    let s1 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].rcu_free = s1;
    for o in &objs {
        assert!(
            __kfree_rcu_sheaf(&mut state, &mut model, &zonelist, a, *o, SLAB_FREE_NOLOCK).unwrap()
        );
    }
    assert_eq!(state.rcu.pending_len(), 0);
    assert_eq!(state.deferred[0].sheaf_pending_len(), 1);
    assert!(state.deferred[0].irq_work_queued());
    // The delivery drains the sheaf leg into the rcu FIFO.
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        (0, 1)
    );
    assert_eq!(state.deferred[0].sheaf_pending_len(), 0);
    assert_eq!(state.rcu.pending_len(), 1);
    assert!(matches!(state.rcu.pending_slice()[0],
                 Some((RcuKind::Sheaf(s, c), _)) if s == s1 && c == a));
}

/// The `rcu_sheaves` drain is the llist HEAD order —
/// MOST-RECENT-FIRST (`llist_add` prepends): the newest sheaf
/// enqueues into the rcu FIFO FIRST.
#[test]
fn rcu_sheaves_drain_order_is_llist_newest_first() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let a = state.registry.insert(test_cache("defer-a")).unwrap();
    let zonelist = [ZONE_DMA];
    let s1 = state.sheaf_pool.alloc(a, 4).unwrap();
    let s2 = state.sheaf_pool.alloc(a, 4).unwrap();
    assert!(defer_rcu_sheaf(&mut state, a, s1).unwrap()); // queued on the first add
    assert!(!defer_rcu_sheaf(&mut state, a, s2).unwrap()); // second: not was-empty
    assert_eq!(state.deferred[0].sheaf_pending_len(), 2);
    assert!(state.deferred[0].irq_work_queued());
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        (0, 2)
    );
    assert!(
        matches!(state.rcu.pending_slice()[0],
                 Some((RcuKind::Sheaf(s, _), _)) if s == s2),
        "s2 (newest) drains FIRST"
    );
    assert!(matches!(state.rcu.pending_slice()[1],
                 Some((RcuKind::Sheaf(s, _), _)) if s == s1));
}

/// The `objects` drain runs MOST-RECENT-FIRST (the llist head
/// order, slub.c:6524-6545): `__slab_free` pushes each object
/// onto the slab freelist singly, so the LAST drained (the
/// oldest deferral) ends up at the freelist HEAD. The corpus
/// witness is the rd-defer-drain L line's head index (probe P1
/// DETECTED a FIFO mutant, docs/design/irq-recheck.md §4); this
/// unit pins the FULL two-link chain (head + next), which the
/// single L-line head only half-sees.
#[test]
fn objects_drain_order_is_llist_newest_first() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    // 3 objects allocated, 2 deferred: the slab keeps one live
    // object (stays partial — no discard to confuse the read).
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 914, 3);
    let zonelist = [ZONE_DMA];
    state.sheaf_lock(a).unwrap();
    kfree_nolock(&mut state, &mut model, &zonelist, a, objs[0]).unwrap();
    kfree_nolock(&mut state, &mut model, &zonelist, a, objs[1]).unwrap();
    state.sheaf_unlock(a).unwrap();
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        (2, 0)
    );
    // objs[1] deferred LAST is the llist head → drained FIRST;
    // objs[0] drains LAST → its push is the freelist head.
    let s = *state.registry.get(a).unwrap();
    let head = slabmem::freelist_head(&model, 914).unwrap();
    assert_eq!(
        head as u32,
        object_index(914, s.size, objs[0]).unwrap(),
        "the freelist head is the LAST-drained (oldest-deferred) object"
    );
    // And the second link is the FIRST-drained (newest-deferred)
    // one (the whole LIFO chain, newest deferral deepest).
    let next = slabmem::get_freepointer(&model, 914, s.size, s.offset, head as u32).unwrap();
    assert_eq!(next as u32, object_index(914, s.size, objs[1]).unwrap());
}

/// All queues share the ONE `irq_work`: the second queue's
/// was-empty add is TRUE but the flag was already set; a single
/// delivery drains BOTH queues (slub.c:6523-6552).
#[test]
fn rcu_sheaves_and_objects_share_the_irq_work() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 910, 1);
    let zonelist = [ZONE_DMA];
    defer_free(&mut state, a, objs[0]).unwrap();
    assert!(state.deferred[0].irq_work_queued());
    let s1 = state.sheaf_pool.alloc(a, 4).unwrap();
    assert!(defer_rcu_sheaf(&mut state, a, s1).unwrap());
    assert!(state.deferred[0].irq_work_queued());
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        (1, 1)
    );
    assert!(!state.deferred[0].irq_work_queued());
    assert_eq!(state.rcu.pending_len(), 1);
}

/// The `rcu_sheaves` bound fails loud (the unbounded pin llist —
/// the model's bound), and the defer arm carries NO preempt
/// bracket (the leg runs under the local_trylock).
#[test]
fn sheaf_queue_overflow_fails_loud() {
    let mut state = SlubState::new();
    for i in 0..DEFER_QUEUE_CAP as u32 {
        defer_rcu_sheaf(&mut state, 0, i).unwrap();
    }
    assert_eq!(
        defer_rcu_sheaf(&mut state, 0, 999),
        Err(SlabError::SheafDeferQueueOverflow)
    );
    assert_eq!(state.cpus[0].preempt_depth, 0);
}

/// The delivery's retention discipline (recorded model deviation —
/// the pin's `call_rcu` is infallible): on an rcu-FIFO overflow the
/// failed sheaf entry STAYS queued and the queued flag is RE-ARMED
/// so the survivor can be delivered again.
#[test]
fn sheaves_leg_retention_on_rcu_overflow() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, _objs) = setup_with_objects(&mut state, &mut model, 911, 0);
    let zonelist = [ZONE_DMA];
    let s1 = state.sheaf_pool.alloc(a, 4).unwrap();
    defer_rcu_sheaf(&mut state, a, s1).unwrap();
    for i in 0..slub::rcu::RCU_QUEUE_CAP as u64 {
        state.rcu.call_rcu(RcuKind::Slab(0x1000 + i, 0)).unwrap();
    }
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist),
        Err(SlabError::RcuQueueOverflow)
    );
    assert_eq!(state.deferred[0].sheaf_pending_len(), 1);
    assert!(state.deferred[0].irq_work_queued());
}

/// Drain-then-RE-QUEUE: the queued flag clears at the delivery and
/// the next first add re-arms it (the `M J M` corpus leg).
#[test]
fn requeue_after_delivery() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 912, 2);
    let zonelist = [ZONE_DMA];
    state.sheaf_lock(a).unwrap();
    kfree_nolock(&mut state, &mut model, &zonelist, a, objs[0]).unwrap();
    state.sheaf_unlock(a).unwrap();
    assert!(state.deferred[0].irq_work_queued());
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        (1, 0)
    );
    assert!(!state.deferred[0].irq_work_queued());
    state.sheaf_lock(a).unwrap();
    kfree_nolock(&mut state, &mut model, &zonelist, a, objs[1]).unwrap();
    state.sheaf_unlock(a).unwrap();
    assert!(state.deferred[0].irq_work_queued());
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        (1, 0)
    );
}

/// `deferred_percpu_work` is a `DEFINE_PER_CPU` instance: the work
/// joins and drains on the CURRENT cpu's slot only (the C
/// harness's `deferred_percpu_work[h_cpu]` array).
#[test]
fn deferred_work_is_per_cpu() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 913, 1);
    let zonelist = [ZONE_DMA];
    state.current_cpu = 1;
    defer_free(&mut state, a, objs[0]).unwrap();
    assert_eq!(state.deferred[1].pending_len(), 1);
    assert_eq!(state.deferred[0].pending_len(), 0);
    assert!(!state.deferred[0].irq_work_queued());
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        (1, 0)
    );
    assert_eq!(state.deferred[1].pending_len(), 0);
}

#[test]
fn rejected_full_sheaf_keeps_prior_entries_and_unlocks() {
    for irq_off in [false, true] {
        let mut model = seeded_model();
        let mut state = SlubState::new();
        let (a, _, objs) = setup_with_objects(&mut state, &mut model, 908, 4);
        let id = state.sheaf_pool.alloc(a, 4).unwrap();
        state.cache_sheaves[a as usize].percpu[0].rcu_free = id;
        state.cpus[0].interrupts_enabled = !irq_off;
        let cap = if irq_off {
            DEFER_QUEUE_CAP
        } else {
            slub::rcu::RCU_QUEUE_CAP
        };
        for _ in 0..cap {
            let fill = state.sheaf_pool.alloc(a, 4).unwrap();
            if irq_off {
                defer_rcu_sheaf(&mut state, a, fill).unwrap();
            } else {
                state.rcu.call_rcu(RcuKind::SheafNoBarn(fill, a)).unwrap();
            }
        }
        let push = |st: &mut SlubState, m: &mut Model, o| {
            __kfree_rcu_sheaf(st, m, &[ZONE_DMA], a, o, SLAB_FREE_NOLOCK)
        };
        for o in &objs[..3] {
            assert!(push(&mut state, &mut model, *o).unwrap());
        }
        assert_eq!(
            push(&mut state, &mut model, objs[3]),
            Err(if irq_off {
                SlabError::SheafDeferQueueOverflow
            } else {
                SlabError::RcuQueueOverflow
            })
        );
        assert_eq!(state.cache_sheaves[a as usize].percpu[0].rcu_free, id);
        assert_eq!(state.sheaf_pool.get(id).unwrap().size, 3);
        assert!(state.sheaf_trylock(a));
        state.sheaf_unlock(a).unwrap();
        if irq_off {
            assert_eq!(
                run_deferred_work(&mut state, &mut model, &[ZONE_DMA]),
                Err(SlabError::RcuQueueOverflow)
            );
        } else {
            slub::rcu::synchronize_rcu(&mut state, &mut model, &[ZONE_DMA]).unwrap();
        }
        assert!(push(&mut state, &mut model, objs[3]).unwrap());
        assert_eq!(&state.sheaf_pool.get(id).unwrap().objects[..4], &objs[..]);
    }
}

#[test]
fn rejected_object_retains_remaining_work_on_target_cpu() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _, objs) = setup_with_objects(&mut state, &mut model, 908, 3);
    state.current_cpu = 1;
    defer_free(&mut state, a, objs[0]).unwrap();
    defer_free(&mut state, a, ZONE_BASE + 900 * 4096).unwrap();
    defer_free(&mut state, a, objs[1]).unwrap();
    let id = state.sheaf_pool.alloc(a, 4).unwrap();
    defer_rcu_sheaf(&mut state, a, id).unwrap();
    state.current_cpu = 0;
    assert!(slub::flush::deferred_work_barrier(&mut state, &mut model, &[ZONE_DMA]).is_err());
    assert_eq!(state.current_cpu, 0);
    assert_eq!(state.deferred[1].pending_len(), 2);
    assert_eq!(state.deferred[1].sheaf_pending_len(), 1);
    assert!(state.deferred[1].irq_work_queued());
    assert_eq!(slabmem::inuse(&model, 908).unwrap(), 2);
}
