// SPDX-License-Identifier: GPL-2.0-only
//! Host-side differential + edge-case tests for the memblock subset
//! (M-B.5c). Design note: docs/design/x86-memory-slice.md §3.5/§4.
//!
//! These verify the region-list model against hand-derived expectations and
//! an independent coverage oracle, plus the `e820__memblock_setup` ingestion
//! bridge and the exact golden `-m 2048` physpages derivation (524157).

use memblock::{
    ingest_e820_table, pfn_down, pfn_up, Region, RegionList, MEMBLOCK_MAX_REGIONS,
};

/// Independent coverage oracle: a region list covers byte `p` iff `p` lies
/// in some `[base, base+size)`. Used to check `add`/`remove` semantics by
/// membership rather than by list structure (a genuinely independent check).
fn covers(list: &RegionList, p: u64) -> bool {
    list.iter().any(|r| p >= r.base && p < r.base.wrapping_add(r.size))
}

#[test]
fn add_empty_and_zero() {
    let mut m = RegionList::new();
    assert!(m.is_empty());
    assert_eq!(m.cnt(), 0);
    // size == 0 is a no-op (memblock.c:620-621).
    assert!(m.add(0x1000, 0).is_ok());
    assert!(m.is_empty());
    // first add seeds the list (memblock.c:623-633).
    assert!(m.add(0x1000, 0x2000).is_ok());
    assert_eq!(m.cnt(), 1);
    assert_eq!(m.get(0), Some(Region::new(0x1000, 0x2000)));
}

#[test]
fn add_disjoint_sorted() {
    let mut m = RegionList::new();
    m.add(0x3000, 0x1000).unwrap();
    m.add(0x1000, 0x1000).unwrap(); // inserts before
    m.add(0x5000, 0x1000).unwrap(); // appends after
    let v: Vec<_> = m.iter().map(|r| (r.base, r.size)).collect();
    assert_eq!(v, vec![(0x1000, 0x1000), (0x3000, 0x1000), (0x5000, 0x1000)]);
}

#[test]
fn add_contiguous_merges() {
    let mut m = RegionList::new();
    m.add(0x1000, 0x1000).unwrap();
    m.add(0x2000, 0x1000).unwrap(); // contiguous with [0x1000,0x2000)
    assert_eq!(m.cnt(), 1);
    assert_eq!(m.get(0), Some(Region::new(0x1000, 0x2000)));
}

#[test]
fn add_overlap_does_not_shrink_existing() {
    // memblock_add_range: "overlaps don't affect already existing regions"
    // (memblock.c:602-605). The union is what matters.
    let mut m = RegionList::new();
    m.add(0x0, 0x1000).unwrap();
    m.add(0x800, 0x1000).unwrap(); // overlaps [0x800,0x1000)
    // union = [0, 0x1800)
    assert_eq!(m.cnt(), 1);
    assert_eq!(m.get(0), Some(Region::new(0x0, 0x1800)));
    assert!(covers(&m, 0) && covers(&m, 0x17ff));
    assert!(!covers(&m, 0x1800));
}

#[test]
fn add_bridge_merges_three() {
    let mut m = RegionList::new();
    m.add(0x0, 0x1000).unwrap();
    m.add(0x3000, 0x1000).unwrap();
    m.add(0x1000, 0x2000).unwrap(); // bridges the two
    assert_eq!(m.cnt(), 1);
    assert_eq!(m.get(0), Some(Region::new(0x0, 0x4000)));
}

#[test]
fn add_span_multiple_existing() {
    // The new range spans (and creates gaps around) several existing
    // regions. Baseline splits it into gap portions; this crate's
    // insert+union-merge must converge to the same minimal cover.
    let mut m = RegionList::new();
    m.add(0x1000, 0x1000).unwrap(); // [0x1000,0x2000)
    m.add(0x3000, 0x1000).unwrap(); // [0x3000,0x4000)
    m.add(0x5000, 0x1000).unwrap(); // [0x5000,0x6000)
    m.add(0x0, 0x6000).unwrap(); // [0,0x6000) spans all
    assert_eq!(m.cnt(), 1);
    assert_eq!(m.get(0), Some(Region::new(0x0, 0x6000)));
}

#[test]
fn add_subsumed_is_noop() {
    let mut m = RegionList::new();
    m.add(0x0, 0x3000).unwrap();
    m.add(0x800, 0x1000).unwrap(); // entirely inside
    assert_eq!(m.cnt(), 1);
    assert_eq!(m.get(0), Some(Region::new(0x0, 0x3000)));
}

#[test]
fn add_isolated_in_gap_increments() {
    let mut m = RegionList::new();
    m.add(0x0, 0x1000).unwrap();
    m.add(0x3000, 0x1000).unwrap();
    m.add(0x1500, 0x500).unwrap(); // isolated in the gap
    assert_eq!(m.cnt(), 3);
    let v: Vec<_> = m.iter().map(|r| (r.base, r.size)).collect();
    assert_eq!(v, vec![(0x0, 0x1000), (0x1500, 0x500), (0x3000, 0x1000)]);
}

