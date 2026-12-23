// SPDX-License-Identifier: GPL-2.0-only
//! M-B.19b.2 — the vmap_init_nodes flow pins (design §3.19 M-B.19).
//! The expected values are HAND-DERIVED from the frozen baseline
//! (v7.3.9 `d88db0afbbce`): `mm/vmalloc.c` (vmap_init_nodes :5449-5500,
//! the globals :982-984, the iterator :986-989, addr_to_node_id
//! :993-996, id_to_node :1003-1006, MAX_VA_SIZE_PAGES :947, the
//! struct :959-975) + the probe facts (tools/reference/vmalloc_struct_
//! sizes.sh — sizeof(vmap_node) = 6272; the product 4×6272 = 25088 →
//! the LARGE path — get_order(25088) = 3). The buddy seeding uses the
//! sheaf_tests pattern (the M-B.11d-d TEST_CAP 64). The harness-stack
//! discipline = the init_chain_tests precedent (the VmapState 532 KB +
//! SlubState 489 KB + the model exceed the default test stack — the
//! 8 MB worker spawn; NOT a baseline behavior point).

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA, ZONE_DMA32,
};
use memblock::RegionList;
use slub::sheaf::SlubState;
use vmalloc::{
    vmap_init_nodes, VmapState, MAX_VA_SIZE_PAGES, PR_ERR_ALLOC_ARRAY, SIZEOF_VMAP_NODE,
    VMALLOC_NODES_CAP, VMAP_ZONE_SIZE,
};

/// The host-test buddy instantiation (F.4d: the OBJECT model — the
/// runtime-owner re-anchor; see the fixture below for the layout.
/// The count model's TEST_CAP list-capacity concept is GONE: the
/// object lists are intrusive (unbounded — the oracle's unbounded
/// FIFO shape becomes the SAME shape, no mirror cap to size).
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
    buddy::PageData::new(0, Box::leak(vec![0u8; 32 << 20].into_boxed_slice()))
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

/// The 8 MB worker (the init_chain_tests run_chain precedent).
fn with_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

/// The seeded model (F.4d: the object model over a 256 MiB layout —
/// ZONE_DMA [0, 0x1000) + ZONE_DMA32 [0x1000, 0x10000); the mobility
/// gate FALSE (present 65536 >= 3072). Seeds route by pfn (the
/// `seed_zone` helper).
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

/// The fixture zone of a pfn (the two-zone layout).
fn seed_zone(pfn: u64) -> usize {
    if pfn < 0x1000 {
        ZONE_DMA
    } else {
        ZONE_DMA32
    }
}

/// The fixture zonelist (the populated zones DESCENDING — the payload
/// convention).
const ZONELIST: [usize; 2] = [ZONE_DMA32, ZONE_DMA];

/// Seed one block of `order` at `pfn` (the sheaf_tests seed_order —
/// the pageblock mt seeded for the rmqueue migratetype read).
fn seed_order(model: &mut Model, pfn: u64, order: usize) {
    model
        .oracle_seed_buddy_block(seed_zone(pfn), order, MIGRATE_UNMOVABLE as usize, pfn)
        .unwrap();
}

/// The node-init state assertion (the :5484-5499 loop product — every
/// node the loop visited).
fn assert_node_initialized(state: &VmapState, i: usize) {
    let vn = state.node(i).expect("node in range");
    assert!(vn.busy.head_init, "busy.head INIT_LIST_HEAD (:5486)");
    assert!(vn.lazy.head_init, "lazy.head INIT_LIST_HEAD (:5491)");
    assert!(
        vn.busy.lock.queued_spin_value_unlocked(),
        "busy.lock (:5487)"
    );
    assert!(
        vn.lazy.lock.queued_spin_value_unlocked(),
        "lazy.lock (:5492)"
    );
    assert!(
        vn.pool_lock.queued_spin_value_unlocked(),
        "pool_lock (:5498)"
    );
    assert_eq!(vn.busy.root, 0, "busy.root RB_ROOT (:5485)");
    assert_eq!(vn.lazy.root, 0, "lazy.root RB_ROOT (:5490)");
    for (p, pool) in vn.pool.iter().enumerate() {
        assert!(pool.head_init, "pool[{p}].head INIT_LIST_HEAD (:5494)");
        assert_eq!(pool.len, 0, "pool[{p}].len WRITE_ONCE (:5495)");
    }
    assert_eq!(vn.pool.len(), MAX_VA_SIZE_PAGES);
}

