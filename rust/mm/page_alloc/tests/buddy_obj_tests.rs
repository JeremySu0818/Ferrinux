// SPDX-License-Identifier: GPL-2.0-only
//! F.3a object-core host tests: layout pins, page-state semantics,
//! the boot free path over REAL struct pages, the object-vs-count
//! model differential (the D16 replacement contract), the FPI/head-
//! tail decision legs, and the fail-loud guards.

use buddy::{
    zone_spans, BuddyFreeInput, BuddyFreeError, BuddyFreeModel, ListSink,
    MemmapSpan, PageArena, PageObj, BuddyObjError, BuddyObjModel,
    SectionTable, MIGRATE_MOVABLE, MIGRATE_TYPES, NR_PAGE_ORDERS,
    NR_SECTION_ROOTS, PAGE_OBJ_SIZE, PAGE_TYPE_NONE, PG_RESERVED,
    PAGES_PER_SECTION, FPI_NONE, MAX_NR_ZONES, SECTION_MAP_SIZE,
};
use memblock::RegionList;

/// Synthetic stable zone-base identity address (the list heads are
/// never dereferenced — only address-compared). The F.3c arena
/// addresses are REAL (the sparse fixture below derefs the struct
/// pages).
const ZONE_BASE: u64 = 0x3000_0000_0000;

const PMD_ALIGN: u64 = 2 << 20;

// ---------------------------------------------------------------------------
// Scenario scaffolding.
// ---------------------------------------------------------------------------

struct Fixture<'a> {
    model: BuddyObjModel<'a>,
    max_pfn: u64,
    max_low: u64,
}

/// The F.3c sparse fixture: run the REAL sparse walks
/// (`memblocks_present` + `sparse_init`) with a heap-backed
/// allocation callback over a leaked ZEROED buffer — the identity
/// addresses are real (the arena struct pages get dereferenced, the
/// same caller-pinned-stability contract the payload satisfies via
/// memblock reservations). The C-era backing layout: root table +
/// chunks + usemaps + one PMD block per present section.
fn sparse_backing(memory: &RegionList) -> SectionTable<'static> {
    let max_pfn = memory
        .iter()
        .map(|r| (r.base + r.size) >> 12)
        .max()
        .unwrap_or(0);
    let nsec = max_pfn.div_ceil(PAGES_PER_SECTION).max(1);
    // Root table + usemaps + per-section PMD blocks + 2 MiB-align
    // slack + margin.
    let need = NR_SECTION_ROOTS * 8
        + (nsec as usize + 4) * SECTION_MAP_SIZE as usize
        + (nsec as usize) * 64
        + 65536;
    let mut backing = vec![0u64; need.div_ceil(8) + PMD_ALIGN as usize / 8];
    let raw = backing.as_mut_ptr() as u64;
    let base = (raw + PMD_ALIGN - 1) & !(PMD_ALIGN - 1);
    std::mem::forget(backing); // the identity addresses live forever
    // SAFETY (test): `backing` is leaked so [base, base + need)
    // (sized above, inside the buffer — base ≤ raw + PMD_ALIGN) is
    // exclusively owned here; the roots slice covers exactly the
    // root-table region and the bump cursor starts beyond it (no
    // aliasing); base is 2 MiB-aligned so every 2 MiB/64-aligned
    // allocation lands aligned.
    let roots =
        unsafe { core::slice::from_raw_parts_mut(base as *mut u64, NR_SECTION_ROOTS) };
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

/// The boot-init sequence the object model mirrors: sparse_init (via
/// the fixture above) -> memmap_init -> memmap_init_reserved_pages
/// (the C order, mm_init.c:2634-2635 + the memblock.c:2454 marking
/// leg).
fn boot(memory: &RegionList, reserved: &RegionList) -> Fixture<'static> {
    let max_pfn = memory
        .iter()
        .map(|r| (r.base + r.size) >> 12)
        .max()
        .unwrap_or(0);
    let max_low = max_pfn;
    let spans = zone_spans(memory, max_low);
    let mobility_disabled =
        spans.zone_present.iter().sum::<u64>() < 512 * 4;
    let arena = PageArena::new(sparse_backing(memory));
    let mut model =
        BuddyObjModel::new(ZONE_BASE, arena, &spans, mobility_disabled);
    model
        .memmap_init(memory, max_pfn)
        .expect("memmap_init");
    model
        .memmap_init_reserved_pages(reserved, max_pfn)
        .expect("reserved marking");
    Fixture {
        model,
        max_pfn,
        max_low,
    }
}

