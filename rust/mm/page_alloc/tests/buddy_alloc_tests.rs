// SPDX-License-Identifier: GPL-2.0-only
//! M-B.11c-b piece (1) unit pins — the allocation core's
//! smallest-fit/expand (design §3.10 D21/D22 + the M-B.11c-a
//! refinement). The HAND DERIVATIONS (the frozen cites:
//! __rmqueue_smallest page_alloc.c:1921-1944; expand :1734-1760;
//! page_del_and_expand :1762-1771; get_page_from_free_area :886-891).
//!
//! These pin the model on hand-built synthetic list states (the D22
//! synthetic-list family's seeds). The oracle cross-check (M-B.11c-c)
//! is the authority for the claim/steal fidelity; these are the
//! independent semantic pins (the M-B.11b buddy_free_tests precedent).
//!
//! The list-order contract: push_tail appends to the TAIL (the boot
//! free insert — list order = chronological); the HEAD (index 0) is the
//! get_page_from_free_area end; expand adds the upper halves to the
//! HEADS (list_add — page_alloc.c:1754/820).

use buddy::{
    AllocContext, AllocError, RmqueueMode, ALLOC_NOFRAGMENT, MAX_NR_ZONES, MIGRATE_MOVABLE,
    MIGRATE_RECLAIMABLE, MIGRATE_TYPES, MIGRATE_UNMOVABLE, NR_PAGE_ORDERS, PAGEBLOCK_MAP_CAP,
    PAGE_ALLOC_COSTLY_ORDER, ZONE_DMA, ZONE_DMA32, ZONE_MOVABLE, ZONE_NORMAL,
};

/// The host-test instantiation (the M-B.11d-d const-generic CAP —
/// 64 = the M-B.11c footprint; the payload runs
/// `BuddyAllocModel<ALLOC_LIST_CAP>` (1024 — the boot-matrix bound).
/// Capacity does not affect behavior below the bound — the corpus
/// states are ≪ 64; the 1.4 MB CAP-1024 model would overflow the
/// 2 MiB libtest thread stack).
const TEST_CAP: usize = 64;
type BuddyAllocModel = buddy::BuddyAllocModel<TEST_CAP>;

const Z: usize = ZONE_DMA32;
const MT_M: usize = MIGRATE_MOVABLE as usize;
const MT_U: usize = MIGRATE_UNMOVABLE as usize;
const MT_R: usize = MIGRATE_RECLAIMABLE as usize;

// ---------------------------------------------------------------------------
// 1. The o2 → o0 expand cascade (the canonical split).
// ---------------------------------------------------------------------------

#[test]
fn expand_o2_to_o0() {
    let mut m = BuddyAllocModel::new();
    // ONE o2 block @16 (pages 16..19).
    m.push_tail(Z, 2, MT_M, 16).unwrap();

    // Alloc o0 → the smallest-fit takes the o2 head (16), expands it
    // down to o0: expand(16, low=0, high=2) adds 18 (o1) + 17 (o0) to
    // the HEADS. The allocated page = 16 (the LOW half).
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(16));

    // The expand results: o1 = [18], o0 = [17] (each a single block).
    assert_eq!(m.list(Z, 1, MT_M), &[18]);
    assert_eq!(m.list(Z, 0, MT_M), &[17]);
    assert_eq!(m.len(Z, 2, MT_M), 0, "the o2 block was consumed");
}

// ---------------------------------------------------------------------------
// 2. The exact-order alloc (no split — expand's loop is empty).
// ---------------------------------------------------------------------------

#[test]
fn exact_order_no_split() {
    let mut m = BuddyAllocModel::new();
    m.push_tail(Z, 2, MT_M, 48).unwrap();

    // Alloc o2 → expand(48, 2, 2): the loop (h > low) never runs →
    // nr_added = 0; the block is returned whole.
    let page = m.rmqueue_smallest(Z, 2, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(48));
    assert_eq!(m.len(Z, 2, MT_M), 0);
    // Nothing added to the lower lists.
    assert_eq!(m.len(Z, 1, MT_M), 0);
    assert_eq!(m.len(Z, 0, MT_M), 0);
}

// ---------------------------------------------------------------------------
// 3. The smallest-fit picks the SMALLEST sufficient order (scan up).
// ---------------------------------------------------------------------------

#[test]
fn smallest_fit_picks_smallest() {
    let mut m = BuddyAllocModel::new();
    // o0 block @32 AND o2 block @48.
    m.push_tail(Z, 0, MT_M, 32).unwrap();
    m.push_tail(Z, 2, MT_M, 48).unwrap();

    // Alloc o0 → the scan starts at order 0: the o0 list is
    // non-empty → take 32 (exact, no expand). The o2 block @48 stays.
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(32));
    assert_eq!(m.len(Z, 0, MT_M), 0);
    assert_eq!(m.list(Z, 2, MT_M), &[48], "the o2 block untouched");
}

#[test]
fn smallest_fit_skips_empty_orders() {
    let mut m = BuddyAllocModel::new();
    // o0/o1 EMPTY; o2 block @48 only.
    m.push_tail(Z, 2, MT_M, 48).unwrap();

    // Alloc o0 → the scan skips o0/o1 (empty), takes o2 @48, expands
    // down: expand(48, 0, 2) adds 50 (o1) + 49 (o0). Allocated = 48.
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(48));
    assert_eq!(m.list(Z, 1, MT_M), &[50]);
    assert_eq!(m.list(Z, 0, MT_M), &[49]);
}

// ---------------------------------------------------------------------------
// 4. The o1 → o0 split.
// ---------------------------------------------------------------------------

#[test]
fn expand_o1_to_o0() {
    let mut m = BuddyAllocModel::new();
    m.push_tail(Z, 1, MT_M, 64).unwrap();

    // Alloc o0 → takes o1 @64, expand(64, 0, 1) adds 65 (o0).
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(64));
    assert_eq!(m.list(Z, 0, MT_M), &[65]);
    assert_eq!(m.len(Z, 1, MT_M), 0);
}

// ---------------------------------------------------------------------------
// 5. The list order (head-first; push_tail chronological; the HEAD is
// the alloc end).
// ---------------------------------------------------------------------------

#[test]
fn list_order_head_first() {
    let mut m = BuddyAllocModel::new();
    m.push_tail(Z, 0, MT_M, 100).unwrap();
    m.push_tail(Z, 0, MT_M, 101).unwrap();
    m.push_tail(Z, 0, MT_M, 102).unwrap();
    // LIST ORDER = chronological (push_tail): [100, 101, 102], head 100.
    assert_eq!(m.list(Z, 0, MT_M), &[100, 101, 102]);

    // Alloc o0 → the HEAD (100). The remainder keeps its order.
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(100));
    assert_eq!(m.list(Z, 0, MT_M), &[101, 102]);

    // Alloc o0 again → 101.
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(101));
    assert_eq!(m.list(Z, 0, MT_M), &[102]);
}

// ---------------------------------------------------------------------------
// 6. The o10 → o0 full cascade (the boot free path's shape: the o10
// blocks dominate; an o0 request splits one all the way down).
// ---------------------------------------------------------------------------

#[test]
fn expand_o10_to_o0_full_cascade() {
    let mut m = BuddyAllocModel::new();
    // ONE o10 block @4096 (pages 4096..5119 = 1024 pages).
    m.push_tail(Z, 10, MT_M, 4096).unwrap();

    // Alloc o0 → expand(4096, 0, 10) adds the halves at orders
    // 9..0: 4608 (o9), 4352 (o8), 4224 (o7), 4160 (o6), 4128 (o5),
    // 4112 (o4), 4104 (o3), 4100 (o2), 4098 (o1), 4097 (o0).
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(4096));

    assert_eq!(m.list(Z, 9, MT_M), &[4608]);
    assert_eq!(m.list(Z, 8, MT_M), &[4352]);
    assert_eq!(m.list(Z, 7, MT_M), &[4224]);
    assert_eq!(m.list(Z, 6, MT_M), &[4160]);
    assert_eq!(m.list(Z, 5, MT_M), &[4128]);
    assert_eq!(m.list(Z, 4, MT_M), &[4112]);
    assert_eq!(m.list(Z, 3, MT_M), &[4104]);
    assert_eq!(m.list(Z, 2, MT_M), &[4100]);
    assert_eq!(m.list(Z, 1, MT_M), &[4098]);
    assert_eq!(m.list(Z, 0, MT_M), &[4097]);

    // Conservation: 1 (alloc) + 512+256+128+64+32+16+8+4+2+1 (added)
    // = 1024 pages (the o10 block).
    let added: u64 = (0..=9).map(|o| 1u64 << o).sum();
    assert_eq!(1 + added, 1024);
}

// ---------------------------------------------------------------------------
// 7. Exhaustion → None (no list >= order has a block).
// ---------------------------------------------------------------------------

#[test]
fn exhaustion_returns_none() {
    let mut m = BuddyAllocModel::new();
    // Only an o2 block; an o3 request scans o3..o10 (all empty) → None.
    m.push_tail(Z, 2, MT_M, 48).unwrap();
    let page = m.rmqueue_smallest(Z, 3, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, None);
    // The o2 block is untouched (the scan never reached it).
    assert_eq!(m.list(Z, 2, MT_M), &[48]);

    // A fully empty model → None for any order.
    let mut e = BuddyAllocModel::new();
    assert_eq!(e.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap(), None);
}

// ---------------------------------------------------------------------------
// 8. The migratetype isolation (the lists are per-mt; an alloc from
// one mt does not touch another).
// ---------------------------------------------------------------------------

#[test]
fn migratetype_isolation() {
    let mut m = BuddyAllocModel::new();
    m.push_tail(Z, 0, MT_M, 200).unwrap(); // MOVABLE o0
    m.push_tail(Z, 0, MT_U, 201).unwrap(); // UNMOVABLE o0

    // Alloc o0 MOVABLE → 200 (the MOVABLE list); UNMOVABLE untouched.
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(200));
    assert_eq!(m.list(Z, 0, MT_M), &[] as &[u64]);
    assert_eq!(m.list(Z, 0, MT_U), &[201]);

    // Alloc o0 MOVABLE again → the MOVABLE list is empty, no other mt
    // is scanned → None (the fallbacks/steal arrive with pieces 2-4).
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, None);
    assert_eq!(m.list(Z, 0, MT_U), &[201]);
}

// ---------------------------------------------------------------------------
// 9. The list-overflow guard (fail-loud — D16/D21).
// ---------------------------------------------------------------------------

#[test]
fn list_overflow_fails_loud() {
    let mut m = BuddyAllocModel::new();
    for i in 0..TEST_CAP {
        m.push_tail(Z, 0, MT_M, 1000 + i as u64).unwrap();
    }
    // The (CAP+1)-th push overflows → fail-loud.
    let r = m.push_tail(Z, 0, MT_M, 9999);
    assert_eq!(r, Err(AllocError::ListOverflow));
    assert_eq!(m.len(Z, 0, MT_M), TEST_CAP);
}

// ---------------------------------------------------------------------------
// 10. The expand upper-half HEAD insertion (a later expand's half goes
//     to the HEAD of the lower list — the list_add order).
// ---------------------------------------------------------------------------

#[test]
fn expand_adds_to_head() {
    let mut m = BuddyAllocModel::new();
    // Pre-existing o0 block @50 (the HEAD).
    m.push_tail(Z, 0, MT_M, 50).unwrap();
    // An o1 block @64 → alloc o0 splits it: expand adds 65 (o0) to the
    // HEAD → the o0 list becomes [65, 50] (65 at the head).
    m.push_tail(Z, 1, MT_M, 64).unwrap();
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    // The scan: o0 is non-empty (50) → it takes 50 FIRST (the smallest
    // fit), NOT 64. So this tests the head-take, not the expand-head.
    assert_eq!(page, Some(50));
    assert_eq!(m.list(Z, 0, MT_M), &[] as &[u64]);
    assert_eq!(m.list(Z, 1, MT_M), &[64]);

    // Now drain o0, then alloc o0 from the o1 block → 65 to the head.
    let mut m2 = BuddyAllocModel::new();
    m2.push_tail(Z, 0, MT_M, 50).unwrap();
    m2.push_tail(Z, 1, MT_M, 64).unwrap();
    // Alloc o0 → takes 50 (o0 head). o0 now empty.
    m2.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    // Alloc o0 again → o0 empty, o1 @64 → expand adds 65 (o0 head).
    let page = m2.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(64));
    // The o0 list = [65] (the expand's upper half, at the head of the
    // now-empty o0 list).
    assert_eq!(m2.list(Z, 0, MT_M), &[65]);
}

// ===========================================================================
// Piece (2) — the fallbacks / steal branches (__rmqueue_steal
// page_alloc.c:2454-2479; find_suitable_fallback :2292-2315 claimable=
// false; the fallbacks table :1953-1957).
// ===========================================================================

#[test]
fn steal_from_fallback_reclaimable() {
    let mut m = BuddyAllocModel::new();
    // o0 MOVABLE EMPTY; o0 RECLAIMABLE = [300].
    m.push_tail(Z, 0, MT_R, 300).unwrap();
    // Steal o0 MOVABLE: the MOVABLE list is empty; fallbacks[MOVABLE]
    // = {RECLAIMABLE, UNMOVABLE} — RECLAIMABLE (checked first) is
    // non-empty → FOUND → steal the RECLAIMABLE head 300.
    let page = m.rmqueue_steal(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(300));
    assert_eq!(m.len(Z, 0, MT_R), 0);
}