#[test]
fn add_randomized_membership_equivalence() {
    // Differential vs the independent coverage oracle: add a pseudorandom
    // sequence of intervals (deterministic LCG), then assert the list covers
    // exactly the union of the added intervals at every sampled byte.
    let mut m = RegionList::new();
    let mut intervals: Vec<(u64, u64)> = Vec::new();
    let mut state: u64 = 0x12345678;
    let mut next = move || {
        // xorshift64*
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        state.wrapping_mul(0x2545f4914f6cdd1d)
    };
    for _ in 0..200 {
        let base = (next() % 0x10000) & !0xf;
        let size = (next() % 0x2000) | 1; // nonzero
        if m.add(base, size).is_ok() {
            intervals.push((base, size));
        }
    }
    // membership equivalence at sampled points
    let mut p: u64 = 0;
    while p < 0x10000 {
        let in_list = covers(&m, p);
        let in_union = intervals.iter().any(|&(b, s)| p >= b && p < b.wrapping_add(s));
        assert_eq!(in_list, in_union, "coverage mismatch at {:#x}", p);
        p += 7; // sample (prime stride)
    }
    // list must be sorted + disjoint + minimal
    let mut prev_end = 0u64;
    for (i, r) in m.iter().enumerate() {
        if i > 0 {
            assert!(r.base >= prev_end, "unsorted/overlapping at {}", i);
            assert!(r.base > prev_end, "non-minimal (contiguous) at {}", i);
        }
        prev_end = r.base.wrapping_add(r.size);
    }
}

#[test]
fn remove_fully_covered_and_straddle() {
    let mut m = RegionList::new();
    m.add(0x0, 0x1000).unwrap();
    m.add(0x2000, 0x1000).unwrap();
    m.add(0x4000, 0x1000).unwrap();
    // excise [0x1800, 0x4800): drops [0x2000,0x3000) entirely, splits
    // [0x0,0x1000)? no (ends 0x1000 < 0x1800, untouched), splits nothing of
    // [0x4000,0x5000) except its head.
    m.remove(0x1800, 0x3000).unwrap();
    let v: Vec<_> = m.iter().map(|r| (r.base, r.size)).collect();
    // [0x0,0x1000) kept; [0x2000,0x3000) dropped; [0x4000,0x5000) -> [0x4800,0x5000)
    assert_eq!(v, vec![(0x0, 0x1000), (0x4800, 0x800)]);
}

/// M-B.7c differential-found defect regression: region splits into TWO
/// fragments inside one remove() and the write index catches up to the
/// read index. The pre-fix single-pass reconstruction clobbered unread
/// slots (three identical fragments); the two-phase port
/// (memblock_isolate_range mechanics, memblock.c:812-870) is in-place
/// safe by construction. This is the exact scenario corpus entry
/// `hard-initrd-in-64k` exercises via phys_free (setup.c:389).
#[test]
fn remove_split_clobber_regression() {
    let mut m = RegionList::new();
    m.add(0x0, 0x10000).unwrap(); // [0,0x10000)
    m.add(0x100000, 0x22000).unwrap(); // [0x100000,0x122000)
    m.add(0x7ffde000, 0x1000).unwrap(); // [0x7ffde000,0x7ffdf000)
    // excise [0x800,0x2000): splits the first region from below.
    m.remove(0x800, 0x1800).unwrap();
    let v: Vec<_> = m.iter().map(|r| (r.base, r.size)).collect();
    assert_eq!(
        v,
        vec![
            (0x0, 0x800),
            (0x2000, 0xE000),
            (0x100000, 0x22000),
            (0x7ffde000, 0x1000)
        ]
    );
}

#[test]
fn remove_straddle_split() {
    let mut m = RegionList::new();
    m.add(0x0, 0x4000).unwrap(); // [0,0x4000)
    m.remove(0x1000, 0x1000).unwrap(); // excise middle -> [0,0x1000) + [0x2000,0x4000)
    let v: Vec<_> = m.iter().map(|r| (r.base, r.size)).collect();
    assert_eq!(v, vec![(0x0, 0x1000), (0x2000, 0x2000)]);
}

#[test]
fn page_count_granularity() {
    let mut m = RegionList::new();
    // page-aligned region
    m.add(0x1000, 0x3000).unwrap(); // [0x1000,0x4000) = pages 1,2,3 = 3
    assert_eq!(m.page_count(), 3);
    // sub-page edges dropped (PFN_UP start / PFN_DOWN end)
    let mut m2 = RegionList::new();
    m2.add(0x1500, 0x100).unwrap(); // [0x1500,0x1600): pfn_up=1, pfn_down=1 -> 0
    assert_eq!(m2.page_count(), 0);
    let mut m3 = RegionList::new();
    m3.add(0x800, 0x1000).unwrap(); // [0x800,0x1800): pfn_up=1, pfn_down=1 -> 0
    assert_eq!(m3.page_count(), 0);
    let mut m4 = RegionList::new();
    m4.add(0x800, 0x1800).unwrap(); // [0x800,0x2000): pfn_up=1, pfn_down=2 -> 1
    assert_eq!(m4.page_count(), 1);
}

