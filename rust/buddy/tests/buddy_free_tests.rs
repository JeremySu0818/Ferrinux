// SPDX-License-Identifier: GPL-2.0-only
//! M-B.11b buddy boot-free-path unit pins — the HAND DERIVATIONS from
//! tools/oracle/buddy-free/scenarios.txt (the derivations are pinned
//! there FIRST; the C oracle dump is the authority — the M-B.9c/M-B.10c
//! precedent: the oracle cross-check catches first-pass arithmetic
//! slips; the B4/B8 derivation corrections of 2026-12-17 are the
//! recorded instance).
//!
//! These pins fix the model's observable state (counts / managed /
//! total / mobility gate + the list contents in LIST ORDER) per
//! scenario WITHOUT the oracle binary — the dump differential
//! (buddy_free_oracle_dump.rs) is the byte-exact authority; these are
//! the independent semantic pins.
//!
//! List-order contract (frozen): the boot free path inserts TAIL
//! (`__free_pages_ok` FPI_TO_TAIL — page_alloc.c:1615 → `__free_one_page`
//! :1029-1030 → `__add_to_free_list` :818-819 list_add_tail), so the
//! list order (head first) = chronological insertion order; a merge
//! removes the buddy positionally (`__del_page_from_free_list`
//! :857-877 — list_del) from the list it was INSERTED on (the sink's
//! `deleted` event carries the insertion-time mt).

use buddy::{
    zone_spans, BuddyFreeInput, BuddyFreeModel, ListSink, ZoneSpans,
    MIGRATE_MOVABLE, MIGRATE_TYPES, MIGRATE_UNMOVABLE, MAX_NR_ZONES,
    NR_PAGE_ORDERS, ZONE_DMA, ZONE_DMA32, ZONE_NORMAL,
};
use memblock::RegionList;

// ---------------------------------------------------------------------------
// The tracking sink (the dump's list-order reconstruction).
// ---------------------------------------------------------------------------

struct ListLog {
    /// Per-(zone, order, mt) list, LIST ORDER (head first).
    lists: Vec<Vec<u64>>,
}

fn list_idx(zone: usize, order: u32, mt: u8) -> usize {
    (zone * NR_PAGE_ORDERS + order as usize) * MIGRATE_TYPES + mt as usize
}

impl ListLog {
    fn new() -> Self {
        ListLog {
            lists: vec![Vec::new(); MAX_NR_ZONES * NR_PAGE_ORDERS * MIGRATE_TYPES],
        }
    }
    /// The list at (zone, order, mt) — LIST ORDER (head first).
    fn list(&self, zone: usize, order: u32, mt: u8) -> &[u64] {
        &self.lists[list_idx(zone, order, mt)]
    }
}

impl ListSink for ListLog {
    fn inserted(&mut self, zone: usize, order: u32, mt: u8, pfn: u64) {
        // __add_to_free_list(tail = true) — list_add_tail (:818-819).
        self.lists[list_idx(zone, order, mt)].push(pfn);
    }
    fn deleted(&mut self, zone: usize, order: u32, mt: u8, pfn: u64) {
        // __del_page_from_free_list (:857-877) — list_del: position-
        // agnostic removal from the list the buddy was INSERTED on.
        let v = &mut self.lists[list_idx(zone, order, mt)];
        let pos = v
            .iter()
            .position(|&x| x == pfn)
            .unwrap_or_else(|| panic!("deleted {pfn:#x} not in its list"));
        v.remove(pos);
    }
}

// ---------------------------------------------------------------------------
// The scenario runner.
// ---------------------------------------------------------------------------

struct Scen<'a> {
    memory: &'a [(u64, u64)],
    reserved: &'a [(u64, u64)],
    /// The L line: None → max_low_pfn = max_pfn (the x86-64 HIGHMEM-
    /// unset relationship — setup.c:1072 + init.c:799-803).
    max_low: Option<u64>,
}