// ===========================================================================
// VN1: the n-gate (clamp min — n ≤ 1 → NO expansion; the defaults
// preserved; the loop runs on the single default).
// ===========================================================================

#[test]
fn vn1_n_gate_no_expansion() {
    with_stack(|| {
        let mut state = VmapState::new();
        let mut slub_state = SlubState::new();
        let mut model = seeded_model();
        let zonelist = ZONELIST;

        // num_possible_cpus = 1 → n = clamp(1, 1, 128) = 1 → the n > 1
        // gate (:5469) FALSE → no kmalloc_objs → the defaults (:982-984)
        // preserved; the loop (:5484) runs on the single (nr = 1).
        vmap_init_nodes(&mut state, &mut slub_state, &mut model, &zonelist, 1).unwrap();
        assert!(!state.allocated(), "no expansion (:5469 gate)");
        assert_eq!(state.nr_vmap_nodes(), 1, "the :983 default");
        assert_eq!(
            state.vmap_zone_size(),
            1,
            "the :984 default (NOT PAGE_SIZE)"
        );
        assert_eq!(state.pr_err_count(), 0, "no failure");
        assert_node_initialized(&state, 0);
        assert!(state.node(1).is_none(), "nr bounds the active set");

        // The clamp min: num_possible_cpus = 0 → clamp(0, 1, 128) = 1 →
        // the same no-expansion path.
        let mut state2 = VmapState::new();
        let mut slub_state2 = SlubState::new();
        let mut model2 = seeded_model();
        vmap_init_nodes(&mut state2, &mut slub_state2, &mut model2, &zonelist, 0).unwrap();
        assert!(!state2.allocated());
        assert_eq!(state2.nr_vmap_nodes(), 1);
        assert_eq!(state2.pr_err_count(), 0);
    });
}

// ===========================================================================
// VN2: the n = 2 boundary — the expansion TAKES (the product 2×6272 =
// 12544 → get_order = fls((12544-1)>>12) = fls(3) = 2 → the o2 hit
// @400).
// ===========================================================================

#[test]
fn vn2_n2_expansion_boundary() {
    with_stack(|| {
        let mut state = VmapState::new();
        let mut slub_state = SlubState::new();
        let mut model = seeded_model();
        seed_order(&mut model, 400, 2);
        let zonelist = ZONELIST;

        vmap_init_nodes(&mut state, &mut slub_state, &mut model, &zonelist, 2).unwrap();
        assert!(state.allocated(), "the :5476 expansion");
        assert_eq!(state.nr_vmap_nodes(), 2);
        assert_eq!(state.vmap_zone_size(), VMAP_ZONE_SIZE);
        assert_eq!(state.alloc_addr(), 400u64 << 12);
        // The large-path side effects (slub — M-B.19b.1): the vmstat
        // unconditional unreclaimable +PAGE_SIZE << 2; the range (400, 4).
        assert_eq!(slub_state.vmstat.unreclaimable_b, 4096u64 << 2);
        assert_eq!(slub_state.large_kmalloc.range_at(0), Some((400, 4)));
        assert_node_initialized(&state, 0);
        assert_node_initialized(&state, 1);
        assert!(state.node(2).is_none());
    });
}

// ===========================================================================
// VN3: the payload case (n = 4 — the golden's -smp 4): the product
// 4×6272 = 25088 → order 3 → the o3 hit @504 (the LP3 derivation — the object seed alignment guard rejects the count-era 500).
// ===========================================================================

#[test]
fn vn3_payload_n4() {
    with_stack(|| {
        let mut state = VmapState::new();
        let mut slub_state = SlubState::new();
        let mut model = seeded_model();
        seed_order(&mut model, 504, 3);
        let zonelist = ZONELIST;

        vmap_init_nodes(&mut state, &mut slub_state, &mut model, &zonelist, 4).unwrap();
        assert!(state.allocated());
        assert_eq!(state.nr_vmap_nodes(), 4);
        assert_eq!(
            state.vmap_zone_size(),
            65536,
            "(1 << 4) * PAGE_SIZE (:5474)"
        );
        assert_eq!(state.alloc_addr(), 504u64 << 12);
        assert_eq!(slub_state.vmstat.unreclaimable_b, 4096u64 << 3);
        assert_eq!(slub_state.large_kmalloc.range_at(0), Some((504, 8)));
        for i in 0..4 {
            assert_node_initialized(&state, i);
        }
        assert!(state.node(4).is_none());
    });
}