#[test]
fn pfn_helpers() {
    assert_eq!(pfn_up(0), 0);
    assert_eq!(pfn_up(1), 1);
    assert_eq!(pfn_up(0xfff), 1);
    assert_eq!(pfn_up(0x1000), 1);
    assert_eq!(pfn_up(0x1001), 2);
    assert_eq!(pfn_down(0xfff), 0);
    assert_eq!(pfn_down(0x1000), 1);
    assert_eq!(pfn_down(0x1fff), 1);
}

#[test]
fn intersect_page_count_64k_low() {
    // The golden -m 2048 geometry: memory = page-0-trimmed RAM regions;
    // reserved includes the 64K low reserve [0, 0x10000). The reserved
    // portion inside memory is [0x1000, 0x10000) = 15 pages.
    let mut memory = RegionList::new();
    memory.add(0x1000, 0x9ec00).unwrap(); // [0x1000, 0x9fc00)
    memory.add(0x100000, 0x7FEDF000).unwrap(); // [0x100000, 0x7ffdf000)
    let mut reserved = RegionList::new();
    reserved.add(0, 0x10000).unwrap(); // [0, 0x10000)
    assert_eq!(reserved.intersect_page_count(&memory), 15);
}

#[test]
fn golden_m2048_physpages() {
    // EXACT golden differential: -m 2048 QEMU map, page-0 trimmed.
    // memory regions = [(0x1000, 0x9fc00), (0x100000, 0x7ffdf000)] as
    // [base, end); physpages must equal 524157 = 2096628K / 4 (golden
    // "Memory: .../2096628K"). See design note §3.5.
    let mut memory = RegionList::new();
    // e820 entries are (addr, size): A addr=0x1000 size=0x9ec00, B
    // addr=0x100000 size=0x7FEDF000.
    memory.add(0x1000, 0x9ec00).unwrap();
    memory.add(0x100000, 0x7FEDF000).unwrap();
    assert_eq!(memory.page_count(), 524157);
    // node range [pfn 1, pfn 0x7ffdf) — the Initmem line bounds.
    let min_base = memory.iter().map(|r| r.base).min().unwrap();
    let max_end = memory.iter().map(|r| r.base + r.size).max().unwrap();
    assert_eq!(pfn_up(min_base), 1);
    assert_eq!(pfn_down(max_end), 0x7ffdf);
    assert_eq!(pfn_down(max_end) - pfn_up(min_base), 524254); // node span
}

#[test]
fn ingest_e820_types() {
    use e820::E820Entry;
    // RAM -> memory.add; SOFT_RESERVED -> reserved.add (and NOT memory);
    // RESERVED/ACPI/etc -> skipped.
    let table = [
        E820Entry { addr: 0x1000, size: 0x9ec00, r#type: 1 }, // RAM
        E820Entry { addr: 0x9fc00, size: 0x400, r#type: 2 }, // RESERVED (skip)
        E820Entry { addr: 0xe0000, size: 0x1000, r#type: 0xefffffff }, // SOFT_RES
        E820Entry { addr: 0x100000, size: 0x7FEDF000, r#type: 1 }, // RAM
        E820Entry { addr: 0x7ffdf000, size: 0x1000, r#type: 3 }, // ACPI (skip)
    ];
    let mut memory = RegionList::new();
    let mut reserved = RegionList::new();
    let added = ingest_e820_table(&table, &mut memory, &mut reserved).unwrap();
    assert_eq!(added, 2); // two RAM entries
    assert_eq!(memory.cnt(), 2);
    assert_eq!(memory.page_count(), 524157);
    // SOFT_RESERVED reserved
    assert_eq!(reserved.cnt(), 1);
    assert_eq!(reserved.get(0), Some(Region::new(0xe0000, 0x1000)));
    // SOFT_RESERVED must NOT be in memory
    assert!(!covers(&memory, 0xe0000));
}

#[test]
fn noroom_error() {
    // Fill the list to capacity with disjoint regions, then one more add
    // must report NoRoom (no resize — recorded out-of-slice).
    let mut m = RegionList::new();
    let mut base = 0x1000u64;
    let mut filled = 0;
    while m.add(base, 0x1000).is_ok() {
        filled += 1;
        base = base.wrapping_add(0x2000); // leave a gap so they stay disjoint
        if filled > MEMBLOCK_MAX_REGIONS + 2 {
            break;
        }
    }
    assert_eq!(filled, MEMBLOCK_MAX_REGIONS);
    assert_eq!(m.cnt(), MEMBLOCK_MAX_REGIONS);
    // next disjoint add has no room
    let r = m.add(base, 0x1000);
    assert!(r.is_err());
}

#[test]
fn total_size_matches_sum() {
    let mut m = RegionList::new();
    m.add(0x1000, 0x2000).unwrap();
    m.add(0x4000, 0x3000).unwrap();
    assert_eq!(m.total_size(), 0x5000);
}