#[test]
fn steal_skips_empty_orders_and_expands() {
    let mut m = BuddyAllocModel::new();
    // o0 EMPTY; o1 RECLAIMABLE = [301].
    m.push_tail(Z, 1, MT_R, 301).unwrap();
    // Steal o0 MOVABLE: order 0 empty (nr_free 0) → continue; order 1
    // RECLAIMABLE → FOUND → steal 301, expand(301, 0, 1) adds 302 (o0)
    // to the FALLBACK mt's list (RECLAIMABLE — the block leaves its mt,
    // the split halves stay on it).
    let page = m.rmqueue_steal(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(301));
    assert_eq!(m.list(Z, 0, MT_R), &[302]);
    assert_eq!(m.len(Z, 1, MT_R), 0);
}

#[test]
fn steal_no_fallback_returns_none() {
    let mut m = BuddyAllocModel::new();
    // o0 MOVABLE = [400] (only the START mt; no fallback blocks).
    m.push_tail(Z, 0, MT_M, 400).unwrap();
    // Steal o0 MOVABLE: nr_free > 0 but fallbacks {RECLAIMABLE,
    // UNMOVABLE} both empty → EMPTY → continue; all higher orders empty
    // → None. (The start_mt's own block is NOT stolen by steal —
    // smallest-fit serves it; steal is for the FALLBACK types.)
    let page = m.rmqueue_steal(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, None);
    assert_eq!(m.list(Z, 0, MT_M), &[400]);
}

#[test]
fn steal_fallback_order_reclaimable_before_unmovable() {
    let mut m = BuddyAllocModel::new();
    // o0 RECLAIMABLE = [300], o0 UNMOVABLE = [301].
    m.push_tail(Z, 0, MT_R, 300).unwrap();
    m.push_tail(Z, 0, MT_U, 301).unwrap();
    // Steal o0 MOVABLE: fallbacks[MOVABLE] = {RECLAIMABLE, UNMOVABLE};
    // RECLAIMABLE checked FIRST → steal 300 (the fallback ORDER).
    let page = m.rmqueue_steal(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(300));
    assert_eq!(m.list(Z, 0, MT_U), &[301]); // UNMOVABLE untouched
}

#[test]
fn steal_unmovable_start_fallback_order() {
    let mut m = BuddyAllocModel::new();
    // o0 UNMOVABLE = [500], o0 RECLAIMABLE = [501].
    m.push_tail(Z, 0, MT_U, 500).unwrap();
    m.push_tail(Z, 0, MT_R, 501).unwrap();
    // Steal o0 UNMOVABLE: fallbacks[UNMOVABLE] = {RECLAIMABLE, MOVABLE};
    // RECLAIMABLE first → steal 501 (the start_mt UNMOVABLE untouched).
    let page = m.rmqueue_steal(Z, 0, MIGRATE_UNMOVABLE).unwrap();
    assert_eq!(page, Some(501));
    assert_eq!(m.list(Z, 0, MT_U), &[500]);
    assert_eq!(m.list(Z, 0, MT_R), &[] as &[u64]);
}

#[test]
fn steal_smallest_fallback_order_scan_up() {
    let mut m = BuddyAllocModel::new();
    // o0/o1 EMPTY; o2 UNMOVABLE = [600]. Steal o0 RECLAIMABLE:
    // fallbacks[RECLAIMABLE] = {UNMOVABLE, MOVABLE}; scan order 0 (empty)
    // → 1 (empty) → 2 UNMOVABLE → FOUND → steal 600, expand(600, 0, 2)
    // adds 602 (o1) + 601 (o0) to the UNMOVABLE lists.
    m.push_tail(Z, 2, MT_U, 600).unwrap();
    let page = m.rmqueue_steal(Z, 0, MIGRATE_RECLAIMABLE).unwrap();
    assert_eq!(page, Some(600));
    assert_eq!(m.list(Z, 1, MT_U), &[602]);
    assert_eq!(m.list(Z, 0, MT_U), &[601]);
    assert_eq!(m.len(Z, 2, MT_U), 0);
}

// ===========================================================================
// Piece (3a) — the pageblock migratetype map (get/set_pfnblock_
// migratetype page_alloc.c:441-454/:524-546; change_pageblock_range
// :918-927). The claim paths write the map; the bridge seeds it from
// the free-path model's map.
// ===========================================================================

#[test]
fn pageblock_mt_set_get_roundtrip() {
    let mut m = BuddyAllocModel::new();
    // Write MOVABLE at pageblock pfn 512 (0x200 — pageblock-aligned,
    // PAGEBLOCK_ORDER 9).
    m.set_pageblock_migratetype(512, MIGRATE_MOVABLE).unwrap();
    assert_eq!(m.get_pfnblock_migratetype(512), MIGRATE_MOVABLE);
    // The whole pageblock [512, 1024) reads the same mt.
    assert_eq!(m.get_pfnblock_migratetype(512 + 100), MIGRATE_MOVABLE);
    // Pageblock 0 (pfn 0) — never written → the initial 0 (UNMOVABLE).
    assert_eq!(m.get_pfnblock_migratetype(0), 0);
}

#[test]
fn set_pageblock_migratetype_mobility_force() {
    let mut m = BuddyAllocModel::new();
    m.set_mobility_disabled(true);
    // MOVABLE (1) < MIGRATE_PCPTYPES (3) → forced to UNMOVABLE (0)
    // (page_alloc.c:526-529).
    m.set_pageblock_migratetype(512, MIGRATE_MOVABLE).unwrap();
    assert_eq!(m.get_pfnblock_migratetype(512), MIGRATE_UNMOVABLE);
    // UNMOVABLE (0) is < PCPTYPES but forcing it is a no-op (stays 0).
    m.set_pageblock_migratetype(1024, MIGRATE_UNMOVABLE)
        .unwrap();
    assert_eq!(m.get_pfnblock_migratetype(1024), MIGRATE_UNMOVABLE);
    // mobility_disabled = false → MOVABLE written as-is.
    let mut m2 = BuddyAllocModel::new();
    m2.set_pageblock_migratetype(512, MIGRATE_MOVABLE).unwrap();
    assert_eq!(m2.get_pfnblock_migratetype(512), MIGRATE_MOVABLE);
}

#[test]
fn change_pageblock_range_multiple_blocks() {
    let mut m = BuddyAllocModel::new();
    // order 10 → 1 << (10 - 9) = 2 pageblocks starting at pfn 512.
    m.change_pageblock_range(512, 10, MIGRATE_RECLAIMABLE)
        .unwrap();
    assert_eq!(m.get_pfnblock_migratetype(512), MIGRATE_RECLAIMABLE);
    assert_eq!(m.get_pfnblock_migratetype(1024), MIGRATE_RECLAIMABLE);
    // pfn 0 (pageblock 0) untouched → 0.
    assert_eq!(m.get_pfnblock_migratetype(0), 0);

    // order 9 → 1 pageblock (pfn 2048); the next block untouched.
    let mut m2 = BuddyAllocModel::new();
    m2.change_pageblock_range(2048, 9, MIGRATE_MOVABLE).unwrap();
    assert_eq!(m2.get_pfnblock_migratetype(2048), MIGRATE_MOVABLE);
    assert_eq!(m2.get_pfnblock_migratetype(2048 + 512), 0);
}

#[test]
fn seed_pageblock_mt_no_force() {
    let mut m = BuddyAllocModel::new();
    m.set_mobility_disabled(true);
    // seed does NOT force — it copies the memmap-walk product (the
    // walk ran with the mobility flag 0; build_all_zonelists sets the
    // flag LATER without rewriting the map).
    m.seed_pageblock_mt(512, MIGRATE_MOVABLE).unwrap();
    assert_eq!(m.get_pfnblock_migratetype(512), MIGRATE_MOVABLE);
    // But set_pageblock_migratetype (the claim write) DOES force.
    m.set_pageblock_migratetype(1024, MIGRATE_MOVABLE).unwrap();
    assert_eq!(m.get_pfnblock_migratetype(1024), MIGRATE_UNMOVABLE);
}

#[test]
fn pageblock_mt_read_beyond_range_is_zero() {
    let mut m = BuddyAllocModel::new();
    m.set_pageblock_migratetype(512, MIGRATE_MOVABLE).unwrap(); // idx 1
                                                                // A pfn beyond the written range (pageblock_mt_count) reads the
                                                                // initial 0 (the unwritten-pageblock zero default — the C
                                                                // usemap's zero-page semantics).
    assert_eq!(m.get_pfnblock_migratetype(2560), 0);
    assert_eq!(m.get_pfnblock_migratetype(512), MIGRATE_MOVABLE);
}

// ===========================================================================
// Piece (3b) — the block-move machinery (__move_freepages_block
// page_alloc.c:1974-2005; move_to_free_list :833-855 list_move_tail).
// ===========================================================================

#[test]
fn move_freepages_block_single() {
    let mut m = BuddyAllocModel::new();
    // o0 UNMOVABLE block @100 (in pageblock [0, 512)).
    m.push_tail(Z, 0, MT_U, 100).unwrap();
    let moved = m.move_freepages_block(Z, 0, MT_U, MT_M).unwrap();
    assert_eq!(moved, 1); // 1 << 0
    assert_eq!(m.len(Z, 0, MT_U), 0);
    assert_eq!(m.list(Z, 0, MT_M), &[100]); // TAIL of MOVABLE o0
}

#[test]
fn move_freepages_block_multiple_pfn_order() {
    let mut m = BuddyAllocModel::new();
    // Pageblock [0, 512): UNMOVABLE blocks @300 (o0), @200 (o1 = pages
    // 200-201), @100 (o0) — pushed OUT of pfn order to exercise the
    // collect's pfn sort (the baseline's pfn-ascending walk).
    m.push_tail(Z, 0, MT_U, 300).unwrap();
    m.push_tail(Z, 1, MT_U, 200).unwrap();
    m.push_tail(Z, 0, MT_U, 100).unwrap();
    let moved = m.move_freepages_block(Z, 0, MT_U, MT_M).unwrap();
    // pages_moved = 1 (o0@100) + 2 (o1@200) + 1 (o0@300) = 4.
    assert_eq!(moved, 4);
    // The pfn-ascending walk appends to the TAILS in pfn order:
    // o0 → [100, 300], o1 → [200].
    assert_eq!(m.list(Z, 0, MT_M), &[100, 300]);
    assert_eq!(m.list(Z, 1, MT_M), &[200]);
    assert_eq!(m.len(Z, 0, MT_U), 0);
    assert_eq!(m.len(Z, 1, MT_U), 0);
}

#[test]
fn move_freepages_block_range_limited() {
    let mut m = BuddyAllocModel::new();
    // Pageblock [0, 512): UNMOVABLE o0 @100 (IN) and @600 (OUT —
    // pageblock [512, 1024)).
    m.push_tail(Z, 0, MT_U, 100).unwrap();
    m.push_tail(Z, 0, MT_U, 600).unwrap();
    let moved = m.move_freepages_block(Z, 0, MT_U, MT_M).unwrap();
    assert_eq!(moved, 1); // only @100 (in the pageblock)
    assert_eq!(m.list(Z, 0, MT_M), &[100]);
    assert_eq!(m.list(Z, 0, MT_U), &[600]); // @600 untouched (next pageblock)
}

#[test]
fn move_freepages_block_appends_to_tail() {
    let mut m = BuddyAllocModel::new();
    // MOVABLE o0 already has @400 (in pageblock [0,512) but a
    // DIFFERENT mt — not collected, since the move scans old_mt only).
    m.push_tail(Z, 0, MT_M, 400).unwrap();
    m.push_tail(Z, 0, MT_U, 100).unwrap(); // UNMOVABLE o0 @100.
    let moved = m.move_freepages_block(Z, 0, MT_U, MT_M).unwrap();
    assert_eq!(moved, 1);
    // The moved @100 appends to the TAIL → MOVABLE o0 = [400, 100].
    assert_eq!(m.list(Z, 0, MT_M), &[400, 100]);
}

#[test]
fn move_freepages_block_order9_whole_pageblock() {
    let mut m = BuddyAllocModel::new();
    // An order-9 block @0 = the whole pageblock [0, 512), UNMOVABLE.
    m.push_tail(Z, 9, MT_U, 0).unwrap();
    let moved = m.move_freepages_block(Z, 0, MT_U, MT_M).unwrap();
    assert_eq!(moved, 512); // 1 << 9
    assert_eq!(m.list(Z, 9, MT_M), &[0]);
    assert_eq!(m.len(Z, 9, MT_U), 0);
}

// ===========================================================================
// Piece (3c) — prep_move_freepages_block (page_alloc.c:2007-2055):
// the zone-straddle guard (:2021-2027) + the page-state count
// (num_free = Σ 1<<order over the pageblock's free blocks; the
// boot-fresh num_movable = 0 assumption).
// ===========================================================================