fn build_lists(sc: &Scen) -> (RegionList, RegionList) {
    let mut memory = RegionList::new();
    for &(base, size) in sc.memory {
        memory.add(base, size).expect("corpus R add");
    }
    let mut reserved = RegionList::new();
    for &(base, size) in sc.reserved {
        reserved.add(base, size).expect("corpus B add");
    }
    (memory, reserved)
}

/// max_pfn = the max PFN_DOWN(R end) over the memory regions (the
/// oracle harness derivation — setup.c:1046 e820__end_of_ram_pfn
/// relationship; the corpus's last RAM end is the last R end).
fn max_pfn_of(sc: &Scen) -> u64 {
    let mut max_pfn = 0u64;
    for &(base, size) in sc.memory {
        let end = memblock::pfn_down(base.wrapping_add(size));
        if end > max_pfn {
            max_pfn = end;
        }
    }
    max_pfn
}

struct RunOut {
    total_freed: u64,
    mobility_disabled: bool,
    counts: [[[u64; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
    managed: [u64; MAX_NR_ZONES],
    zones: ZoneSpans,
    log: ListLog,
}

fn run(sc: &Scen) -> RunOut {
    let (memory, reserved) = build_lists(sc);
    let max_pfn = max_pfn_of(sc);
    let max_low = sc.max_low.unwrap_or(max_pfn);
    let zones = zone_spans(&memory, max_low);
    let input = BuddyFreeInput {
        memory: &memory,
        reserved: &reserved,
        max_low_pfn: max_low,
        zones: &zones,
    };
    let mut model = BuddyFreeModel::new();
    let mut log = ListLog::new();
    let result = model
        .run(&input, &mut log)
        .unwrap_or_else(|e| panic!("model fail-loud: {e:?}"));
    RunOut {
        total_freed: result.total_freed,
        mobility_disabled: result.mobility_disabled,
        counts: result.counts,
        managed: result.managed,
        zones,
        log,
    }
}

fn count(out: &RunOut, zone: usize, order: u32, mt: u8) -> u64 {
    out.counts[zone][order as usize][mt as usize]
}

// ---------------------------------------------------------------------------
// B1: tiny 256 pages @1MB — ONE order-8 chunk, NO merge.
// ---------------------------------------------------------------------------

#[test]
fn b1_tiny_256_single_o8_chunk() {
    let memory = [(0x100000u64, 0x100000u64)];
    let out = run(&Scen {
        memory: &memory,
        reserved: &[],
        max_low: None,
    });

    // The zone spans: DMA [0x100, 0x200) (spanned 0x100); DMA32/Normal
    // empty (the span loop collapses below the DRAM start / at the
    // limit).
    assert_eq!(out.zones.zone_spanned[ZONE_DMA], 0x100);
    assert_eq!(out.zones.zone_start[ZONE_DMA], 0x100);
    assert_eq!(out.zones.zone_spanned[ZONE_DMA32], 0);
    assert_eq!(out.zones.zone_spanned[ZONE_NORMAL], 0);

    // ONE o8 UNMOVABLE chunk @0x100 (the pageblock [0, 0x200) start 0
    // is NOT in the DMA walk [0x100, 0x200) → initial 0 = UNMOVABLE;
    // the buddy 0x0 is the pfn-0 HOLE — Reserved, never PageBuddy).
    assert_eq!(count(&out, ZONE_DMA, 8, MIGRATE_UNMOVABLE), 1);
    assert_eq!(out.log.list(ZONE_DMA, 8, MIGRATE_UNMOVABLE), &[0x100]);
    // No other list is touched.
    for z in 0..MAX_NR_ZONES {
        for o in 0..NR_PAGE_ORDERS {
            for mt in 0..MIGRATE_TYPES {
                if !(z == ZONE_DMA && o == 8 && mt as u8 == MIGRATE_UNMOVABLE) {
                    assert!(
                        out.counts[z][o][mt] == 0,
                        "B1: stray list ({z},{o},{mt})"
                    );
                }
            }
        }
    }

    assert_eq!(out.total_freed, 256);
    assert_eq!(out.managed[ZONE_DMA], 256);
    // vm_total = 256 < 2048 → the gate TRUE (INERT for the free path —
    // recorded; change_pageblock_range never fires).
    assert!(out.mobility_disabled);
}

// ---------------------------------------------------------------------------
// B2: 2048 pages @16MB — TWO order-10 chunks → split cap 9 → merge to
// TWO order-10 blocks (MOVABLE).
// ---------------------------------------------------------------------------

#[test]
fn b2_2048_at_16m_two_o10_movable() {
    let memory = [(0x1000000u64, 0x800000u64)];
    let out = run(&Scen {
        memory: &memory,
        reserved: &[],
        max_low: None,
    });

    assert_eq!(out.zones.zone_spanned[ZONE_DMA], 0);
    assert_eq!(out.zones.zone_start[ZONE_DMA32], 0x1000);
    assert_eq!(out.zones.zone_spanned[ZONE_DMA32], 0x800);

    // TWO o10 MOVABLE blocks @0x1000/@0x1400 (the o10 chunks split to
    // two o9 pieces each; the pieces merge back — the pageblock mt is
    // MOVABLE: the walk [0x1000, 0x1800) covers the aligned 0x1000/
    // 0x1200/0x1400/0x1600).
    assert_eq!(count(&out, ZONE_DMA32, 10, MIGRATE_MOVABLE), 2);
    assert_eq!(
        out.log.list(ZONE_DMA32, 10, MIGRATE_MOVABLE),
        &[0x1000, 0x1400]
    );

    assert_eq!(out.total_freed, 2048);
    assert_eq!(out.managed[ZONE_DMA32], 2048);
    // vm_total = 2048; 2048 < 2048 FALSE → the gate FALSE.
    assert!(!out.mobility_disabled);
}

// ---------------------------------------------------------------------------
// B3: reserved hole blocks the merges.
// ---------------------------------------------------------------------------

#[test]
fn b3_reserved_hole_blocks_merges() {
    let memory = [(0x1000000u64, 0x800000u64)];
    let reserved = [(0x1400000u64, 0x200000u64)];
    let out = run(&Scen {
        memory: &memory,
        reserved: &reserved,
        max_low: None,
    });

    // Range 1 [0x1000, 0x1400): o10 chunk → pieces → merge → o10 M
    // @0x1000. Range 2 [0x1600, 0x1800): ONE o9 chunk; the buddy 0x1400
    // is RESERVED (initialized, not buddy) → NO merge → o9 M @0x1600.
    assert_eq!(count(&out, ZONE_DMA32, 10, MIGRATE_MOVABLE), 1);
    assert_eq!(out.log.list(ZONE_DMA32, 10, MIGRATE_MOVABLE), &[0x1000]);
    assert_eq!(count(&out, ZONE_DMA32, 9, MIGRATE_MOVABLE), 1);
    assert_eq!(out.log.list(ZONE_DMA32, 9, MIGRATE_MOVABLE), &[0x1600]);

    assert_eq!(out.total_freed, 1536); // 1024 + 512 — the hole is NOT freed
    // managed = the FREE path's restore total (the reserved pages are
    // never freed — reset_all_zones_managed_pages zeroed them and only
    // the free walk restores).
    assert_eq!(out.managed[ZONE_DMA32], 1536);
    // vm_total = Σ present = 2048 (the reserved is still MEMORY —
    // present counts it) → the gate FALSE.
    assert!(!out.mobility_disabled);
    assert_eq!(out.zones.zone_present[ZONE_DMA32], 2048);
}

// ---------------------------------------------------------------------------
// B4: max_low clamp (the HIGHMEM-unset LIVE branch) + the tail.
// ---------------------------------------------------------------------------

#[test]
fn b4_max_low_clamp() {
    let memory = [(0x1000000u64, 0x1000000u64)]; // pfn [0x1000, 0x2000)
    let out = run(&Scen {
        memory: &memory,
        reserved: &[],
        max_low: Some(0x1800), // < max_pfn 0x2000
    });

    // The clamp: the free walk ends at 0x1800 → the pages ≥ 0x1800 are
    // NOT freed. Same lists as B2 (the clamped range = [0x1000, 0x1800)).
    assert_eq!(count(&out, ZONE_DMA32, 10, MIGRATE_MOVABLE), 2);
    assert_eq!(
        out.log.list(ZONE_DMA32, 10, MIGRATE_MOVABLE),
        &[0x1000, 0x1400]
    );

    assert_eq!(out.total_freed, 2048); // NOT 3072 — the clamp bites
    assert_eq!(out.managed[ZONE_DMA32], 2048);
    assert!(!out.mobility_disabled);
    // The zone model: DMA32 [0x1000, 0x1800); Normal empty (the span
    // loop: end = max(max_low, start) → span 0).
    assert_eq!(out.zones.zone_spanned[ZONE_DMA32], 0x800);
    assert_eq!(out.zones.zone_spanned[ZONE_NORMAL], 0);
}

// ---------------------------------------------------------------------------
// B5: unaligned start pfn 1 — the order-0 cascade + the pfn-0 hole read
// + the pfn-0x21 tail read; NO merges.
// ---------------------------------------------------------------------------

#[test]
fn b5_unaligned_start_cascade() {
    let memory = [(0x1000u64, 0x20000u64)]; // pfn [1, 0x21) — 32 pages
    let out = run(&Scen {
        memory: &memory,
        reserved: &[],
        max_low: None,
    });

    assert_eq!(out.zones.zone_start[ZONE_DMA], 1);
    assert_eq!(out.zones.zone_spanned[ZONE_DMA], 0x20);

    // SIX chunks (o0@1, o1@2, o2@4, o3@8, o4@0x10, o0@0x20); every
    // buddy points at the pfn-0 hole or the 0x21 tail → NO merges.
    assert_eq!(out.log.list(ZONE_DMA, 0, MIGRATE_UNMOVABLE), &[0x1, 0x20]);
    assert_eq!(out.log.list(ZONE_DMA, 1, MIGRATE_UNMOVABLE), &[0x2]);
    assert_eq!(out.log.list(ZONE_DMA, 2, MIGRATE_UNMOVABLE), &[0x4]);
    assert_eq!(out.log.list(ZONE_DMA, 3, MIGRATE_UNMOVABLE), &[0x8]);
    assert_eq!(out.log.list(ZONE_DMA, 4, MIGRATE_UNMOVABLE), &[0x10]);

    assert_eq!(out.total_freed, 32);
    assert_eq!(out.managed[ZONE_DMA], 32);
    assert!(out.mobility_disabled); // 32 < 2048
    // The pageblock [0, 0x200): no aligned pfn in the walk [1, 0x21) →
    // initial UNMOVABLE (the U-line figure — the dump test pins it).
}

// ---------------------------------------------------------------------------
// B6: the DMA/DMA32 split (boundary 0x1000) — per-zone lists, the
// boundary never crossed.
// ---------------------------------------------------------------------------

#[test]
fn b6_dma_dma32_split() {
    let memory = [(0x100000u64, 0x1300000u64)]; // pfn [0x100, 0x1400)
    let out = run(&Scen {
        memory: &memory,
        reserved: &[],
        max_low: None,
    });

    assert_eq!(out.zones.zone_start[ZONE_DMA], 0x100);
    assert_eq!(out.zones.zone_spanned[ZONE_DMA], 0xf00);
    assert_eq!(out.zones.zone_start[ZONE_DMA32], 0x1000);
    assert_eq!(out.zones.zone_spanned[ZONE_DMA32], 0x400);

    // DMA: o8 U @0x100 (the pageblock [0,0x200) start 0 not walked);
    // o9 M @0x200; o10 M @0x400/@0x800/@0xc00 (the chunk [0xc00,
    // 0x1000) is entirely DMA — the merge loop ends at o10).
    assert_eq!(out.log.list(ZONE_DMA, 8, MIGRATE_UNMOVABLE), &[0x100]);
    assert_eq!(out.log.list(ZONE_DMA, 9, MIGRATE_MOVABLE), &[0x200]);
    assert_eq!(
        out.log.list(ZONE_DMA, 10, MIGRATE_MOVABLE),
        &[0x400, 0x800, 0xc00]
    );
    // DMA32: o10 M @0x1000.
    assert_eq!(out.log.list(ZONE_DMA32, 10, MIGRATE_MOVABLE), &[0x1000]);

    assert_eq!(out.total_freed, 4864);
    assert_eq!(out.managed[ZONE_DMA], 3840);
    assert_eq!(out.managed[ZONE_DMA32], 1024);
    assert!(!out.mobility_disabled); // 4864 ≥ 2048
}

// ---------------------------------------------------------------------------
// B7: reserved hole AT the zone boundary — the merges stay zone-pure.
// ---------------------------------------------------------------------------

#[test]
fn b7_boundary_reserved() {
    let memory = [(0x100000u64, 0x1300000u64)];
    let reserved = [(0xe00000u64, 0x200000u64)]; // pfn [0xe00, 0x1000)
    let out = run(&Scen {
        memory: &memory,
        reserved: &reserved,
        max_low: None,
    });

    // Range 1 [0x100, 0xe00): o8 U @0x100; o9 M @0x200; o10 M
    // @0x400/@0x800; o9 M @0xc00 (the buddy 0xe00 is RESERVED — the
    // walk covers it (all memory) but it is never PageBuddy → NO merge).
    assert_eq!(out.log.list(ZONE_DMA, 8, MIGRATE_UNMOVABLE), &[0x100]);
    assert_eq!(
        out.log.list(ZONE_DMA, 9, MIGRATE_MOVABLE),
        &[0x200, 0xc00]
    );
    assert_eq!(out.log.list(ZONE_DMA, 10, MIGRATE_MOVABLE), &[0x400, 0x800]);
    // Range 2 [0x1000, 0x1400) (DMA32): o10 M @0x1000.
    assert_eq!(out.log.list(ZONE_DMA32, 10, MIGRATE_MOVABLE), &[0x1000]);

    assert_eq!(out.total_freed, 4352); // 3328 + 1024
    assert_eq!(out.managed[ZONE_DMA], 3328);
    assert_eq!(out.managed[ZONE_DMA32], 1024);
    assert!(!out.mobility_disabled);
    // The reserved pageblocks are still MOVABLE (the walk covers ALL
    // memory incl. the reserved sub-range).
    assert_eq!(out.zones.zone_present[ZONE_DMA], 3840);
}

// ---------------------------------------------------------------------------
// B8: the order ≥ 9 merge-guard region + the mt map — a hole pageblock
// between two memory ranges; the threshold edge (vm_total == 2048 →
// the gate FALSE, the STRICT <).
// ---------------------------------------------------------------------------

#[test]
fn b8_mt_guard_threshold_edge() {
    let memory = [
        (0x1000000u64, 0x400000u64), // pfn [0x1000, 0x1400)
        (0x1600000u64, 0x400000u64), // pfn [0x1600, 0x1a00)
    ];
    let out = run(&Scen {
        memory: &memory,
        reserved: &[],
        max_low: None,
    });

    assert_eq!(out.zones.zone_start[ZONE_DMA32], 0x1000);
    assert_eq!(out.zones.zone_spanned[ZONE_DMA32], 0xa00);

    // Range 1: o10 chunk → pieces 0x1000/0x1200 → merge → o10 M
    // @0x1000 (the order ≥ 9 guard RUNS — both mt M mergeable — and
    // never blocks; the merge loop ends at order 10 — the hole at
    // 0x1400 is never read). Range 2: TWO o9 chunks (0x1600/0x1800 —
    // the buddies 0x1400 HOLE / 0x1a00 TAIL are Reserved) → no merges.
    assert_eq!(
        out.log.list(ZONE_DMA32, 9, MIGRATE_MOVABLE),
        &[0x1600, 0x1800]
    );
    assert_eq!(out.log.list(ZONE_DMA32, 10, MIGRATE_MOVABLE), &[0x1000]);

    assert_eq!(out.total_freed, 2048);
    assert_eq!(out.managed[ZONE_DMA32], 2048);
    // The threshold edge: vm_total = 2048; 2048 < 2048 FALSE.
    assert!(!out.mobility_disabled);
}
