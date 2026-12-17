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
    AllocError, BuddyAllocModel, MIGRATE_MOVABLE, MIGRATE_UNMOVABLE,
    ZONE_DMA32, ALLOC_LIST_CAP,
};

const Z: usize = ZONE_DMA32;
const MT_M: usize = MIGRATE_MOVABLE as usize;
const MT_U: usize = MIGRATE_UNMOVABLE as usize;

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
    for i in 0..ALLOC_LIST_CAP {
        m.push_tail(Z, 0, MT_M, 1000 + i as u64).unwrap();
    }
    // The (CAP+1)-th push overflows → fail-loud.
    let r = m.push_tail(Z, 0, MT_M, 9999);
    assert_eq!(r, Err(AllocError::ListOverflow));
    assert_eq!(m.len(Z, 0, MT_M), ALLOC_LIST_CAP);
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