#[test]
fn prep_move_counts_free_blocks_in_pageblock() {
    let mut m = BuddyAllocModel::new();
    // Zone Z spans [0, 4096). pfn 600 → pageblock [512, 1024).
    m.set_zone_range(Z, 0, 4096).unwrap();
    // Free blocks inside the pageblock: MT_U o0 @600 (1 page),
    // MT_M o2 @700 (4 pages, 700-703 — 4-aligned, in range).
    m.push_tail(Z, 0, MT_U, 600).unwrap();
    m.push_tail(Z, 2, MT_M, 700).unwrap();
    // A block OUTSIDE the pageblock (@1100, pageblock [1024,1536)) —
    // not counted.
    m.push_tail(Z, 0, MT_U, 1100).unwrap();

    let (start, num_free, num_movable) = m.prep_move_freepages_block(Z, 600).unwrap();
    assert_eq!(start, 512); // pageblock_start_pfn(600) = ALIGN_DOWN
    assert_eq!(num_free, 1 + 4); // (1<<0) + (1<<2) = 5
    assert_eq!(num_movable, 0); // boot-fresh assumption
}

#[test]
fn prep_move_counts_all_migratetypes() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // One block per mt inside pageblock [512, 1024) — the walk is
    // mt-agnostic (collect mt = None).
    m.push_tail(Z, 0, MT_U, 600).unwrap(); // 1 page
    m.push_tail(Z, 2, MT_M, 700).unwrap(); // o2 = 4 pages
    m.push_tail(Z, 0, MT_R, 800).unwrap(); // 1 page
    let (_, num_free, _) = m.prep_move_freepages_block(Z, 600).unwrap();
    assert_eq!(num_free, 1 + 4 + 1);
}

#[test]
fn prep_move_zone_straddle_start_fails() {
    let mut m = BuddyAllocModel::new();
    // Zone starts at 600; pfn 600 → pageblock [512, 1024). start 512
    // is BELOW zone_start → the guard fails (the caller only holds this
    // zone's lock — page_alloc.c:2021-2024).
    m.set_zone_range(Z, 600, 4096).unwrap();
    assert!(m.prep_move_freepages_block(Z, 600).is_none());
}

#[test]
fn prep_move_zone_straddle_end_fails() {
    let mut m = BuddyAllocModel::new();
    // Zone ends at 800; pfn 600 → pageblock [512, 1024). start 512 is
    // in range, but end-1 = 1023 is >= zone_end 800 → the guard fails
    // (:2025-2027).
    m.set_zone_range(Z, 0, 800).unwrap();
    assert!(m.prep_move_freepages_block(Z, 600).is_none());
}

#[test]
fn prep_move_pageblock_aligned_start() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // pfn exactly at a pageblock boundary (1024) → start = 1024.
    let (start, _, _) = m.prep_move_freepages_block(Z, 1024).unwrap();
    assert_eq!(start, 1024);
    // pfn mid-pageblock (1300) → start = ALIGN_DOWN(1300, 512) = 1024.
    let (start2, _, _) = m.prep_move_freepages_block(Z, 1300).unwrap();
    assert_eq!(start2, 1024);
}

#[test]
fn prep_move_default_empty_zone_fails() {
    let m = BuddyAllocModel::new();
    // No set_zone_range → zone Z spanned = 0, zone_start = 0 →
    // zone_spans_pfn(Z, pfn) = 0 <= pfn < 0 = false for EVERY pfn
    // (the fail-loud default — the baseline's empty-zone semantics,
    // mm_init.c:1303-1305).
    assert!(m.prep_move_freepages_block(Z, 600).is_none());
    assert!(m.prep_move_freepages_block(Z, 0).is_none());
}

#[test]
fn prep_move_num_free_zero_no_blocks() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An empty pageblock [512, 1024) → num_free = 0, still Some.
    let (start, num_free, num_movable) = m.prep_move_freepages_block(Z, 600).unwrap();
    assert_eq!(start, 512);
    assert_eq!(num_free, 0);
    assert_eq!(num_movable, 0);
}

// ===========================================================================
// Piece (4) — the claim dispatch (try_to_claim_block page_alloc.c:
// 2324-2389 FULL :2334-2341 / PARTIAL :2350-2388; __rmqueue_claim
// :2399-2448). The claim mechanism lands WHOLE (no stub).
// ===========================================================================

#[test]
fn claim_full_order9_whole_pageblock() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-9 block (a whole pageblock [0,512)) at pfn 0,
    // UNMOVABLE. FULL claim (current_order 9 >= pageblock_order 9):
    // start_type MOVABLE, block_type UNMOVABLE.
    m.push_tail(Z, 9, MT_U, 0).unwrap();
    let claimed = m.try_to_claim_block(Z, 0, 9, 0, MT_M, MT_U).unwrap();
    assert_eq!(claimed, Some(0)); // the low half at pfn 0 (order 0).
                                  // The block left the UNMOVABLE order-9 list.
    assert_eq!(m.len(Z, 9, MT_U), 0);
    // change_pageblock_range(0, 9, MOVABLE) → 1 << 0 = 1 pageblock.
    assert_eq!(m.get_pfnblock_migratetype(0), MIGRATE_MOVABLE);
    // expand(0, 0, 9, MOVABLE): the upper halves → MOVABLE. order 8
    // @ 0+256 = 256; order 0 @ 0+1 = 1.
    assert_eq!(m.list(Z, 8, MT_M), &[256]);
    assert_eq!(m.list(Z, 0, MT_M), &[1]);
}

#[test]
fn claim_full_order10_changes_two_pageblocks() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-10 block (1024 pages, spans pageblocks [0,512) and
    // [512,1024)) at pfn 0, UNMOVABLE.
    m.push_tail(Z, 10, MT_U, 0).unwrap();
    let claimed = m.try_to_claim_block(Z, 0, 10, 0, MT_M, MT_U).unwrap();
    assert_eq!(claimed, Some(0));
    assert_eq!(m.len(Z, 10, MT_U), 0);
    // change_pageblock_range(0, 10, MOVABLE) → 1 << (10-9) = 2
    // pageblocks → BOTH MOVABLE.
    assert_eq!(m.get_pfnblock_migratetype(0), MIGRATE_MOVABLE);
    assert_eq!(m.get_pfnblock_migratetype(512), MIGRATE_MOVABLE);
    // expand(0, 0, 10, MOVABLE): the order-9 upper half @ 0+512 = 512.
    assert_eq!(m.list(Z, 9, MT_M), &[512]);
}

#[test]
fn claim_partial_threshold_met() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-8 block (256 pages) at pfn 0, UNMOVABLE — the pageblock
    // [0,512) has free_pages = 256.
    m.push_tail(Z, 8, MT_U, 0).unwrap();
    // PARTIAL (current_order 8 < 9): start_type RECLAIMABLE, block_type
    // UNMOVABLE → alike_pages = 0 (neither MOVABLE). Threshold:
    // free(256) + alike(0) = 256 >= 256 → MET → claim.
    let claimed = m.try_to_claim_block(Z, 0, 8, 0, MT_R, MT_U).unwrap();
    assert_eq!(claimed, Some(0));
    // __move_freepages_block moved the order-8 block U → R.
    assert_eq!(m.len(Z, 8, MT_U), 0);
    // set_pageblock_migratetype(0, RECLAIMABLE) → the pageblock is R.
    assert_eq!(m.get_pfnblock_migratetype(0), MIGRATE_RECLAIMABLE);
    // __rmqueue_smallest(0, RECLAIMABLE): the order-8 R block is the
    // only one → allocated (expanded down to 0); the order-7 upper
    // half @ 128 → RECLAIMABLE.
    assert_eq!(m.list(Z, 7, MT_R), &[128]);
    assert_eq!(m.len(Z, 8, MT_R), 0); // the order-8 block consumed.
}

#[test]
fn claim_partial_threshold_not_met_returns_none() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-0 block (1 page) at pfn 0, UNMOVABLE — free_pages = 1.
    m.push_tail(Z, 0, MT_U, 0).unwrap();
    // PARTIAL (current_order 0 < 9): start_type RECLAIMABLE, block_type
    // UNMOVABLE → alike = 0. Threshold: free(1) + alike(0) = 1 >= 256?
    // NO. mobility off → the claim FAILS → None. State unchanged.
    let claimed = m.try_to_claim_block(Z, 0, 0, 0, MT_R, MT_U).unwrap();
    assert_eq!(claimed, None);
    assert_eq!(m.list(Z, 0, MT_U), &[0]); // untouched.
    assert_eq!(m.get_pfnblock_migratetype(0), 0); // UNMOVABLE default.
}

#[test]
fn claim_partial_zone_straddle_returns_none() {
    let mut m = BuddyAllocModel::new();
    // Zone starts at 600; pfn 600 → pageblock [512, 1024). start 512
    // < zone_start 600 → the straddle guard fails → prep_move None →
    // the PARTIAL claim fails → None.
    m.set_zone_range(Z, 600, 4096).unwrap();
    m.push_tail(Z, 0, MT_U, 600).unwrap();
    let claimed = m.try_to_claim_block(Z, 600, 0, 0, MT_R, MT_U).unwrap();
    assert_eq!(claimed, None);
    assert_eq!(m.list(Z, 0, MT_U), &[600]); // untouched.
}

#[test]
fn claim_partial_mobility_disabled_claims_and_forces() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    m.set_mobility_disabled(true);
    // An order-0 block (1 page) at pfn 0, UNMOVABLE. free_pages = 1.
    m.push_tail(Z, 0, MT_U, 0).unwrap();
    // PARTIAL: start_type RECLAIMABLE, block_type UNMOVABLE → alike=0.
    // Threshold: free(1) + alike(0) = 1 >= 256? NO. BUT
    // mobility_disabled → the claim SUCCEEDS anyway (:2377).
    let claimed = m.try_to_claim_block(Z, 0, 0, 0, MT_R, MT_U).unwrap();
    assert_eq!(claimed, Some(0));
    // __move_freepages_block moved the order-0 block U → R.
    assert_eq!(m.len(Z, 0, MT_U), 0);
    // set_pageblock_migratetype(0, RECLAIMABLE): the mobility FORCE
    // (mobility_disabled && mt < PCPTYPES → UNMOVABLE, :526-529)
    // rewrites the RECLAIMABLE start_type to UNMOVABLE.
    assert_eq!(m.get_pfnblock_migratetype(0), MIGRATE_UNMOVABLE);
    // __rmqueue_smallest(0, RECLAIMABLE) allocated the moved block @0
    // (the list is R even though the mt map is forced to U — faithful:
    // the move targets start_type, the force hits only the mt map).
    assert_eq!(m.len(Z, 0, MT_R), 0);
}

#[test]
fn rmqueue_claim_full_via_dispatch() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-9 block (a whole pageblock) at pfn 0, RECLAIMABLE.
    m.push_tail(Z, 9, MT_R, 0).unwrap();
    // rmqueue_claim(order=0, start=UNMOVABLE). Fallbacks[U]={R,M}.
    // should_try_claim_block(0, U): start_mt U → true. Scan
    // current_order 10 (Empty) → 9: find_suitable_fallback(9, U,
    // claimable) → Found(R). Peek head(9,R)=0. try_to_claim_block
    // (9 >= 9 → FULL): del + change_pageblock_range(0,9,U) +
    // expand(0,0,9,U).
    let claimed = m.rmqueue_claim(Z, 0, MT_U, 0).unwrap();
    assert_eq!(claimed, Some(0));
    assert_eq!(m.len(Z, 9, MT_R), 0); // the block left R.
    assert_eq!(m.get_pfnblock_migratetype(0), MIGRATE_UNMOVABLE);
    // expand upper halves → UNMOVABLE: order 8 @ 256.
    assert_eq!(m.list(Z, 8, MT_U), &[256]);
}

#[test]
fn rmqueue_claim_nofragment_min_order_gate() {
    // An order-8 block (256 pages) at pfn 0, RECLAIMABLE — the
    // pageblock [0,512) has free_pages=256 (a PARTIAL claim's threshold
    // is met). order=8 < pageblock_order 9.
    let run = |nofragment: bool| {
        let mut m = BuddyAllocModel::new();
        m.set_zone_range(Z, 0, 4096).unwrap();
        m.push_tail(Z, 8, MT_R, 0).unwrap();
        // With ALLOC_NOFRAGMENT: min_order = 9 → the scan covers only
        // orders 10,9 → the order-8 block is NOT reached → None.
        // Without: min_order = 8 → the scan reaches order 8 → PARTIAL
        // claim (threshold met) → Some(0).
        let flags = if nofragment { ALLOC_NOFRAGMENT } else { 0 };
        m.rmqueue_claim(Z, 8, MT_U, flags).unwrap()
    };
    assert_eq!(run(false), Some(0));
    assert_eq!(run(true), None);
}

#[test]
fn rmqueue_claim_noclaim_breaks_returns_none() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-0 block at pfn 0, RECLAIMABLE (a fallback for MOVABLE:
    // Fallbacks[M]={R,U}).
    m.push_tail(Z, 0, MT_R, 0).unwrap();
    // rmqueue_claim(order=0, start=MOVABLE). should_try_claim_block(0,
    // MOVABLE): order<9, order<4, start_mt M (not R/U), mobility off →
    // FALSE → find_suitable_fallback(claimable) → NoClaim → BREAK. The
    // scan (10..0) breaks at the first NoClaim order (3); the order-0
    // R block is never reached → None.
    let claimed = m.rmqueue_claim(Z, 0, MT_M, 0).unwrap();
    assert_eq!(claimed, None);
    assert_eq!(m.list(Z, 0, MT_R), &[0]); // untouched.
}