fn mem(res: &[(u64, u64)]) -> RegionList {
    let mut l = RegionList::new();
    for &(b, s) in res {
        l.add(b, s).expect("memory add");
    }
    l
}

// ---------------------------------------------------------------------------
// 1. Layout pins (the gdb DWARF extraction, btf-20261218T135138Z).
// ---------------------------------------------------------------------------

#[test]
fn pageobj_layout_pins() {
    assert_eq!(PAGE_OBJ_SIZE, 64);
    assert_eq!(core::mem::size_of::<PageObj>(), 64);
    assert_eq!(core::mem::align_of::<PageObj>(), 16);
    assert_eq!(core::mem::offset_of!(PageObj, flags), 0);
    assert_eq!(core::mem::offset_of!(PageObj, next), 8);
    assert_eq!(core::mem::offset_of!(PageObj, prev), 16);
    assert_eq!(core::mem::offset_of!(PageObj, mapping), 24);
    assert_eq!(core::mem::offset_of!(PageObj, index), 32);
    assert_eq!(core::mem::offset_of!(PageObj, private), 40);
    assert_eq!(core::mem::offset_of!(PageObj, page_type), 48);
    assert_eq!(core::mem::offset_of!(PageObj, ref_count), 52);
    assert_eq!(
        core::mem::size_of::<buddy::FreeArea>(),
        72,
        "struct free_area"
    );
    assert_eq!(core::mem::offset_of!(buddy::FreeArea, nr_free), 64);
}

// ---------------------------------------------------------------------------
// 2. Page-state semantics.
// ---------------------------------------------------------------------------

#[test]
fn page_state_semantics() {
    let mut p = PageObj::default();
    // links (ZONE bits 56..57, NODE bits 58..63).
    p.set_links(1, 0);
    assert_eq!(p.zonenum(), 1);
    assert_eq!(p.zone_id(), 1);
    p.set_links(2, 5);
    assert_eq!(p.zonenum(), 2);
    assert_eq!(p.zone_id(), (5 << 2) | 2);
    // reserved.
    assert!(!p.is_reserved());
    p.set_reserved();
    assert_eq!(p.flags & PG_RESERVED, PG_RESERVED);
    assert!(p.is_reserved());
    p.clear_reserved();
    assert!(!p.is_reserved());
    // buddy type + the collision guards.
    p.page_type = PAGE_TYPE_NONE; // the initialized-page state
    assert!(p.set_buddy().is_ok());
    assert!(p.is_buddy());
    assert!(p.set_buddy().is_ok()); // idempotent (the C guard leg)
    p.page_type = 0xf5 << 24; // PGTY_slab — a foreign type
    assert_eq!(
        p.set_buddy(),
        Err(buddy::ObjError::SetBuddyCollision)
    );
    assert_eq!(
        p.clear_buddy(),
        Err(buddy::ObjError::ClearBuddyCollision)
    );
    // init_single_page: zero + links + refcount 1 + mapcount -1 + the
    // INIT_LIST_HEAD self-link.
    let mut q = PageObj::default();
    q.private = 0xdead;
    q.init_single_page(7, 0, 0, 0xABCD_0000);
    assert_eq!(q.private, 0);
    assert_eq!(q.ref_count(), 1);
    assert_eq!(q.page_type, PAGE_TYPE_NONE);
    assert_eq!(q.next, 0xABCD_0000);
    assert_eq!(q.prev, 0xABCD_0000);
    assert_eq!(q.zonenum(), 0);
}

// ---------------------------------------------------------------------------
// 3. The boot free path over real pages — the pinned small case.
// ---------------------------------------------------------------------------