// ===========================================================================
// VN4: the kmalloc_objs None branch — the pr_err record (:5477-5479);
// the node layer disabled; the defaults preserved; the loop runs on
// the single.
// ===========================================================================

#[test]
fn vn4_pr_err_branch() {
    with_stack(|| {
        let mut state = VmapState::new();
        let mut slub_state = SlubState::new();
        let mut model = seeded_model();
        // NO supply seeded — the o3 request exhausts the walk → None.
        let zonelist = ZONELIST;

        vmap_init_nodes(&mut state, &mut slub_state, &mut model, &zonelist, 4).unwrap();
        assert_eq!(state.pr_err_count(), 1, "the :5478 pr_err fired");
        assert!(!state.allocated(), "the node layer disabled");
        assert_eq!(state.nr_vmap_nodes(), 1, "the :983 default preserved");
        assert_eq!(state.vmap_zone_size(), 1, "the :984 default preserved");
        assert_node_initialized(&state, 0);
        // The message constant (verbatim :5478).
        assert_eq!(
            PR_ERR_ALLOC_ARRAY,
            "Failed to allocate an array. Disable a node layer\n"
        );
    });
}

// ===========================================================================
// VN5: the clamp max — num_possible_cpus 200 → n = 128 → the product
// 128×6272 = 802816 → get_order = fls((802816-1)>>12) = fls(195) = 8
// → the o8 hit @0x1000 (span 4096..4351 — the zone range ✓). The
// DISCRIMINATOR: an unclamped n = 200 → 1254400 → order 9 → no supply
// → None → pr_err — the order-8 success proves the clamp.
// ===========================================================================

#[test]
fn vn5_clamp_max_128() {
    with_stack(|| {
        let mut state = VmapState::new();
        let mut slub_state = SlubState::new();
        let mut model = seeded_model();
        seed_order(&mut model, 0x1000, 8);
        let zonelist = ZONELIST;

        vmap_init_nodes(&mut state, &mut slub_state, &mut model, &zonelist, 200).unwrap();
        assert_eq!(state.pr_err_count(), 0, "the clamp held (no failure)");
        assert_eq!(state.nr_vmap_nodes(), VMALLOC_NODES_CAP as u32);
        assert_eq!(state.alloc_addr(), 0x1000u64 << 12);
        assert_eq!(slub_state.vmstat.unreclaimable_b, 4096u64 << 8);
        assert_eq!(slub_state.large_kmalloc.range_at(0), Some((0x1000, 256)));
        assert_node_initialized(&state, VMALLOC_NODES_CAP - 1);
        assert!(state.node(VMALLOC_NODES_CAP).is_none());
    });
}

// ===========================================================================
// VN6: the consumer computations — addr_to_node_id (:993-996 —
// (addr / zone) % nr), addr_to_node (:998-1001), id_to_node (:1003-
// 1006 — id % nr).
// ===========================================================================

#[test]
fn vn6_node_mapping() {
    with_stack(|| {
        // The expanded state (nr = 4, zone = 65536 — the VN3 shape).
        let mut state = VmapState::new();
        let mut slub_state = SlubState::new();
        let mut model = seeded_model();
        seed_order(&mut model, 504, 3);
        let zonelist = ZONELIST;
        vmap_init_nodes(&mut state, &mut slub_state, &mut model, &zonelist, 4).unwrap();

        // (addr / 65536) % 4 — the partition boundaries.
        assert_eq!(state.addr_to_node_id(0), 0);
        assert_eq!(state.addr_to_node_id(65535), 0);
        assert_eq!(state.addr_to_node_id(65536), 1);
        assert_eq!(state.addr_to_node_id(65536 * 3 + 1), 3);
        assert_eq!(state.addr_to_node_id(65536 * 4), 0, "the modulo wrap");
        assert_eq!(state.addr_to_node_id(65536 * 7 + 5), 3);
        // addr_to_node ≡ the id (the modulo bounds it).
        assert_eq!(state.addr_to_node(65536 * 2), Some(2));
        // id_to_node — id % 4.
        assert_eq!(state.id_to_node(0), Some(0));
        assert_eq!(state.id_to_node(5), Some(1));
        assert_eq!(state.id_to_node(4), Some(0));

        // The DEFAULT state (zone = 1, nr = 1 — :983-984): every
        // address maps to node 0 ((addr / 1) % 1 = 0).
        let state2 = VmapState::new();
        assert_eq!(state2.addr_to_node_id(12345678), 0);
        assert_eq!(state2.id_to_node(7), Some(0));
        assert!(state2.id_to_node(1).is_some());
    });
}