// ===========================================================================
// Piece (5a) — the __rmqueue dispatch (page_alloc.c:2492-2555): the
// NORMAL → CMA(no-op) → CLAIM → STEAL fallthrough + the sticky mode.
// ===========================================================================

#[test]
fn dispatch_normal_smallest_hit() {
    let mut m = BuddyAllocModel::new();
    // An order-0 MOVABLE block — smallest-fit (mode Normal) hits the
    // preferred mt list directly.
    m.push_tail(Z, 0, MT_M, 100).unwrap();
    let (page, mode) = m
        .rmqueue_dispatch(Z, 0, MIGRATE_MOVABLE, 0, RmqueueMode::Normal)
        .unwrap();
    assert_eq!(page, Some(100));
    assert_eq!(mode, RmqueueMode::Normal); // unchanged on a NORMAL hit.
    assert_eq!(m.len(Z, 0, MT_M), 0);
}

#[test]
fn dispatch_normal_miss_claim_hit_resets_mode() {
    let mut m = BuddyAllocModel::new();
    // An order-9 RECLAIMABLE block; start_mt UNMOVABLE. smallest(0, U)
    // misses (no U block); claim(0, U) → should_try(0,U) true (start U)
    // → Found(R) → FULL claim (current_order 9 >= 9) → Some(0), mode
    // RESET to Normal ("Replenished preferred freelist").
    m.push_tail(Z, 9, MT_R, 0).unwrap();
    let (page, mode) = m
        .rmqueue_dispatch(Z, 0, MIGRATE_UNMOVABLE, 0, RmqueueMode::Normal)
        .unwrap();
    assert_eq!(page, Some(0));
    assert_eq!(mode, RmqueueMode::Normal); // claim success resets to Normal.
    assert_eq!(m.len(Z, 9, MT_R), 0);
    assert_eq!(m.get_pfnblock_migratetype(0), MIGRATE_UNMOVABLE);
}

#[test]
fn dispatch_normal_miss_claim_noclaim_steal_hit() {
    let mut m = BuddyAllocModel::new();
    // An order-0 RECLAIMABLE block; start_mt MOVABLE, order 0.
    // smallest(0, M) misses (no M block). claim(0, M): should_try(0, M)
    // FALSE (order<4, start M, mobility off) → NoClaim → break → None.
    // steal(0, M): claimable=false (no NoClaim) → Found(R) → steal
    // @200. mode → Steal.
    m.push_tail(Z, 0, MT_R, 200).unwrap();
    let (page, mode) = m
        .rmqueue_dispatch(Z, 0, MIGRATE_MOVABLE, 0, RmqueueMode::Normal)
        .unwrap();
    assert_eq!(page, Some(200));
    assert_eq!(mode, RmqueueMode::Steal); // steal success sets Steal.
    assert_eq!(m.len(Z, 0, MT_R), 0);
}

#[test]
fn dispatch_steal_gated_by_nofragment() {
    // An order-0 RECLAIMABLE block; start_mt MOVABLE; mode Steal (the
    // dispatch starts at STEAL — smallest/claim skipped).
    let run = |nofragment: bool| {
        let mut m = BuddyAllocModel::new();
        m.push_tail(Z, 0, MT_R, 200).unwrap();
        let flags = if nofragment { ALLOC_NOFRAGMENT } else { 0 };
        m.rmqueue_dispatch(Z, 0, MIGRATE_MOVABLE, flags, RmqueueMode::Steal)
            .unwrap()
    };
    // Without NOFRAGMENT: steal runs → Some(200), mode Steal.
    let (page, mode) = run(false);
    assert_eq!(page, Some(200));
    assert_eq!(mode, RmqueueMode::Steal);
    // With NOFRAGMENT: the STEAL case is gated off → (None, Steal).
    let (page, mode) = run(true);
    assert_eq!(page, None);
    assert_eq!(mode, RmqueueMode::Steal); // unchanged on failure.
}

#[test]
fn dispatch_cma_falls_through_to_claim() {
    let mut m = BuddyAllocModel::new();
    // mode Cma: the CMA body is a NO-OP (CONFIG_CMA unset → the NULL
    // stub) → falls through to CLAIM. An order-9 RECLAIMABLE block,
    // start_mt UNMOVABLE → claim FULL → Some(0), mode Normal.
    m.push_tail(Z, 9, MT_R, 0).unwrap();
    let (page, mode) = m
        .rmqueue_dispatch(Z, 0, MIGRATE_UNMOVABLE, 0, RmqueueMode::Cma)
        .unwrap();
    assert_eq!(page, Some(0));
    assert_eq!(mode, RmqueueMode::Normal);
}

#[test]
fn dispatch_steal_input_skips_smallest_and_claim() {
    let mut m = BuddyAllocModel::new();
    // An order-0 MOVABLE block (the PREFERRED mt). mode Steal → the
    // dispatch starts at STEAL (smallest/claim SKIPPED). steal looks at
    // the FALLBACK mts ({R, U} for M) — both empty → None. The M block
    // is untouched (smallest never ran).
    m.push_tail(Z, 0, MT_M, 300).unwrap();
    let (page, mode) = m
        .rmqueue_dispatch(Z, 0, MIGRATE_MOVABLE, 0, RmqueueMode::Steal)
        .unwrap();
    assert_eq!(page, None);
    assert_eq!(mode, RmqueueMode::Steal);
    assert_eq!(m.list(Z, 0, MT_M), &[300]); // untouched.
}

#[test]
fn dispatch_all_miss_mode_unchanged() {
    let mut m = BuddyAllocModel::new();
    // Empty model: smallest/claim/steal all miss → (None, Normal)
    // (mode unchanged on failure).
    let (page, mode) = m
        .rmqueue_dispatch(Z, 0, MIGRATE_MOVABLE, 0, RmqueueMode::Normal)
        .unwrap();
    assert_eq!(page, None);
    assert_eq!(mode, RmqueueMode::Normal);
}

// ===========================================================================
// Piece (5b) — the buddy allocation workers (nr_pcp_alloc D19→1;
// rmqueue_buddy :3247-3301; rmqueue_bulk :2562-2597). The zone->lock
// is implicit in the single-threaded host model (recorded).
// ===========================================================================

#[test]
fn nr_pcp_alloc_boot_passthrough_returns_1() {
    let m = BuddyAllocModel::new();
    // D19: the boot pageset has high=0 < base_batch=1 → the
    // `if (high < base_batch) return 1` gate (:3314-3315). The batch
    // logic beyond is dead at boot.
    assert_eq!(m.nr_pcp_alloc(Z, 0), 1);
    assert_eq!(m.nr_pcp_alloc(Z, 3), 1);
    assert_eq!(m.nr_pcp_alloc(Z, 10), 1);
}

#[test]
fn rmqueue_buddy_direct_alloc() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-0 MOVABLE block → rmqueue_buddy (mode NORMAL) →
    // smallest hits the preferred mt list.
    m.push_tail(Z, 0, MT_M, 100).unwrap();
    let page = m.rmqueue_buddy(Z, 0, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(100));
    assert_eq!(m.len(Z, 0, MT_M), 0);
}

#[test]
fn rmqueue_buddy_empty_returns_none() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // Empty → __rmqueue (smallest/claim/steal) all miss → None.
    let page = m.rmqueue_buddy(Z, 0, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, None);
}

#[test]
fn rmqueue_buddy_routes_through_dispatch_claim() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-9 RECLAIMABLE block; start UNMOVABLE. rmqueue_buddy
    // (mode NORMAL) → smallest(0,U) misses; claim(0,U) → Found(R) →
    // FULL claim → Some(0).
    m.push_tail(Z, 9, MT_R, 0).unwrap();
    let page = m.rmqueue_buddy(Z, 0, 0, MIGRATE_UNMOVABLE).unwrap();
    assert_eq!(page, Some(0));
    assert_eq!(m.get_pfnblock_migratetype(0), MIGRATE_UNMOVABLE);
}

#[test]
fn rmqueue_bulk_single_pass_through() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // count=1 (the D19 pass-through): one order-0 M block → out[0] =
    // the page, returns 1.
    m.push_tail(Z, 0, MT_M, 100).unwrap();
    let mut out = [0u64; 4];
    let n = m
        .rmqueue_bulk(Z, 0, 1, MIGRATE_MOVABLE, 0, &mut out)
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(out[0], 100);
    assert_eq!(m.len(Z, 0, MT_M), 0);
}

#[test]
fn rmqueue_bulk_multiple_physical_order() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // Three order-0 M blocks @ 100, 200, 300. rmqueue_bulk count=3 →
    // smallest-fit takes the HEAD each time (100, 200, 300); each is
    // list_add_tail'd (the physical-page order), returns 3.
    m.push_tail(Z, 0, MT_M, 100).unwrap();
    m.push_tail(Z, 0, MT_M, 200).unwrap();
    m.push_tail(Z, 0, MT_M, 300).unwrap();
    let mut out = [0u64; 4];
    let n = m
        .rmqueue_bulk(Z, 0, 3, MIGRATE_MOVABLE, 0, &mut out)
        .unwrap();
    assert_eq!(n, 3);
    assert_eq!(&out[..3], &[100, 200, 300]);
    assert_eq!(m.len(Z, 0, MT_M), 0);
}

#[test]
fn rmqueue_bulk_stops_when_buddy_empty() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // Only two order-0 M blocks; count=3 → allocates 2, then __rmqueue
    // returns NULL (smallest empty; claim NoClaim; steal no fallback)
    // → break → returns 2.
    m.push_tail(Z, 0, MT_M, 100).unwrap();
    m.push_tail(Z, 0, MT_M, 200).unwrap();
    let mut out = [0u64; 4];
    let n = m
        .rmqueue_bulk(Z, 0, 3, MIGRATE_MOVABLE, 0, &mut out)
        .unwrap();
    assert_eq!(n, 2);
    assert_eq!(&out[..2], &[100, 200]);
    assert_eq!(out[2], 0); // untouched.
    assert_eq!(m.len(Z, 0, MT_M), 0);
}

// ===========================================================================
// Piece (5c) — the pcp pass-through cluster + the rmqueue entry (D19:
// the boot pageset is a pass-through; pcp_allowed_order = order <= 3).
// ===========================================================================

#[test]
fn pcp_allowed_order_boundary() {
    let m = BuddyAllocModel::new();
    // order <= PAGE_ALLOC_COSTLY_ORDER (3) → true; the THP
    // is_pmd_order branch is dead (CONFIG_TRANSPARENT_HUGEPAGE unset).
    assert!(m.pcp_allowed_order(0));
    assert!(m.pcp_allowed_order(1));
    assert!(m.pcp_allowed_order(2));
    assert!(m.pcp_allowed_order(PAGE_ALLOC_COSTLY_ORDER)); // 3 → true.
                                                           // order > 3 → false.
    assert!(!m.pcp_allowed_order(4));
    assert!(!m.pcp_allowed_order(10));
}

#[test]
fn rmqueue_order0_pcp_pass_through() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-0 MOVABLE block. pcp_allowed_order(0) = true → the pcp
    // pass-through: __rmqueue_pcplist → list empty → nr_pcp_alloc(1) →
    // rmqueue_bulk(1) → __rmqueue(NORMAL) → smallest hits @100 → pop.
    m.push_tail(Z, 0, MT_M, 100).unwrap();
    let page = m.rmqueue(Z, 0, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(100));
    assert_eq!(m.len(Z, 0, MT_M), 0);
}

#[test]
fn rmqueue_order3_costly_boundary_uses_pcp() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-3 block (the costly boundary — pcp_allowed_order(3) =
    // true) → the pcp pass-through path.
    m.push_tail(Z, 3, MT_M, 80).unwrap();
    let page = m.rmqueue(Z, 3, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(80));
    assert_eq!(m.len(Z, 3, MT_M), 0);
}

#[test]
fn rmqueue_order4_buddy_path() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-4 block (> PAGE_ALLOC_COSTLY_ORDER 3 → pcp_allowed_order
    // false) → rmqueue_buddy directly → smallest(4, M) hits @64.
    m.push_tail(Z, 4, MT_M, 64).unwrap();
    let page = m.rmqueue(Z, 4, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(64));
    assert_eq!(m.len(Z, 4, MT_M), 0);
}

#[test]
fn rmqueue_empty_returns_none() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // Empty: the pcp pass-through refills 0 (rmqueue_bulk → __rmqueue
    // all miss) → NULL → rmqueue_buddy → __rmqueue all miss → None.
    let page = m.rmqueue(Z, 0, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, None);
}

// ===========================================================================
// Piece (5d-i) — the gfp decode (gfp_migratetype page_alloc.h:310-324 +
// gfp_zone gfp.h:134-143 via the GFP_ZONE_TABLE :106-115).
// ===========================================================================

// The gfp zone/mobility flag bit values (gfp_types.h enum — bits 0-4:
// ___GFP_DMA_BIT=0, ___GFP_HIGHMEM_BIT=1, ___GFP_DMA32_BIT=2,
// ___GFP_MOVABLE_BIT=3, ___GFP_RECLAIMABLE_BIT=4).
const __GFP_DMA: u32 = 0x1;
const __GFP_HIGHMEM: u32 = 0x2;
const __GFP_DMA32: u32 = 0x4;
const __GFP_MOVABLE: u32 = 0x8;
const __GFP_RECLAIMABLE: u32 = 0x10;

