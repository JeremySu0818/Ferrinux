// SPDX-License-Identifier: GPL-2.0-only
//! M-B.23a shrinker-subset host tests — the struct layouts (hand-derived
//! from the frozen baseline v7.3.9 `d88db0afbbce`: include/linux/shrinker.h:
//! 82-123, completion.h, swait.h:43-46, refcount.h, types.h rcu_head —
//! the !CONFIG_MEMCG / !CONFIG_SHRINKER_DEBUG legs) + the alloc/register
//! semantics over the slub/buddy model (the init_chain_tests seeding
//! precedent — the FIRST small-size kmalloc consumer through the model).

use shrinker::*;

// ===========================================================================
// L1: the layouts.
// ===========================================================================

#[test]
fn shrinker_layout() {
    // struct shrinker (shrinker.h:82-118): count_objects 0 +
    // scan_objects 8 + batch 16 + seeks 24 + flags 28 + refcount 32 +
    // pad 4 (the completion align 8) + done 40 + rcu 72 + private_data
    // 88 + list 96 + nr_deferred 112 → C size 120.
    assert_eq!(core::mem::offset_of!(Shrinker, count_objects), 0);
    assert_eq!(core::mem::offset_of!(Shrinker, scan_objects), 8);
    assert_eq!(core::mem::offset_of!(Shrinker, batch), 16);
    assert_eq!(core::mem::offset_of!(Shrinker, seeks), 24);
    assert_eq!(core::mem::offset_of!(Shrinker, flags), 28);
    assert_eq!(core::mem::offset_of!(Shrinker, refcount), 32);
    assert_eq!(core::mem::offset_of!(Shrinker, done), 40);
    assert_eq!(core::mem::offset_of!(Shrinker, rcu), 72);
    assert_eq!(core::mem::offset_of!(Shrinker, private_data), 88);
    assert_eq!(core::mem::offset_of!(Shrinker, list_next), 96);
    assert_eq!(core::mem::offset_of!(Shrinker, nr_deferred), 112);
    assert_eq!(SHRINKER_C_SIZE, 120);
}

#[test]
fn completion_swait_layouts() {
    // struct completion { unsigned int done; struct swait_queue_head
    // wait; } — done 0 + wait 8 (pad 4) + swait { lock 0 (raw_spinlock
    // 4 + pad 4) + task_list 8 } = 24 → completion 32.
    assert_eq!(core::mem::offset_of!(Completion, done), 0);
    assert_eq!(core::mem::offset_of!(Completion, wait), 8);
    assert_eq!(core::mem::size_of::<Completion>(), 32);
    assert_eq!(core::mem::offset_of!(SwaitQueueHead, lock_val), 0);
    assert_eq!(core::mem::offset_of!(SwaitQueueHead, task_list_next), 8);
    assert_eq!(core::mem::size_of::<SwaitQueueHead>(), 24);
    // struct rcu_head — next 0 + func 8 = 16.
    assert_eq!(core::mem::size_of::<RcuHead>(), 16);
    // The identity helpers (the C pointer identities): &obj->list =
    // addr + 96; &obj->done.wait.task_list = addr + 40 + 8 + 8 = 56.
    let mut sh = Shrinker::new();
    sh.alloc_addr = 0x1000;
    assert_eq!(sh.list_addr(), 0x1060);
    assert_eq!(sh.task_list_addr(), 0x1038);
}

#[test]
fn flags_constants() {
    // shrinker.h:122-132 + :119 + :58-59.
    assert_eq!(SHRINKER_REGISTERED, 1);
    assert_eq!(SHRINKER_ALLOCATED, 2);
    assert_eq!(SHRINKER_NUMA_AWARE, 4);
    assert_eq!(SHRINKER_MEMCG_AWARE, 8);
    assert_eq!(SHRINKER_NONSLAB, 16);
    assert_eq!(DEFAULT_SEEKS, 2);
    assert_eq!(SHRINK_STOP, u64::MAX);
    assert_eq!(SHRINK_EMPTY, u64::MAX - 1);
}

// ===========================================================================
// The alloc/register flow over the slub model (the FIRST small-kmalloc
// consumer — kmalloc-128 + kmalloc-8 through the model's decode).
// ===========================================================================

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::sheaf::SlubState;

/// The host-test buddy instantiation (F.4d: the OBJECT model — the
/// runtime-owner re-anchor; see seeded_model for the layout).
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

fn with_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

/// The seeded model (F.4d: the object model over a 16 MiB
/// single-ZONE_DMA layout, max_low = 0x1000; the mobility gate is
/// FALSE (present 4096 >= PAGEBLOCK_NR_PAGES * MIGRATE_TYPES = 3072
/// — the same fold the count fixture's default encoded). The seed
/// pfns of this file are all < 4096 (the ZONE_DMA span).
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