#[test]
fn boot_free_16mb_all_free() {
    let memory = mem(&[(0, 16 << 20)]);
    let reserved = RegionList::new();
    let mut fx = boot(&memory, &reserved);
    let freed = fx
        .model
        .memblock_free_all(&memory, &reserved, fx.max_low)
        .expect("free_all");
    assert_eq!(freed, 4096);

    // 4 MAX_ORDER blocks in chronological (tail-insert) order.
    let list = {
        let mut v = Vec::new();
        fx.model
            .walk_free_list(0, 10, MIGRATE_MOVABLE as usize, |pfn| {
                v.push(pfn);
                Ok(())
            })
            .unwrap();
        v
    };
    assert_eq!(list, vec![0x0, 0x400, 0x800, 0xc00]);
    // The counters (the F.3d carriers).
    assert_eq!(fx.model.nr_free_pages(), 4096);
    assert_eq!(fx.model.totalram_pages(), 4096);
    assert_eq!(fx.model.listed_page_total().unwrap(), 4096);
    assert_eq!(fx.model.zones[0].managed_pages, 4096);
    // Page states: heads are PageBuddy with the order in private and
    // refcount 0; every page lost PG_RESERVED.
    for base in [&list[0], &list[1], &list[2], &list[3]] {
        let h = fx.model.memmap.page(*base).unwrap();
        assert!(h.is_buddy());
        assert_eq!(h.buddy_order(), 10);
        assert_eq!(h.ref_count(), 0);
        assert!(!h.is_reserved());
    }
    // A non-head page inside a block: not buddy.
    assert!(!fx.model.memmap.page(0x410).unwrap().is_buddy());
}

// ---------------------------------------------------------------------------
// 4. The object-vs-count differential (the D16 replacement contract).
// ---------------------------------------------------------------------------

struct ListLog {
    lists: Vec<Vec<u64>>,
}

fn lidx(z: usize, o: u32, mt: u8) -> usize {
    (z * NR_PAGE_ORDERS + o as usize) * MIGRATE_TYPES + mt as usize
}

impl ListLog {
    fn new() -> Self {
        ListLog {
            lists: vec![
                Vec::new();
                MAX_NR_ZONES * NR_PAGE_ORDERS * MIGRATE_TYPES
            ],
        }
    }
}

impl ListSink for ListLog {
    fn inserted(&mut self, zone: usize, order: u32, mt: u8, pfn: u64) {
        self.lists[lidx(zone, order, mt)].push(pfn);
    }
    fn deleted(&mut self, zone: usize, order: u32, mt: u8, pfn: u64) {
        let v = &mut self.lists[lidx(zone, order, mt)];
        let pos = v
            .iter()
            .position(|&x| x == pfn)
            .unwrap_or_else(|| panic!("deleted {pfn:#x} not in its list"));
        v.remove(pos);
    }
}

fn differential_scenario(name: &str, mr: &[(u64, u64)], br: &[(u64, u64)]) {
    let memory = mem(mr);
    let reserved = mem(br);

    // The count model (the LIVE payload path — ListSink replay of the
    // chronological TAIL inserts + the positional deletes).
    let mut max_pfn = 0u64;
    for r in memory.iter() {
        let e = (r.base + r.size) >> 12;
        if e > max_pfn {
            max_pfn = e;
        }
    }
    let spans = zone_spans(&memory, max_pfn);
    let input = BuddyFreeInput {
        memory: &memory,
        reserved: &reserved,
        max_low_pfn: max_pfn,
        zones: &spans,
    };
    let mut count_model = BuddyFreeModel::new();
    let mut log = ListLog::new();
    let res: Result<buddy::BuddyFreeResult, BuddyFreeError> =
        count_model.run(&input, &mut log);
    let cres = match res {
        Ok(r) => r,
        Err(e) => {
            // A count-model fail-loud (e.g. the RANGE_INDEX bound)
            // must be matched by the object model succeeding where
            // the bound does not apply — the corpus scenarios stay
            // in range; anything out of range is a test bug.
            panic!("{name}: count model fail-loud: {e:?}")
        }
    };

    // The object model.
    let mut fx = boot(&memory, &reserved);
    let freed = fx
        .model
        .memblock_free_all(&memory, &reserved, max_pfn)
        .expect("obj free_all");

    // Total + managed equality.
    assert_eq!(freed, cres.total_freed, "{name}: total freed");
    for z in 0..MAX_NR_ZONES {
        assert_eq!(
            fx.model.zones[z].managed_pages as u64, cres.managed[z],
            "{name}: managed zone {z}"
        );
    }
    // The per-cell list SEQUENCES (the object walk vs the replayed
    // chronological order) + the nr_free counters.
    for z in 0..MAX_NR_ZONES {
        for o in 0..NR_PAGE_ORDERS {
            for mt in 0..MIGRATE_TYPES {
                let mut v = Vec::new();
                fx.model
                    .walk_free_list(z, o, mt, |pfn| {
                        v.push(pfn);
                        Ok(())
                    })
                    .unwrap();
                assert_eq!(
                    v, log.lists[lidx(z, o as u32, mt as u8)],
                    "{name}: cell {z}/{o}/{mt} list order"
                );
                assert_eq!(
                    fx.model.zones[z].free_area[o].nr_free as usize,
                    (0..MIGRATE_TYPES)
                        .map(|m2| log.lists[lidx(z, o as u32, m2 as u8)].len())
                        .sum::<usize>(),
                    "{name}: cell {z}/{o} nr_free"
                );
            }
        }
    }
    // Conservation on the object side.
    assert_eq!(fx.model.listed_page_total().unwrap(), freed, "{name}: listed");
    assert_eq!(fx.model.nr_free_pages(), freed, "{name}: NR_FREE_PAGES");
    assert_eq!(fx.model.totalram_pages(), freed, "{name}: totalram");
}