#[test]
fn gfp_migratetype_no_bits_unmovable() {
    let m = BuddyAllocModel::new();
    // No __GFP_MOVABLE/__GFP_RECLAIMABLE → UNMOVABLE (0). The decode
    // masks GFP_MOVABLE_MASK (0x18), so other gfp bits are irrelevant
    // (a realistic GFP_KERNEL has __GFP_RECLAIM/IO/FS but no mobility).
    assert_eq!(m.gfp_migratetype(0), MIGRATE_UNMOVABLE);
    assert_eq!(m.gfp_migratetype(0x140), MIGRATE_UNMOVABLE); // non-mobility bits.
}

#[test]
fn gfp_migratetype_movables() {
    let m = BuddyAllocModel::new();
    // __GFP_MOVABLE (0x8) → MOVABLE (1); __GFP_RECLAIMABLE (0x10) →
    // RECLAIMABLE (2); both (0x18) → 3 (the VM_WARN_ON :312 invalid —
    // decoded faithfully; the corpus produces none).
    assert_eq!(m.gfp_migratetype(__GFP_MOVABLE), MIGRATE_MOVABLE);
    assert_eq!(m.gfp_migratetype(__GFP_RECLAIMABLE), MIGRATE_RECLAIMABLE);
    assert_eq!(m.gfp_migratetype(__GFP_MOVABLE | __GFP_RECLAIMABLE), 3);
}

#[test]
fn gfp_migratetype_mobility_disabled() {
    let mut m = BuddyAllocModel::new();
    m.set_mobility_disabled(true);
    // page_group_by_mobility_disabled → UNMOVABLE regardless of gfp
    // (page_alloc.h:319-320).
    assert_eq!(m.gfp_migratetype(__GFP_MOVABLE), MIGRATE_UNMOVABLE);
    assert_eq!(m.gfp_migratetype(__GFP_RECLAIMABLE), MIGRATE_UNMOVABLE);
}

#[test]
fn gfp_zone_valid_combinations() {
    let m = BuddyAllocModel::new();
    // The 8 valid GFP_ZONE_TABLE combinations (bits 0,1,2,4,8,9,10,12).
    assert_eq!(m.gfp_zone(0), ZONE_NORMAL); // no zone flags.
    assert_eq!(m.gfp_zone(__GFP_DMA), ZONE_DMA); // __GFP_DMA → OPT_ZONE_DMA.
    assert_eq!(m.gfp_zone(__GFP_HIGHMEM), ZONE_NORMAL); // → OPT_ZONE_HIGHMEM = NORMAL (x86_64).
    assert_eq!(m.gfp_zone(__GFP_DMA32), ZONE_DMA32); // → OPT_ZONE_DMA32.
    assert_eq!(m.gfp_zone(__GFP_MOVABLE), ZONE_NORMAL); // __GFP_MOVABLE.
    assert_eq!(m.gfp_zone(__GFP_MOVABLE | __GFP_DMA), ZONE_DMA);
    assert_eq!(m.gfp_zone(__GFP_MOVABLE | __GFP_HIGHMEM), ZONE_MOVABLE);
    assert_eq!(m.gfp_zone(__GFP_MOVABLE | __GFP_DMA32), ZONE_DMA32);
    // Non-zone bits are masked (GFP_ZONEMASK 0xF).
    assert_eq!(m.gfp_zone(0x140), ZONE_NORMAL);
}

#[test]
#[should_panic(expected = "invalid zone-bit combination")]
fn gfp_zone_invalid_panics() {
    let m = BuddyAllocModel::new();
    // __GFP_DMA|__GFP_HIGHMEM (bit 3) — a GFP_ZONE_BAD combination →
    // the model fails loud (the baseline's VM_BUG_ON gfp.h:141).
    m.gfp_zone(__GFP_DMA | __GFP_HIGHMEM);
}

// ===========================================================================
// Piece (5d-ii) — prepare_alloc_pages ac construction (page_alloc.c:
// 5161-5207): gfp → AllocContext {migratetype, highest_zoneidx}.
// ===========================================================================

#[test]
fn prepare_alloc_context_gfp_kernel_like() {
    let m = BuddyAllocModel::new();
    // A GFP_KERNEL-like gfp (no __GFP_MOVABLE/__GFP_RECLAIMABLE, no
    // zone bits — only bits >= 5) → UNMOVABLE + ZONE_NORMAL.
    let ac = m.prepare_alloc_context(0x140);
    assert_eq!(ac.migratetype, MIGRATE_UNMOVABLE);
    assert_eq!(ac.highest_zoneidx, ZONE_NORMAL);
}

#[test]
fn prepare_alloc_context_decodes() {
    let m = BuddyAllocModel::new();
    // __GFP_MOVABLE (0x8) → MOVABLE + ZONE_NORMAL (zone bit 8).
    let ac = m.prepare_alloc_context(__GFP_MOVABLE);
    assert_eq!(ac.migratetype, MIGRATE_MOVABLE);
    assert_eq!(ac.highest_zoneidx, ZONE_NORMAL);
    // __GFP_DMA (0x1) → UNMOVABLE + ZONE_DMA (zone bit 1).
    let ac = m.prepare_alloc_context(__GFP_DMA);
    assert_eq!(ac.migratetype, MIGRATE_UNMOVABLE);
    assert_eq!(ac.highest_zoneidx, ZONE_DMA);
    // __GFP_MOVABLE|__GFP_DMA32 (0xC) → MOVABLE (migratetype bit 3) +
    // ZONE_DMA32 (zone bit 12 = MOVABLE|DMA32 → OPT_ZONE_DMA32).
    let ac = m.prepare_alloc_context(__GFP_MOVABLE | __GFP_DMA32);
    assert_eq!(ac.migratetype, MIGRATE_MOVABLE);
    assert_eq!(ac.highest_zoneidx, ZONE_DMA32);
    // __GFP_RECLAIMABLE (0x10) → RECLAIMABLE + ZONE_NORMAL.
    let ac = m.prepare_alloc_context(__GFP_RECLAIMABLE);
    assert_eq!(ac.migratetype, MIGRATE_RECLAIMABLE);
    assert_eq!(ac.highest_zoneidx, ZONE_NORMAL);
}

#[test]
fn prepare_alloc_context_mobility_disabled() {
    let mut m = BuddyAllocModel::new();
    m.set_mobility_disabled(true);
    // page_group_by_mobility_disabled → gfp_migratetype UNMOVABLE
    // regardless of gfp (the highest_zoneidx still decodes from gfp).
    let ac = m.prepare_alloc_context(__GFP_MOVABLE);
    assert_eq!(ac.migratetype, MIGRATE_UNMOVABLE);
    assert_eq!(ac.highest_zoneidx, ZONE_NORMAL);
}

// ===========================================================================
// Piece (5d-iii) — get_page_from_freelist (page_alloc.c:3829-4015): the
// boot-reduced zonelist walk (watermarks 0 → the FIRST zone with a
// non-NULL rmqueue; zones above highest_zoneidx skipped).
// ===========================================================================

#[test]
fn get_page_from_freelist_single_zone() {
    let mut m = BuddyAllocModel::new();
    // Z = ZONE_DMA32 = 1. A block in (Z, 0, MT_M).
    m.push_tail(Z, 0, MT_M, 100).unwrap();
    let ac = AllocContext {
        migratetype: MIGRATE_MOVABLE,
        highest_zoneidx: ZONE_NORMAL, // 2 >= Z=1 → visited.
    };
    let page = m.get_page_from_freelist(&[Z], 0, 0, &ac).unwrap();
    assert_eq!(page, Some(100));
}

#[test]
fn get_page_from_freelist_first_zone_wins() {
    let mut m = BuddyAllocModel::new();
    // Blocks in ZONE_DMA(0) @200 and ZONE_DMA32(1) @300.
    m.push_tail(ZONE_DMA, 0, MT_M, 200).unwrap();
    m.push_tail(Z, 0, MT_M, 300).unwrap();
    let ac = AllocContext {
        migratetype: MIGRATE_MOVABLE,
        highest_zoneidx: ZONE_NORMAL,
    };
    // zonelist = [ZONE_DMA, ZONE_DMA32] — the FIRST zone (ZONE_DMA=0)
    // wins (rmqueue hits its block; the walk returns the first non-NULL).
    let page = m.get_page_from_freelist(&[ZONE_DMA, Z], 0, 0, &ac).unwrap();
    assert_eq!(page, Some(200));
}

#[test]
fn get_page_from_freelist_highest_zoneidx_filter() {
    let mut m = BuddyAllocModel::new();
    // A block in ZONE_MOVABLE(3) @400.
    m.push_tail(ZONE_MOVABLE, 0, MT_M, 400).unwrap();
    // highest_zoneidx = ZONE_NORMAL(2): ZONE_MOVABLE(3) > 2 → skipped.
    let ac = AllocContext {
        migratetype: MIGRATE_MOVABLE,
        highest_zoneidx: ZONE_NORMAL,
    };
    assert_eq!(
        m.get_page_from_freelist(&[ZONE_MOVABLE], 0, 0, &ac)
            .unwrap(),
        None
    );
    // highest_zoneidx = ZONE_MOVABLE(3): the zone is visited → Some.
    let ac2 = AllocContext {
        migratetype: MIGRATE_MOVABLE,
        highest_zoneidx: ZONE_MOVABLE,
    };
    assert_eq!(
        m.get_page_from_freelist(&[ZONE_MOVABLE], 0, 0, &ac2)
            .unwrap(),
        Some(400)
    );
}

#[test]
fn get_page_from_freelist_all_miss_none() {
    let mut m = BuddyAllocModel::new();
    let ac = AllocContext {
        migratetype: MIGRATE_MOVABLE,
        highest_zoneidx: ZONE_NORMAL,
    };
    // Empty zonelist → None; a zonelist with no blocks → None (the
    // post-loop retries are dead — single node + no NOFRAGMENT).
    assert_eq!(m.get_page_from_freelist(&[], 0, 0, &ac).unwrap(), None);
    assert_eq!(m.get_page_from_freelist(&[Z], 0, 0, &ac).unwrap(), None);
}

// ===========================================================================
// M-B.11d-b — the page-state table (the per-pageblock LRU counter +
// the mark/unmark API + prep_move's num_movable read side). The HAND
// DERIVATIONS (the frozen cites: prep_move_freepages_block
// page_alloc.c:2034-2051 — the PageLRU || page_has_movable_ops count
// over the non-PageBuddy pages, the PageBuddy skip :2036-2041;
// folio_add_lru mm/folio.c:494-517 — the SetPageLRU path,
// VM_BUG_ON_FOLIO(folio_test_lru) at :498; alike_pages :2358-2371 —
// the movable_pages feed; the threshold :2376-2377).
// ===========================================================================

#[test]
fn mark_lru_counted_by_prep_move() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // Pageblock [512, 1024): mark 3 distinct pfns (no free blocks →
    // the LRU-page-not-free scan passes trivially).
    m.mark_page_lru(600).unwrap();
    m.mark_page_lru(601).unwrap();
    m.mark_page_lru(900).unwrap();
    // prep_move over pfn 700 (pageblock [512, 1024)): no free blocks
    // → num_free = 0; num_movable = the counter = 3 (:2048-2049 —
    // page_has_movable_ops always false in the slice → the count is
    // the PageLRU pages).
    let (start, num_free, num_movable) = m.prep_move_freepages_block(Z, 700).unwrap();
    assert_eq!(start, 512);
    assert_eq!(num_free, 0);
    assert_eq!(num_movable, 3);
}

#[test]
fn mark_lru_pageblocks_isolated() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // Pageblock 0 ([0,512)): 2 marks. Pageblock 1 ([512,1024)): 5.
    m.mark_page_lru(10).unwrap();
    m.mark_page_lru(20).unwrap();
    for p in [512u64, 513, 514, 515, 516] {
        m.mark_page_lru(p).unwrap();
    }
    // Each pageblock's prep_move sees only its own counter.
    let (_, _, mv0) = m.prep_move_freepages_block(Z, 100).unwrap();
    assert_eq!(mv0, 2);
    let (_, _, mv1) = m.prep_move_freepages_block(Z, 600).unwrap();
    assert_eq!(mv1, 5);
}

#[test]
fn unmark_lru_decrements_counter() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    m.mark_page_lru(600).unwrap();
    m.mark_page_lru(601).unwrap();
    m.unmark_page_lru(600).unwrap();
    let (_, _, movable) = m.prep_move_freepages_block(Z, 700).unwrap();
    assert_eq!(movable, 1);
    m.unmark_page_lru(601).unwrap();
    let (_, _, movable) = m.prep_move_freepages_block(Z, 700).unwrap();
    assert_eq!(movable, 0);
    // The pageblock counter is zero → a further unmark fails loud.
    assert_eq!(m.unmark_page_lru(602), Err(AllocError::LruNotMarked));
}