// ===========================================================================
// VN8: the new_zero/init_defaults pair (the M-B.12e precedent — the
// payload .bss placement: new_zero all-zero + init_defaults applies the
// :983-984 globals; new_zero + init_defaults == new field-for-field).
// ===========================================================================

#[test]
fn vn8_new_zero_init_pair() {
    with_stack(|| {
        let z = VmapState::new_zero();
        // The all-zero invariant (the .bss NOLOAD discipline — every
        // field observable via the accessors).
        assert_eq!(z.nr_vmap_nodes(), 0);
        assert_eq!(z.vmap_zone_size(), 0);
        assert!(!z.allocated());
        assert_eq!(z.alloc_addr(), 0);
        assert_eq!(z.pr_err_count(), 0);
        assert!(z.node(0).is_none(), "nr=0 bounds the active set");
        // The pair: init_defaults → new field-for-field.
        let mut z2 = VmapState::new_zero();
        z2.init_defaults();
        let n = VmapState::new();
        assert_eq!(z2.nr_vmap_nodes(), n.nr_vmap_nodes());
        assert_eq!(z2.vmap_zone_size(), n.vmap_zone_size());
        assert_eq!(z2.allocated(), n.allocated());
        assert_eq!(z2.alloc_addr(), n.alloc_addr());
        assert_eq!(z2.pr_err_count(), n.pr_err_count());
        // The nodes: both fresh (the static zero — the loop not run;
        // the field-for-field spot checks).
        let a = z2.node(0).unwrap();
        let b = n.node(0).unwrap();
        assert_eq!(a.busy.head_init, b.busy.head_init);
        assert_eq!(a.lazy.head_init, b.lazy.head_init);
        assert_eq!(a.pool[0].head_init, b.pool[0].head_init);
        assert_eq!(a.pool[0].len, b.pool[0].len);
        assert_eq!(a.purge_list, b.purge_list);
        assert_eq!(a.nr_purged, b.nr_purged);
        assert_eq!(a.skip_populate, b.skip_populate);
        assert!(a.busy.lock.queued_spin_value_unlocked());
        assert!(a.pool_lock.queued_spin_value_unlocked());
    });
}

// ===========================================================================
// VN7: the untouched fields — the static-zero record (the module
// header: purge_list/purge_work/nr_purged/skip_populate NOT touched by
// vmap_init_nodes — the decay/purge consumers :2301-2341).
// ===========================================================================

#[test]
fn vn7_untouched_fields_static_zero() {
    with_stack(|| {
        let mut state = VmapState::new();
        let mut slub_state = SlubState::new();
        let mut model = seeded_model();
        seed_order(&mut model, 504, 3);
        let zonelist = ZONELIST;
        vmap_init_nodes(&mut state, &mut slub_state, &mut model, &zonelist, 4).unwrap();
        let vn = state.node(0).unwrap();
        assert!(!vn.skip_populate, "skip_populate untouched (:963)");
        assert_eq!(vn.nr_purged, 0, "nr_purged untouched (:974)");
        assert_eq!(vn.purge_list, (0, 0), "purge_list static zero (:972)");
        // The constants (the probe + the baseline).
        assert_eq!(SIZEOF_VMAP_NODE, 6272);
        assert_eq!(MAX_VA_SIZE_PAGES, 256);
        assert_eq!(VMALLOC_NODES_CAP, 128);
        assert_eq!(VMAP_ZONE_SIZE, (1 << 4) * 4096);
    });
}