#[test]
fn differential_count_vs_object_corpus() {
    // The oracle-corpus shapes (mirroring scenarios.txt) + the
    // two-zone/hole/fragmentation extensions.
    differential_scenario("b1-tiny-256", &[(0x100000, 0x100000)], &[]);
    differential_scenario(
        "b2-fragmented",
        &[(0, 64 << 20)],
        &[(0, 1 << 20), (0x10000, 0x20000)],
    );
    differential_scenario(
        "b4-max-low-clamp",
        &[(0, 6 << 20)],
        &[(0, 1 << 20)],
    );
    differential_scenario(
        "hole-in-section",
        &[(0, 16 << 20), (48 << 20, 16 << 20)],
        &[(0, 512 << 10)],
    );
    differential_scenario(
        "two-zone-cross",
        &[(0, 64 << 20)],
        &[(8 << 20, 1 << 20)], // straddles... 8M-9M < 16M DMA limit
    );
    differential_scenario(
        "dma32-normal",
        &[(0, 640 << 20)], // crosses the 4 GiB? no — 640M stays DMA32
        &[(0, 2 << 20)],
    );
    differential_scenario(
        "fine-frag",
        &[(0, 32 << 20)],
        &[
            (0, 0x5000),
            (0x800000, 0x1000),
            (0x3c00, 0x400),
            (0x1f00000, 0x2000),
        ],
    );
}

// ---------------------------------------------------------------------------
// 5. The FPI head/tail decision legs (buddy_merge_likely).
// ---------------------------------------------------------------------------

/// Merge-LIKELY geometry: free blocks o4@0, o4@0x20, o3@0x30,
/// o2@0x38 (memory [0,0x3C) pfns, reserved [0x10,0x20)) + a second
/// o2@0x108 (memory [0x100,0x10C)) so the o2 list is [0x38, 0x108].
/// Freeing 0x38 with FPI_NONE: the parent [0x38,0x40)'s order-3
/// buddy 0x30 IS free → buddy_merge_likely TRUE → TAIL insert →
/// [0x108, 0x38].
#[test]
fn fpi_none_merge_likely_tail() {
    let memory = mem(&[(0, 0x3C * 4096), (0x100 * 4096, 0xC * 4096)]);
    let reserved = mem(&[(0x10 * 4096, 0x10 * 4096)]);
    let mut fx = boot(&memory, &reserved);
    fx.model
        .memblock_free_all(&memory, &reserved, fx.max_low)
        .expect("free_all");

    let mut o2 = Vec::new();
    fx.model
        .walk_free_list(0, 2, MIGRATE_MOVABLE as usize, |p| {
            o2.push(p);
            Ok(())
        })
        .unwrap();
    assert_eq!(o2, vec![0x38, 0x108], "the o2 geometry is pinned");

    // Unhook 0x38 (the rmqueue-leg), then the FPI_NONE free.
    fx.model
        .del_page_from_free_list_accounted(
            0x38,
            0,
            2,
            MIGRATE_MOVABLE,
        )
        .expect("unhook");
    fx.model.free_pages_ok(0x38, 2, FPI_NONE).expect("FPI_NONE free");
    let mut o2 = Vec::new();
    fx.model
        .walk_free_list(0, 2, MIGRATE_MOVABLE as usize, |p| {
            o2.push(p);
            Ok(())
        })
        .unwrap();
    assert_eq!(o2, vec![0x108, 0x38], "TAIL insert (merge likely)");
}