#[test]
fn mark_lru_on_free_block_fails_loud() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-3 block (8 pages) at pfn 100 covers [100, 108).
    m.push_tail(Z, 3, MT_U, 100).unwrap();
    // The head and every interior pfn are covered → the
    // LRU-page-not-free invariant fails loud.
    assert_eq!(m.mark_page_lru(100), Err(AllocError::LruOnFreePage));
    assert_eq!(m.mark_page_lru(104), Err(AllocError::LruOnFreePage));
    assert_eq!(m.mark_page_lru(107), Err(AllocError::LruOnFreePage));
    // The block's end boundary (108) and the page before (99) are NOT
    // covered → OK (both land in pageblock [0,512) → counter 2).
    m.mark_page_lru(108).unwrap();
    m.mark_page_lru(99).unwrap();
    // prep_move over pfn 104 (pageblock [0,512)): free = 8 (the o3
    // block); movable = 2 (the marks OUTSIDE the block — the
    // baseline walk's PageBuddy skip :2036-2041 never counts interior
    // pages, the invariant keeps marked pages outside free blocks).
    let (_, num_free, num_movable) = m.prep_move_freepages_block(Z, 104).unwrap();
    assert_eq!(num_free, 8);
    assert_eq!(num_movable, 2);
}

#[test]
fn unmark_unmarked_fails_loud() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // A zero-count pageblock → unmark fails loud.
    assert_eq!(m.unmark_page_lru(0), Err(AllocError::LruNotMarked));
    // A mark in pageblock 0 does not license an unmark in pageblock 1.
    m.mark_page_lru(10).unwrap();
    assert_eq!(m.unmark_page_lru(600), Err(AllocError::LruNotMarked));
}

#[test]
fn unmark_lru_on_free_block_fails_loud() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // Mark pfn 700, then (corpus-side) push it onto a free list
    // WITHOUT unmarking: the page entered the buddy while still
    // marked → the unmark's clear-before-free ordering check fails
    // loud (the baseline clears PG_lru BEFORE the free — the
    // isolation / free paths).
    m.mark_page_lru(700).unwrap();
    m.push_tail(Z, 0, MT_U, 700).unwrap();
    assert_eq!(m.unmark_page_lru(700), Err(AllocError::LruOnFreePage));
}

#[test]
fn mark_lru_pageblock_full_fails_loud() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // pageblock_nr = 512 distinct pages is the legitimate maximum —
    // marking all of [0, 512) fills the counter (u16 holds 512).
    for p in 0..512u64 {
        m.mark_page_lru(p).unwrap();
    }
    let (_, _, movable) = m.prep_move_freepages_block(Z, 100).unwrap();
    assert_eq!(movable, 512);
    // A 513th mark in the same pageblock: distinct pages are
    // exhausted (pigeonhole) → it is a duplicate → fail-loud (the
    // VM_BUG_ON_FOLIO(folio_test_lru) analogue — mm/folio.c:498).
    assert_eq!(m.mark_page_lru(511), Err(AllocError::LruCounterOverflow));
    // The adjacent pageblock is unaffected.
    m.mark_page_lru(512).unwrap();
}

#[test]
fn mark_lru_map_capacity_fails_loud() {
    let mut m = BuddyAllocModel::new();
    // PAGEBLOCK_MAP_CAP = 4096 pageblocks → idx = pfn >> 9 must stay
    // < 4096. The first out-of-range pfn (4096 << 9) fails loud
    // (the ListOverflow precedent — set_pageblock_migratetype).
    assert_eq!(
        m.mark_page_lru((PAGEBLOCK_MAP_CAP as u64) << 9),
        Err(AllocError::ListOverflow)
    );
    // The highest valid index (4095) is OK.
    m.mark_page_lru(((PAGEBLOCK_MAP_CAP as u64) - 1) << 9)
        .unwrap();
}

#[test]
fn mark_lru_scan_covers_all_zones() {
    let mut m = BuddyAllocModel::new();
    // A free block in ZONE_DMA (index 0 — a DIFFERENT zone than the
    // marks' pageblock home): the LRU-page-not-free scan is
    // zone-agnostic (the pfn is free SOMEWHERE → the mark fails).
    m.push_tail(ZONE_DMA, 0, MT_U, 300).unwrap();
    assert_eq!(m.mark_page_lru(300), Err(AllocError::LruOnFreePage));
    // The adjacent pfn (outside the order-0 block) → OK.
    m.mark_page_lru(301).unwrap();
}

#[test]
fn claim_partial_movable_threshold_start_movable() {
    // start_type MOVABLE → alike_pages = movable_pages (:2360-2361).
    // An order-0 block (1 page) at pfn 0, UNMOVABLE → free_pages = 1.
    // Threshold (:2376-2377): free(1) + movable >= 256 → movable >=
    // 255. The HAND-DERIVED boundary pair (the marks land in
    // pageblock [0,512); pfn 0 is the free block head — the
    // LRU-page-not-free invariant forbids marking it):
    let run = |marks: usize| {
        let mut m = BuddyAllocModel::new();
        m.set_zone_range(Z, 0, 4096).unwrap();
        m.push_tail(Z, 0, MT_U, 0).unwrap();
        for p in 1..=(marks as u64) {
            m.mark_page_lru(p).unwrap();
        }
        // PARTIAL (current_order 0 < 9): start_type MOVABLE,
        // block_type UNMOVABLE.
        m.try_to_claim_block(Z, 0, 0, 0, MT_M, MT_U).unwrap()
    };
    // 254 marks: 1 + 254 = 255 >= 256? NO → None.
    assert_eq!(run(254), None);
    // 255 marks: 1 + 255 = 256 >= 256 → MET → claim → the head pfn 0
    // (the move U → M + set_pageblock_migratetype(0, M) +
    // __rmqueue_smallest(0, M) allocate the moved block).
    assert_eq!(run(255), Some(0));
}

#[test]
fn claim_partial_movable_reduces_alike_pages() {
    // start_type UNMOVABLE, block_type MOVABLE → alike_pages =
    // pageblock_nr - (free + movable) (:2362-2365 — a U start falling
    // back to a MOVABLE block). An order-0 block (1 page) at pfn 0,
    // MOVABLE → free_pages = 1. Threshold: 1 + (512 - 1 - movable) =
    // 512 - movable >= 256 → movable <= 256. The HAND-DERIVED
    // boundary pair (the marks land in pageblock [0,512); pfn 0 is
    // the free block head):
    let run = |marks: usize| {
        let mut m = BuddyAllocModel::new();
        m.set_zone_range(Z, 0, 4096).unwrap();
        m.push_tail(Z, 0, MT_M, 0).unwrap();
        for p in 1..=(marks as u64) {
            m.mark_page_lru(p).unwrap();
        }
        // PARTIAL: start_type UNMOVABLE, block_type MOVABLE.
        m.try_to_claim_block(Z, 0, 0, 0, MT_U, MT_M).unwrap()
    };
    // 256 marks: 1 + (512 - 257) = 256 >= 256 → MET → Some(0) (the
    // move M → U + smallest(0, U) allocate the moved block).
    assert_eq!(run(256), Some(0));
    // 257 marks: 1 + (512 - 258) = 255 >= 256? NO → None.
    assert_eq!(run(257), None);
}

#[test]
fn claim_partial_survives_lru_counters() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // An order-8 block (256 pages, [0,256)) at pfn 0, UNMOVABLE:
    // free_pages = 256 → the threshold is met WITHOUT any marks
    // (alike = 0 — neither start nor block is MOVABLE).
    m.push_tail(Z, 8, MT_U, 0).unwrap();
    // 256 marks OUTSIDE the free block ([256,512) — the block covers
    // [0,256); the mark-time scan passes).
    for p in 256..512u64 {
        m.mark_page_lru(p).unwrap();
    }
    let claimed = m.try_to_claim_block(Z, 0, 8, 0, MT_R, MT_U).unwrap();
    assert_eq!(claimed, Some(0));
    // The claim: move U → R + set_pageblock_migratetype(0, R) +
    // __rmqueue_smallest(0, R) → the order-8 block is consumed, the
    // expand cascade re-adds the upper halves (o7@128 .. o0@255 =
    // 255 pages) to the R lists.
    // prep_move over pfn 100 (pageblock [0,512)): free = 255 (the
    // expand halves — the walk is mt-agnostic); movable = 256 (the
    // LRU counters SURVIVE the claim — consumer-owned pages; the
    // claim moves FREE blocks only).
    let (_, num_free, num_movable) = m.prep_move_freepages_block(Z, 100).unwrap();
    assert_eq!(num_free, 255);
    assert_eq!(num_movable, 256);
}

// ===========================================================================
// M-B.11d-d — del_pfn (the alloc model's own merge-removal side).
// F.3e wording migration: was "the ListSink replay side" — the count
// model's deleted events are retired with it; the model's del_pfn
// stays the __del_page_from_free_list mirror for the runtime free's
// coalescing buddy. The HAND DERIVATIONS (the frozen cites: the
// __del_page_from_free_list side of the __free_one_page merge loop
// — page_alloc.c:857-877 list_del — the coalescing removes the buddy
// block from its order list; the LIST ORDER survives a mid-list
// removal — the left shift).
// ===========================================================================

#[test]
fn del_pfn_removes_mid_list_preserving_order() {
    let mut m = BuddyAllocModel::new();
    // The list [10, 20, 30, 40] (tail-append — head-first order).
    for p in [10u64, 20, 30, 40] {
        m.push_tail(Z, 0, MT_U, p).unwrap();
    }
    // The mid removal (20) — the order survives.
    m.del_pfn(Z, 0, MT_U, 20).unwrap();
    assert_eq!(m.list(Z, 0, MT_U), &[10, 30, 40]);
    // The head (10) + the tail (40).
    m.del_pfn(Z, 0, MT_U, 10).unwrap();
    m.del_pfn(Z, 0, MT_U, 40).unwrap();
    assert_eq!(m.list(Z, 0, MT_U), &[30]);
    // The last element empties the list.
    m.del_pfn(Z, 0, MT_U, 30).unwrap();
    assert_eq!(m.len(Z, 0, MT_U), 0);
}

#[test]
fn del_pfn_not_listed_fails_loud() {
    let mut m = BuddyAllocModel::new();
    m.push_tail(Z, 0, MT_U, 10).unwrap();
    // A pfn not in its list → fail-loud (the replay discipline — the
    // mirror's ListLog.deleted panic analogue).
    assert_eq!(m.del_pfn(Z, 0, MT_U, 99), Err(AllocError::NotListed));
    // An empty cell → the same.
    assert_eq!(m.del_pfn(Z, 1, MT_U, 10), Err(AllocError::NotListed));
    // The state untouched by the failures.
    assert_eq!(m.list(Z, 0, MT_U), &[10]);
}

#[test]
fn del_pfn_isolated_per_cell() {
    let mut m = BuddyAllocModel::new();
    // The same pfn in two cells (different order) — the removal
    // targets ONE cell (the lists are independent).
    m.push_tail(Z, 0, MT_U, 50).unwrap();
    m.push_tail(Z, 1, MT_M, 50).unwrap();
    m.del_pfn(Z, 0, MT_U, 50).unwrap();
    assert_eq!(m.len(Z, 0, MT_U), 0);
    assert_eq!(m.list(Z, 1, MT_M), &[50]);
}

// ===========================================================================
// M-B.12b — the runtime free path (the W entry) pins.
//
// HAND DERIVATIONS (the frozen cites: ___free_pages page_alloc.c:5610-
// 5636 — the single drop; __free_frozen_pages :2976-3022 — the pcp
// gate + the mt clamp; __free_pages_prepare :1331-1474 — the alive
// surface; free_frozen_page_commit :2880-2950; free_pcppages_bulk
// :1486-1534; nr_pcp_high/nr_pcp_free + nr_pcp_alloc :3303-3405 (the
// alloc_factor unobservable); order_to_pindex :655-665 /
// pindex_to_order :667-677 (THP dead — 3*order+mt); free_one_page
// :1569-1605; split_large_buddy :1537-1558; __free_one_page :953-1041
// — the merge core; buddy_merge_likely :902-917 — the to_tail
// decision; find_buddy_page_pfn page_alloc.h:201-214 + page_is_buddy
// :143-163; the BOOT_PAGESET :6080-6082 — the D19 free-side
// pass-through). The layout: zone Z span [0, 4096); pageblock 1 =
// [512, 1024) the working pageblock (seeded per pin).
// ===========================================================================

/// The M-B.12b pin model: zone Z span [0, 4096) (the W pfns must be
/// inside — zone_of; the unpopulated-zone default fails every lookup).
fn runtime_model() -> BuddyAllocModel {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    m
}

/// Seed pageblock 1 ([512, 1024)) with `mt` (the memmap-walk product —
/// the bridge seeds MOVABLE; the pins vary per derivation).
fn seed_pb1(m: &mut BuddyAllocModel, mt: u8) {
    m.seed_pageblock_mt(512, mt).unwrap();
}

/// The pcp pass-through invariant (M-B.12a §3.11 resolution 2): count
/// == 0 + ALL lists empty after a W record (the drain-1-per-commit
/// bound — the lists never hold more than the just-committed page).
fn assert_pcp_drained(m: &BuddyAllocModel) {
    let p = m.pcp();
    assert_eq!(p.count, 0, "the pcp pass-through: count returns to 0");
    for i in 0..p.lists.len() {
        assert!(p.list_empty(i), "pcp list {i} non-empty after W");
    }
}