fn seed_o0(model: &mut Model, pfns: impl IntoIterator<Item = u64>) {
    for pfn in pfns {
        model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, pfn)
            .unwrap();
    }
}

fn order_cfg() -> slub::geometry::OrderConfig {
    slub::geometry::OrderConfig {
        min_order: slub::init::SLUB_MIN_ORDER,
        max_order: slub::init::SLUB_MAX_ORDER,
        min_objects: slub::init::SLUB_MIN_OBJECTS,
        nr_present_cpus: slub::init_chain::NR_CPU_IDS,
        nr_cpu_ids: slub::init_chain::NR_CPU_IDS,
    }
}

/// The chain + the shrinker window: alloc (the fields + the identities)
/// then register (the list links + the completion + the refcount).
#[test]
fn alloc_register_flow() {
    with_stack(|| {
        let mut model = seeded_model();
        // The init-chain seeding (the init_chain_tests seed_init_blocks
        // — 9 o0 + 6 o1) + spare o0 blocks for the kmalloc-128/8 slab
        // pages (the FIRST-CACHE-USE slabs are allocated at the object
        // alloc — the new_slab → alloc_slab_page path ×2 cache + the
        // sheaf refills).
        seed_o0(&mut model, 1000..1009u64);
        for i in 0..6u64 {
            let pfn = 2000 + 2 * i;
            model
                .oracle_seed_buddy_block(ZONE_DMA, 1, MIGRATE_UNMOVABLE as usize, pfn)
                .unwrap();
        }
        seed_o0(&mut model, 3000..3050u64);
        let mut state = SlubState::new();
        let zonelist = [ZONE_DMA];
        let mut banner = String::new();
        slub::init_chain::kmem_cache_init(
            &mut state,
            &mut model,
            &zonelist,
            &order_cfg(),
            &mut banner,
        )
        .unwrap();

        // shrinker_alloc(0, "vmap-node") — shrinker.c:690-747.
        let mut sh = shrinker_alloc(&mut state, &mut model, &zonelist, 0)
            .unwrap()
            .expect("alloc succeeds (the golden has free memory)");
        assert!(sh.alloc_addr != 0, "the kmalloc-128 identity");
        assert_eq!(sh.flags, SHRINKER_ALLOCATED); // 2 (:707)
        assert_eq!(sh.seeks, DEFAULT_SEEKS); // 2 (:708)
        assert_eq!(sh.batch, 0); // kzalloc
        assert_eq!(sh.refcount, 0); // pre-register
        assert_eq!(sh.rcu.next, 0);
        assert_eq!(sh.rcu.func, 0);
        assert_eq!(sh.private_data, 0);
        assert!(
            sh.nr_deferred != 0 && sh.nr_deferred != sh.alloc_addr,
            "the kmalloc-8 identity"
        );

        // The callbacks (the :5586-5587 stores — the caller's leg;
        // modelled values here).
        sh.count_objects = 0xAA00;
        sh.scan_objects = 0xBB00;

        // shrinker_register — shrinker.c:751-772 over an empty
        // (self-linked) list.
        let mut head = list::ListHead::new();
        let head_addr = core::ptr::addr_of!(head) as u64;
        head.init();
        shrinker_register(&mut sh, &mut head, head_addr).unwrap();

        let obj_list = sh.list_addr();
        assert_eq!(sh.flags, SHRINKER_ALLOCATED | SHRINKER_REGISTERED); // 3
        assert_eq!(sh.list_next, head_addr, "new->next = head (:759)");
        assert_eq!(sh.list_prev, head_addr, "new->prev = old tail (empty)");
        assert_eq!(
            head.next, obj_list,
            "prev->next = new (the C pointer identity)"
        );
        assert_eq!(head.prev, obj_list, "head->prev = new");

        // init_completion (:766) + the swait legs.
        assert_eq!(sh.done.done, 0);
        assert_eq!(sh.done.wait.lock_val, 0, "raw_spin_lock_init");
        assert_eq!(
            sh.done.wait.task_list_next,
            sh.task_list_addr(),
            "the SELF-link"
        );
        assert_eq!(sh.done.wait.task_list_prev, sh.task_list_addr());

        // refcount_set 1 (:772).
        assert_eq!(sh.refcount, 1);

        // The guard: a fresh (zeroed) object fails the ALLOCATED leg.
        let mut fresh = Shrinker::new();
        assert_eq!(
            shrinker_register(&mut fresh, &mut head, head_addr),
            Err(ShrinkerRegisterError::NotAllocated)
        );
        // The multi-shrinker boundary: a non-empty list (head.prev =
        // foreign) → ForeignPrev.
        let mut sh2 = Shrinker::new();
        sh2.alloc_addr = 0x2000;
        sh2.flags = SHRINKER_ALLOCATED;
        assert_eq!(
            shrinker_register(&mut sh2, &mut head, head_addr),
            Err(ShrinkerRegisterError::ForeignPrev)
        );
    });
}