/// Merge-UNLIKELY geometry: o3@0, o2@8 (memory [0,0xC)) + o3@0x20,
/// o2@0x28 (memory [0x20,0x2C)) — the o3 list [0, 0x20]. Freeing 0
/// with FPI_NONE: the parent [0,8)'s order-4 buddy [16,32) is NOT
/// free → head insert → the list stays [0, 0x20].
#[test]
fn fpi_none_merge_unlikely_head() {
    let memory = mem(&[(0, 0xC * 4096), (0x20 * 4096, 0xC * 4096)]);
    let reserved = RegionList::new();
    let mut fx = boot(&memory, &reserved);
    fx.model
        .memblock_free_all(&memory, &reserved, fx.max_low)
        .expect("free_all");

    let read_o3 = |m: &BuddyObjModel| -> Vec<u64> {
        let mut v = Vec::new();
        m.walk_free_list(0, 3, MIGRATE_MOVABLE as usize, |p| {
            v.push(p);
            Ok(())
        })
        .unwrap();
        v
    };
    assert_eq!(read_o3(&fx.model), vec![0, 0x20], "the o3 geometry is pinned");

    // Unhook 0 (the rmqueue-leg), then the FPI_NONE free.
    fx.model
        .del_page_from_free_list_accounted(0, 0, 3, MIGRATE_MOVABLE)
        .expect("unhook");
    fx.model.free_pages_ok(0, 3, FPI_NONE).expect("FPI_NONE free");
    assert_eq!(read_o3(&fx.model), vec![0, 0x20], "HEAD insert (merge unlikely)");
    assert!(fx.model.memmap.page(0).unwrap().is_buddy());
    assert_eq!(fx.model.nr_free_pages(), 0x18);
}

// ---------------------------------------------------------------------------
// 6. The hole pages + the reserved marking on real objects.
// ---------------------------------------------------------------------------

#[test]
fn hole_and_reserved_page_states() {
    let memory = mem(&[(0, 16 << 20), (48 << 20, 16 << 20)]);
    let reserved = mem(&[(0, 512 * 1024)]);
    let mut fx = boot(&memory, &reserved);
    // BEFORE free_all: the kernel pages are reserved with refcount 1.
    let k = fx.model.memmap.page(0x40).unwrap();
    assert!(k.is_reserved());
    assert_eq!(k.ref_count(), 1);
    assert_eq!(k.zonenum(), 0); // DMA
    // The hole [0x1000, 0xC000): valid (same 128M section) ->
    // __init_single_page + __SetPageReserved, NOT on any list.
    let h = fx.model.memmap.page(0x2000).unwrap();
    assert!(h.is_reserved());
    assert_eq!(h.ref_count(), 1);
    assert_eq!(h.zonenum(), 1); // DMA32 (the zone at the hole's discovery)
    assert!(!h.is_buddy());
    // The reserved region inside the second block stays reserved.
    let f = fx
        .model
        .memblock_free_all(&memory, &reserved, fx.max_low)
        .expect("free_all");
    // free = (16M-512K)/4K + 16M/4K = 3968 + 4096 = 8064.
    assert_eq!(f, 8064);
    assert!(fx.model.memmap.page(0x40).unwrap().is_reserved()); // kernel
    assert!(!fx.model.memmap.page(0x180).unwrap().is_reserved()); // freed
    assert!(fx.model.memmap.page(0x2000).unwrap().is_reserved()); // hole
}

// ---------------------------------------------------------------------------
// 7. The fail-loud guards.
// ---------------------------------------------------------------------------