/// Σ listed pages (the D16 conservation observable — the free model's
/// step-4 walk analogue; MAX_NR_ZONES × NR_PAGE_ORDERS × MIGRATE_TYPES).
fn listed_total(m: &BuddyAllocModel) -> usize {
    let mut sum = 0;
    for z in 0..MAX_NR_ZONES {
        for o in 0..NR_PAGE_ORDERS {
            for mt in 0..MIGRATE_TYPES {
                sum += m.len(z, o, mt) * (1usize << o);
            }
        }
    }
    sum
}

// --- P1: the basic o0 free (pcp path) — no buddy → HEAD insert. ---

#[test]
fn runtime_free_o0_no_buddy_head_insert() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // W(600, 0): pcp path (order 0 ≤ 3). Commit: pindex = 3*0+1 = 1;
    // count += 1; free_count += 1 (order 0 → the else branch — the
    // PREV flag untouched). nr_pcp_high → 0 (!high); nr_pcp_free → 1
    // (high < batch). Drain: bulk(1, pindex 1) → round-robin finds
    // list 1 → order = 1/3 = 0 → take 600 → mt re-read = MOVABLE →
    // __free_one_page(600, 0, MOVABLE): buddy 601 — o0 empty → break;
    // to_tail: higher = 601 & 600 = 600; check 600^2 = 602 at o1 —
    // empty → FALSE → add_head.
    m.free_page(600, 0, false).unwrap();
    assert_eq!(m.list(Z, 0, MT_M), &[600]);
    assert_pcp_drained(&m);
    assert_eq!(m.pcp().free_count, 1);
    assert_eq!(m.pcp().flags, 0, "order 0 — the PREV flag untouched");
    assert_eq!(m.pcp().alloc_factor, 0, "0 >> 1 = 0");
}

// --- P2: the o0 free WITH an o0 buddy → the merge to o1. ---

#[test]
fn runtime_free_o0_buddy_merge() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // The buddy of 600 at order 0 = 601 — listed o0/MT_M.
    m.push_tail(Z, 0, MT_M, 601).unwrap();
    // W(600, 0): drain → __free_one_page(600, 0, MOVABLE): buddy 601
    // found (order 0 < 9 → buddy_mt = mt — no pageblock guard);
    // del_pfn(o0, 601); combined = 601 & 600 = 600; order 1. Loop:
    // buddy 602 at o1 — empty → break. to_tail: higher = 602 & 600 =
    // 600; check 600^4 = 604 at o2 — empty → FALSE → add_head(o1,
    // 600).
    m.free_page(600, 0, false).unwrap();
    assert_eq!(m.list(Z, 1, MT_M), &[600]);
    assert_eq!(m.len(Z, 0, MT_M), 0, "the buddy merged away");
    assert_pcp_drained(&m);
}

// --- P3: buddy_merge_likely TRUE → the TAIL insert (observable). ---

#[test]
fn runtime_free_buddy_merge_likely_tail() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // o0 = [601] (the buddy); o1 = [700] (a distinct block — the
    // head-vs-tail observable); o2 = [604] (the next-higher-order
    // buddy of the combined block).
    m.push_tail(Z, 0, MT_M, 601).unwrap();
    m.push_tail(Z, 1, MT_M, 700).unwrap();
    m.push_tail(Z, 2, MT_M, 604).unwrap();
    // W(600, 0): merge 600+601 → o1 @ 600; loop: buddy 602 at o1 =
    // [700] — not found → break. to_tail: order 1 < 9; higher = 602 &
    // 600 = 600; check = 600 ^ (1<<2) = 604 at o2 — FOUND → TRUE →
    // push_tail (the "less likely to be used soon" path — :893-900).
    m.free_page(600, 0, false).unwrap();
    // The TAIL insert: 700 stays head, 600 appended.
    assert_eq!(m.list(Z, 1, MT_M), &[700, 600]);
    assert_pcp_drained(&m);
}

// --- P4: buddy_merge_likely FALSE → the HEAD insert (observable). ---

#[test]
fn runtime_free_buddy_merge_likely_head() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // As P3 but o2 EMPTY (no next-higher-order buddy).
    m.push_tail(Z, 0, MT_M, 601).unwrap();
    m.push_tail(Z, 1, MT_M, 700).unwrap();
    // W(600, 0): merge → o1 @ 600; to_tail: check 604 at o2 — empty
    // → FALSE → add_head (list_add — :821).
    m.free_page(600, 0, false).unwrap();
    // The HEAD insert: 600 precedes 700.
    assert_eq!(m.list(Z, 1, MT_M), &[600, 700]);
    assert_pcp_drained(&m);
}

// --- P5: the direct path (order > 3) — no buddy → o4 HEAD. ---

#[test]
fn runtime_free_direct_o4_no_buddy() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // W(512, 4): pcp_allowed_order(4) = false → the direct path
    // (__free_pages_ok :1607 — prepare → free_one_page wrapper (the
    // reductions recorded) → split_large_buddy :1537). end = 512+16 =
    // 528; order 4 ≤ 9 → one piece: mt = pb1 = MOVABLE;
    // __free_one_page(512, 4, MOVABLE): buddy 512^16 = 528 — o4 empty
    // → break; to_tail: higher = 528 & 512 = 512; check 512^32 = 544
    // at o5 — empty → FALSE → add_head(o4, 512).
    m.free_page(512, 4, false).unwrap();
    assert_eq!(m.list(Z, 4, MT_M), &[512]);
    // The direct path bypasses the pcp (count stays 0 — untouched).
    assert_pcp_drained(&m);
    assert_eq!(m.pcp().free_count, 0, "the direct path — no commit");
}

// --- P6: the direct path WITH an o4 buddy → the merge to o5. ---

#[test]
fn runtime_free_direct_o4_merge() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    m.push_tail(Z, 4, MT_M, 528).unwrap();
    // W(512, 4): split → one piece (512, order 4): buddy 528 found
    // (order 4 < 9 → buddy_mt = mt); del_pfn(o4, 528); combined =
    // 528 & 512 = 512; order 5. Loop: buddy 512^32 = 544 at o5 —
    // empty → break. to_tail: higher = 544 & 512 = 512; check 512^64
    // = 576 at o6 — empty → FALSE → add_head(o5, 512).
    m.free_page(512, 4, false).unwrap();
    assert_eq!(m.list(Z, 5, MT_M), &[512]);
    assert_eq!(m.len(Z, 4, MT_M), 0, "the buddy merged away");
}

// --- P7: split_large_buddy's pageblock cap (order 10 → two o9
// pieces → the cross-piece merge to o10). ---

#[test]
fn runtime_free_split_pageblock_cap_o10() {
    let mut m = runtime_model();
    // Pageblocks 2 ([1024,1536)) + 3 ([1536,2048)) — MOVABLE.
    m.seed_pageblock_mt(1024, MIGRATE_MOVABLE).unwrap();
    m.seed_pageblock_mt(1536, MIGRATE_MOVABLE).unwrap();
    // W(1024, 10): direct; end = 1024+1024 = 2048; order 10 > 9 → cap
    // 9. Piece 1 [1024,1536): mt = pb2 = MOVABLE; buddy = 1024 ^ 512
    // = 1536 — o9 empty → break; to_tail: order 9 >= 9 → FALSE
    // (short-circuit); add_head(o9, 1024). Piece 2 [1536,2048): mt =
    // pb3 = MOVABLE; buddy = 1536 ^ 512 = 1024 — FOUND (o9 = [1024]);
    // the guard: order 9 >= 9 → buddy_mt = get_pfnblock_migratetype
    // (1024) = pb2 = MOVABLE == mt → no break; del_pfn(o9, 1024);
    // combined = 1024 & 1536 = 1024; order 10 → the loop exits;
    // to_tail FALSE; add_head(o10, 1024).
    m.free_page(1024, 10, false).unwrap();
    assert_eq!(m.list(Z, 10, MT_M), &[1024]);
    assert_eq!(m.len(Z, 9, MT_M), 0, "the pieces merged to o10");
    assert_pcp_drained(&m);
}

// --- P8a: the LRU wiring — mark → W(marked) → the counter decrements. ---

#[test]
fn runtime_free_lru_marked_unmarks() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // The consumer-era mark (the X-record analogue — folio_add_lru).
    m.mark_page_lru(600).unwrap();
    // W(600, 0, true): prepare's PAGE_FLAGS_CHECK_AT_PREP clear (⊇
    // PG_lru — :1432) → the model's conditional unmark: the counter
    // pb1 1 → 0 (the pfn_in_free_block scan passes — 600 not free).
    m.free_page(600, 0, true).unwrap();
    assert_eq!(m.list(Z, 0, MT_M), &[600]);
    // The counter observable: prep_move's num_movable (the slice's
    // page_has_movable_ops-always-false reduction — the count IS the
    // PageLRU pages) = 0 (the unmark landed).
    let (_, num_free, num_movable) = m.prep_move_freepages_block(Z, 600).unwrap();
    assert_eq!(num_free, 1, "the o0 block @600");
    assert_eq!(num_movable, 0, "the mark was cleared at free");
}

// --- P8b: W(marked) without the mark → LruNotMarked fail-loud. ---

#[test]
fn runtime_free_lru_unmarked_fail_loud() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // No mark — the caller claims one → the counter-only table's
    // detectable case (pb1 counter 0) → fail-loud.
    assert_eq!(m.free_page(600, 0, true), Err(AllocError::LruNotMarked));
    // The state untouched by the failure (the prepare precedes the
    // commit — no list mutation).
    assert_eq!(m.len(Z, 0, MT_M), 0);
    assert_pcp_drained(&m);
}

// --- P9: the double-free fail-loud (FreeOnFreePage). ---

#[test]
fn runtime_free_on_free_page_fail_loud() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // The o1 block @600 covers [600, 604).
    m.push_tail(Z, 1, MT_M, 600).unwrap();
    // The INTERIOR pfn (601) and the HEAD (600) — both covered →
    // the put_page_testzero analogue (the refcount-0 page never
    // reaches the free path) → fail-loud.
    assert_eq!(m.free_page(601, 0, false), Err(AllocError::FreeOnFreePage));
    assert_eq!(m.free_page(600, 0, false), Err(AllocError::FreeOnFreePage));
    // The state untouched.
    assert_eq!(m.list(Z, 1, MT_M), &[600]);
}

// --- P10: the zone lookup fail-loud (ZoneOutOfRange). ---

#[test]
fn runtime_free_zone_out_of_range() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // 5000 ≥ 4096 (the span end) → no zone.
    assert_eq!(m.free_page(5000, 0, false), Err(AllocError::ZoneOutOfRange));
    // The unpopulated-zone default (no set_zone_range) → every
    // lookup fails (the free model's zone_of precedent).
    let mut empty = BuddyAllocModel::new();
    assert_eq!(
        empty.free_page(600, 0, false),
        Err(AllocError::ZoneOutOfRange)
    );
}

// --- P11: the free_high state-only landing (M-B.12a resolution 3 —
// the drain-1 bound under consecutive high-order frees). ---

#[test]
fn runtime_free_free_high_state_only() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // W(600, 1): order 1 ∈ 1..=3 → the free_high computation:
    // free_count(0) >= batch(1) + high_min/2(0) = 1? NO → free_high
    // false; flags |= PREV. free_count += 2 → 2. to_free = 1 (high <
    // batch). Drain 1 → __free_one_page(600, 1, MOVABLE): buddy 602 —
    // o1 empty → break; to_tail: check 604 at o2 — empty → FALSE →
    // add_head(o1, 600).
    m.free_page(600, 1, false).unwrap();
    assert_eq!(m.list(Z, 1, MT_M), &[600]);
    // W(608, 1): free_high = free_count(2) >= 1 ✓ && PREV ✓ &&
    // !FREE_HIGH_BATCH ✓ → TRUE. to_free = min(count 2, 32) = 2 —
    // BUT: batched = min(2, batch 1) = 1 → bulk drains ONE page
    // (608 — the just-committed); to_free -= 1 → 1; pcp->count == 0
    // → BREAK (the resolution-3 bound: the net effect identical —
    // ONE page to buddy regardless of the flags).
    m.free_page(608, 1, false).unwrap();
    // 608: buddy 610 — o1 = [600] — not found → break; to_tail:
    // higher = 610 & 608 = 608; check 608^4 = 612 at o2 — empty →
    // FALSE → add_head(o1, 608) → [608, 600].
    assert_eq!(m.list(Z, 1, MT_M), &[608, 600]);
    assert_pcp_drained(&m);
    // The state-only fields: free_count 2+2 = 4; PREV set (BIT(0) —
    // mmzone.h:843); FREE_HIGH_BATCH never (the cache-info setup —
    // out of slice); alloc_factor 0 >> 1 >> 1 = 0.
    assert_eq!(m.pcp().free_count, 4);
    assert_eq!(m.pcp().flags, 0b1, "PCPF_PREV_FREE_HIGH_ORDER");
    assert_eq!(m.pcp().alloc_factor, 0);
}

// --- P12: the conservation across a W sequence (Σ listed += Σ 2^order). ---