#[test]
fn corrupt_list_detected() {
    let memory = mem(&[(0, 16 << 20)]);
    let reserved = RegionList::new();
    let mut fx = boot(&memory, &reserved);
    fx.model
        .memblock_free_all(&memory, &reserved, fx.max_low)
        .expect("free_all");
    // Poison the o10 head's next with a foreign address.
    fx.model.zones[0].free_area[10].free_list[1].next = 0xDEAD_0000;
    let r = fx
        .model
        .walk_free_list(0, 10, MIGRATE_MOVABLE as usize, |_| Ok(()));
    assert!(matches!(r, Err(BuddyObjError::CorruptList { .. })));
}

#[test]
fn buddy_set_collision_on_live_state() {
    // A reserved page carrying a foreign page_type must refuse the
    // buddy type (the VM_BUG collider stays live through the model).
    let mut p = PageObj::default();
    p.page_type = 0xf4 << 24; // PGTY_hugetlb
    assert_eq!(
        p.set_buddy(),
        Err(buddy::ObjError::SetBuddyCollision)
    );
}

// ---------------------------------------------------------------------------
// F.3d: free_reserved_pages — the boot-reserved release leg (the F.1
// initrd release's object-world semantics, page_alloc.c:6543-6560).
// ---------------------------------------------------------------------------

#[test]
fn free_reserved_pages_state_and_folds() {
    let memory = mem(&[(0, 16 << 20)]);
    // An image-sized head reservation + an initrd-flavored 3-page
    // reservation at the 8 MiB mark (pfns 2048..=2050).
    let reserved = mem(&[(0, 64 << 10), (8 << 20, 3 << 12)]);
    let mut f = boot(&memory, &reserved);
    // The marking walk left them PG_reserved; the counters are the
    // memblock_free_all fold — run it for the baseline.
    let freed = f
        .model
        .memblock_free_all(&memory, &reserved, f.max_low)
        .expect("free all");
    assert_eq!(freed, f.model.totalram_pages(), "totalram fold");
    let ram0 = f.model.totalram_pages();
    for pfn in [2048u64, 2049, 2050] {
        assert!(f.model.memmap.page(pfn).unwrap().is_reserved());
    }
    let z = f.model.memmap.page(2048).unwrap().zonenum() as usize;
    let man0 = f.model.zones[z].managed_pages;
    // The release legs (per-page): state transitions + the folds.
    f.model.free_reserved_pages(2048, 0).expect("release 0");
    f.model.free_reserved_pages(2049, 0).expect("release 1");
    let p = f.model.memmap.page(2048).unwrap();
    assert!(!p.is_reserved(), "ClearPageReserved");
    assert_eq!(p.ref_count(), 0, "set_page_count(0)");
    assert_eq!(f.model.totalram_pages(), ram0 + 2, "totalram fold");
    assert_eq!(f.model.zones[z].managed_pages, man0 + 2, "managed");
    // The double release fails loud (VM_WARN_ON_ONCE(!PageReserved)).
    assert_eq!(
        f.model.free_reserved_pages(2048, 0),
        Err(BuddyObjError::Page(buddy::ObjError::NotReserved {
            pfn: 2048
        }))
    );
    // The geometry legs: misaligned order (VM_WARN_ON_ONCE
    // !IS_ALIGNED) and order > MAX_PAGE_ORDER.
    assert_eq!(
        f.model.free_reserved_pages(2049, 1),
        Err(BuddyObjError::MisalignedFree { pfn: 2049, order: 1 })
    );
    assert_eq!(
        f.model.free_reserved_pages(0, 11),
        Err(BuddyObjError::OrderRange { order: 11 })
    );
    // The order-1 leg over the aligned still-reserved pair… there is
    // none left (the 3-page extent is 2 released + 1 single); an
    // order-1 over 2050 (single reserved) hits the NotReserved leg
    // on the SECOND page (the per-page walk).
    assert_eq!(
        f.model.free_reserved_pages(2050, 1),
        Err(BuddyObjError::Page(buddy::ObjError::NotReserved {
            pfn: 2051
        }))
    );
    // The failed legs moved NOTHING — the fold AND the page state are
    // untouched (the validate-then-mutate atomicity above).
    assert!(f.model.memmap.page(2050).unwrap().is_reserved());
    assert_eq!(f.model.totalram_pages(), ram0 + 2);
    assert_eq!(f.model.zones[z].managed_pages, man0 + 2);
}