#[test]
fn runtime_free_conservation_sequence() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // The seed: o3 @704 (8 pages — [704, 712)).
    m.push_tail(Z, 3, MT_M, 704).unwrap();
    let before = listed_total(&m);
    assert_eq!(before, 8);
    // W(600, 0) → o0 = [600] (+1): buddy 601 — none; to_tail check
    // 602 at o1 — none → FALSE → add_head.
    m.free_page(600, 0, false).unwrap();
    // W(620, 2) → o2 = [620] (+4): pcp (pindex 7); free_high false
    // (PREV unset — the order-0 record left it unset); drain 1 →
    // buddy 616 — none; to_tail check 608 at o3 = [704] — not found
    // → FALSE → add_head.
    m.free_page(620, 2, false).unwrap();
    // W(750, 1) → o1 = [750] (+2): free_high TRUE (free_count 5 ≥ 1
    // && PREV set) → to_free = 2 — the drain-1 bound (count == 0
    // break); buddy 748 — none; to_tail check 744 at o2 = [620] —
    // not found → FALSE → add_head.
    m.free_page(750, 1, false).unwrap();
    // Σ listed = 8 + 1 + 4 + 2 = 15 (the freed blocks returned —
    // the merge never lost a page).
    assert_eq!(listed_total(&m), 15);
    assert_pcp_drained(&m);
    assert_eq!(m.pcp().free_count, 1 + 4 + 2);
}

// --- P13: the cross-mt merge + change_pageblock_range (the buddy
// type match — :1011-1018). ---

#[test]
fn runtime_free_cross_mt_change_pageblock_range() {
    let mut m = runtime_model();
    // pb2 = UNMOVABLE; pb3 = MOVABLE; pb4 = MOVABLE.
    m.seed_pageblock_mt(1024, MIGRATE_UNMOVABLE).unwrap();
    m.seed_pageblock_mt(1536, MIGRATE_MOVABLE).unwrap();
    m.seed_pageblock_mt(2048, MIGRATE_MOVABLE).unwrap();
    // The o9/MT_U block @1024 (pb2's range — [1024, 1536)).
    m.push_tail(Z, 9, MT_U, 1024).unwrap();
    // W(1536, 10): direct; end = 1536+1024 = 2560; cap 9.
    // Piece 1 [1536,2048): mt = pb3 = MOVABLE; buddy = 1536 ^ 512 =
    // 1024 — FOUND in o9/MT_U (found_mt = MT_U); the guard: order 9
    // >= 9 → buddy_mt = get_pfnblock_migratetype(1024) = pb2 =
    // UNMOVABLE; mt(M) != buddy_mt(U) BUT both mergeable (< PCPTYPES)
    // → NO break; del_pfn(o9, MT_U, 1024); buddy_mt(U) != mt(M) →
    // change_pageblock_range(1024, 9, MOVABLE) → pb2 = MOVABLE;
    // combined = 1024 & 1536 = 1024; order 10 → exit; to_tail FALSE →
    // add_head(o10, MOVABLE, 1024).
    // Piece 2 [2048,2560): mt = pb4 = MOVABLE; buddy = 2048 ^ 512 =
    // 2560 — o9 empty → break; to_tail FALSE → add_head(o9, MOVABLE,
    // 2048).
    m.free_page(1536, 10, false).unwrap();
    assert_eq!(m.list(Z, 10, MT_M), &[1024], "the combined o10 block");
    assert_eq!(m.list(Z, 9, MT_M), &[2048], "piece 2 — MOVABLE list");
    assert_eq!(m.len(Z, 9, MT_U), 0, "the buddy left the MT_U list");
    // change_pageblock_range observable: pb2's mt MOVED (U → M).
    assert_eq!(
        m.get_pfnblock_migratetype(1024),
        MIGRATE_MOVABLE,
        "the buddy type match moved pb2"
    );
    assert_pcp_drained(&m);
}

// --- P14: the D21 runtime-owner loop — W returns a block the alloc
// side can re-allocate. ---

#[test]
fn runtime_free_realloc_loop() {
    let mut m = runtime_model();
    seed_pb1(&mut m, MIGRATE_MOVABLE);
    // W(600, 0) → o0 = [600] (P1's derivation).
    m.free_page(600, 0, false).unwrap();
    assert_eq!(m.list(Z, 0, MT_M), &[600]);
    // The alloc side: rmqueue_smallest(o0) → the o0 HEAD = 600
    // (page_del_and_expand at order 0 — no expand).
    let page = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(page, Some(600), "the freed block re-allocates");
    assert_eq!(m.len(Z, 0, MT_M), 0);
}

// ---------------------------------------------------------------------------
// M-B.12e — the .bss compaction pins (new_zero + init_boot_pageset). The
// compaction moves the ~1.4 MiB model from .data (new()'s baked boot
// pageset, batch=1 NON-ZERO → breaks the zero-fold) back to .bss
// (new_zero()'s all-zero pcp → zero-foldable; the entry code's explicit
// clear zeroes it) with the pageset applied at RUNTIME (init_boot_
// pageset). These pins prove the compaction is BEHAVIOR-PRESERVING:
// new_zero()+init == new() (the pageset state) AND the pcp path's
// drain-1 bound is identical (the payload's actual usage).
// ---------------------------------------------------------------------------

// --- P15: new_zero()'s pcp is ALL ZERO (the .bss-foldable property —
// the const initializer has no non-zero byte). ---

#[test]
fn new_zero_pcp_all_zero() {
    let m = BuddyAllocModel::new_zero();
    let p = m.pcp();
    // The pageset fields zeroed (new() sets high_min=high_max=0 +
    // batch=1; new_zero() zeroes batch too → all-zero pcp).
    assert_eq!(p.high_min, 0, "new_zero: high_min zero");
    assert_eq!(p.high_max, 0, "new_zero: high_max zero");
    assert_eq!(p.batch, 0, "new_zero: batch zero (the .bss-fold key)");
    // The rest of the pcp is zero (as in new()).
    assert_eq!(p.count, 0);
    assert_eq!(p.high, 0);
    assert_eq!(p.flags, 0);
    assert_eq!(p.alloc_factor, 0);
    assert_eq!(p.free_count, 0);
    for i in 0..p.lists.len() {
        assert!(p.list_empty(i), "new_zero: pcp list {i} non-empty");
    }
    // The model body is zero too (new_zero reuses new()'s array init).
    assert_eq!(m.len(Z, 0, MT_M), 0);
}

// --- P16: init_boot_pageset() applies the D19 pageset at runtime
// (batch=1, high_min=high_max=0 — page_alloc.c:6080-6082). ---

#[test]
fn init_boot_pageset_applies() {
    let mut m = BuddyAllocModel::new_zero();
    // Before init: batch=0 (the all-zero pcp).
    assert_eq!(m.pcp().batch, 0);
    m.init_boot_pageset();
    // After: the boot pageset.
    let p = m.pcp();
    assert_eq!(
        p.batch, 1,
        "init_boot_pageset: batch=1 (BOOT_PAGESET_BATCH)"
    );
    assert_eq!(p.high_min, 0, "init_boot_pageset: high_min=0");
    assert_eq!(p.high_max, 0, "init_boot_pageset: high_max=0");
}

// --- P17: new_zero() + init_boot_pageset() == new() (the pageset
// state — the compaction is behavior-preserving at the state level). ---

#[test]
fn new_zero_plus_init_equals_new() {
    let zeroed_init = {
        let mut m = BuddyAllocModel::new_zero();
        m.init_boot_pageset();
        m
    };
    let fresh = BuddyAllocModel::new();
    let (a, b) = (zeroed_init.pcp(), fresh.pcp());
    // The pageset fields match (the only difference between the two
    // constructors is the pageset; everything else is zero in both).
    assert_eq!(a.batch, b.batch, "batch: new_zero+init == new");
    assert_eq!(a.high_min, b.high_min);
    assert_eq!(a.high_max, b.high_max);
    assert_eq!(a.count, b.count);
    assert_eq!(a.high, b.high);
    assert_eq!(a.flags, b.flags);
    assert_eq!(a.alloc_factor, b.alloc_factor);
    assert_eq!(a.free_count, b.free_count);
    for i in 0..a.lists.len() {
        assert_eq!(a.lens[i], b.lens[i], "pcp list {i} length");
        assert_eq!(a.lists[i], b.lists[i], "pcp list {i} contents");
    }
}

// --- P18: the pcp path's drain-1 bound is IDENTICAL between
// new_zero()+init and new() (the payload's actual usage — the runtime
// free's net effect per W record). ---

#[test]
fn compaction_drain_one_identical() {
    // The D21 loop shape (B1 corpus): W(600, 0) over a MOVABLE-seeded
    // zone → the pcp commit + drain-1 → the block returns to buddy.
    let run = |mut m: BuddyAllocModel| {
        m.set_zone_range(Z, 0, 4096).unwrap();
        seed_pb1(&mut m, MIGRATE_MOVABLE);
        m.free_page(600, 0, false).unwrap();
        // The drain-1 bound: the pcp is empty after the W (the commit
        // + immediate drain-1 — count 0, lists empty).
        let drained = m.pcp().count == 0 && (0..m.pcp().lists.len()).all(|i| m.pcp().list_empty(i));
        (m.list(Z, 0, MT_M).to_vec(), drained)
    };
    let mut zeroed = BuddyAllocModel::new_zero();
    zeroed.init_boot_pageset();
    let fresh = BuddyAllocModel::new();
    let (lz, dz) = run(zeroed);
    let (lf, df) = run(fresh);
    // Identical list state + identical drain.
    assert_eq!(lz, lf, "the freed block list: new_zero+init == new");
    assert!(dz, "new_zero+init: drain-1 bound holds");
    assert!(df, "new: drain-1 bound holds");
    assert_eq!(lz, &[600], "the o0 list = [600] (P1 derivation)");
}

// ---------------------------------------------------------------------------
// F.1 (2026-12-19 functional track) — the initrd release contract.
// free_reserved_pages (page_alloc.c:6543-6558, order 0) per page:
// set_page_count(0) + ClearPageReserved + __free_frozen_pages(page, 0,
// FPI_NONE) — the model's free_page(pfn, 0, lru=false). The initrd pages
// were RESERVED at boot-free time (M-B.11): this free is their first
// freelist entry. The payload's mb45f legs (AGENTS.md 2026-12-19: the
// functional gate inspects STATE) pin here as the host contract.
// ---------------------------------------------------------------------------

#[test]
fn initrd_free_membership_coalescing_and_reuse() {
    let mut m = BuddyAllocModel::new();
    m.set_zone_range(Z, 0, 4096).unwrap();
    // One pageblock [2048, 2560) MOVABLE — the extent lives there.
    m.seed_pageblock_mt(2048, MIGRATE_MOVABLE).unwrap();

    // The extent: 4 contiguous pages, pageblock-aligned run (the
    // coalescing to ONE o2 block is the deterministic expectation —
    // the merge pair order is pinned by expand/free precedents).
    let extent = [2048u64, 2049, 2050, 2051];
    let listed_sum = |m: &BuddyAllocModel| -> u64 {
        let mut s = 0u64;
        for z in 0..MAX_NR_ZONES {
            for o in 0..NR_PAGE_ORDERS {
                for mt in 0..MIGRATE_TYPES {
                    s += (m.len(z, o, mt) as u64) << o;
                }
            }
        }
        s
    };

    for (i, &p) in extent.iter().enumerate() {
        assert!(!m.pfn_in_buddy(p), "reserved at boot: {p} not free yet");
        m.free_page(p, 0, false).unwrap();
        // Gate 1 (payload panic_model_initrd_free_state): the freed
        // page is discoverable — head or coalesced interior.
        assert!(m.pfn_in_buddy(p), "freed page {p} entered the buddy");
        // Gate 2 (mb12_conservation): Σ listed == freed-so-far.
        assert_eq!(listed_sum(&m), (i as u64) + 1, "conservation at {p}");
        // Gate 3 (mb12_pcp_structure): the drain-1 pass-through.
        assert_pcp_drained(&m);
    }
    // The coalescing result: ONE o2 block at the aligned base, the
    // lower lists emptied by the merges.
    assert_eq!(m.list(Z, 2, MT_M), &[2048], "4-run coalesced to o2");
    assert_eq!(m.len(Z, 0, MT_M), 0);
    assert_eq!(m.len(Z, 1, MT_M), 0);

    // Gate 4 (the payload reusability probe): the cell ALLOCATES —
    // rmqueue_smallest pops from this exact cell. The head of the o2
    // list is 2048; expand(2048, 0, 2) allocates the low half and
    // re-adds 2050 (o1) + 2049 (o0) to the heads (the P1 order —
    // expand_o2_to_o0's pinned shape).
    let pop = m.rmqueue_smallest(Z, 0, MIGRATE_MOVABLE).unwrap();
    assert_eq!(pop, Some(2048));
    assert!(extent.contains(&pop.unwrap()));
    assert_eq!(m.list(Z, 1, MT_M), &[2050]);
    assert_eq!(m.list(Z, 0, MT_M), &[2049]);
    // ...and returns it (net-zero — the payload's probe close): the
    // two low-order halves re-merge up to the original o2 block.
    m.free_page(2048, 0, false).unwrap();
    assert_eq!(m.list(Z, 2, MT_M), &[2048], "the probe round-trip closes");
    assert_eq!(listed_sum(&m), 4, "conservation net-zero");
    assert_pcp_drained(&m);

    // The double-free guard (the FreeOnFreePage leg): a second free
    // of an already-buddy page fails loud, never silently corrupts.
    assert_eq!(m.free_page(2048, 0, false), Err(AllocError::FreeOnFreePage));
}
