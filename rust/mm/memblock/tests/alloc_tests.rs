// SPDX-License-Identifier: GPL-2.0-only
//! Host-side tests for the memblock ALLOCATION subset (M-B.7). Design note:
//! docs/design/x86-memory-slice.md §3.6.
//!
//! Expectations are hand-derived from the frozen baseline algorithms
//! (mm/memblock.c:1365-1441 `__next_mem_range_rev`, :269-291
//! `__memblock_find_range_top_down`, :308-328 `memblock_find_in_range_node`,
//! :1559-1610 `memblock_alloc_range_nid`, :988-1005 `memblock_phys_free`,
//! arch/x86/mm/init.c:517-527 `pfn_range_is_mapped`) — each test cites the
//! rule it pins. The C-oracle differential leg (M-B.7c) is the independent
//! evidence; these tests pin the transcription.

use memblock::alloc::{
    alloc_range, find_in_range_node, find_range_top_down, highest_region_end,
    phys_free, range_is_mapped_model, FreeRangesRev, SMP_CACHE_BYTES,
};
use memblock::{Region, RegionList};

/// Golden `-m 2048` memory geometry (design §3.5): regions
/// [(0x1000, 0x9fc00), (0x100000, 0x7ffdf000)] as (start, END) pairs;
/// Σ pages = 158 + 523999 = 524157.
fn golden_memory() -> RegionList {
    let mut m = RegionList::new();
    m.add(0x1000, 0x9fc00 - 0x1000).unwrap();
    m.add(0x100000, 0x7ffdf000 - 0x100000).unwrap();
    m
}

/// Golden-ish reserved state: 64K-low (setup.c:819) + a kernel-image span.
fn golden_reserved() -> RegionList {
    let mut r = RegionList::new();
    r.add(0, 0x10000).unwrap();
    r.add(0x100000, 0x22000).unwrap(); // image at 0x100000, 136K span
    r
}

fn collect(mut it: FreeRangesRev<'_>) -> Vec<(u64, u64)> {
    let mut v = Vec::new();
    while let Some(x) = it.next() {
        v.push(x);
    }
    v
}

// ---------------------------------------------------------------------------
// FreeRangesRev — literal transcription of __next_mem_range_rev
// (memblock.c:1365-1441).
// ---------------------------------------------------------------------------

#[test]
fn free_ranges_rev_golden_shape() {
    // memory: A=[0x1000,0x9fc00), B=[0x100000,0x7ffdf000);
    // reserved: [0,0x10000), [0x100000,0x122000).
    // Free = A minus 64K-low = [0x10000,0x9fc00); B minus image =
    // [0x122000,0x7ffdf000). Descending order (memblock.c:1383 idx_a
    // descending; gaps idx_b descending :1406).
    let mem = golden_memory();
    let res = golden_reserved();
    let got = collect(FreeRangesRev::new(&mem, &res));
    assert_eq!(got, vec![(0x122000, 0x7ffdf000), (0x10000, 0x9fc00)]);
}

#[test]
fn free_ranges_rev_straddling_reservation() {
    // One reservation straddling the gap between two memory regions:
    // memory [0x1000,0x2000) + [0x3000,0x4000); reserved [0x1800,0x3800).
    // Free = [0x1000,0x1800) + [0x3800,0x4000); descending.
    // Pins the lockstep advance rule (memblock.c:1430-1433): the spanning
    // reservation is consumed by the FIRST (highest) memory region's walk
    // (idx_b-- on `m_start < r_start`), and the lower region sees the
    // spanning reservation's head via the idx_b=0 gap [0, res[0].base).
    let mut mem = RegionList::new();
    mem.add(0x1000, 0x1000).unwrap();
    mem.add(0x3000, 0x1000).unwrap();
    let mut res = RegionList::new();
    res.add(0x1800, 0x2000).unwrap();
    let got = collect(FreeRangesRev::new(&mem, &res));
    assert_eq!(got, vec![(0x3800, 0x4000), (0x1000, 0x1800)]);
}

#[test]
fn free_ranges_rev_empty_reserved_yields_whole_regions() {
    // type_b empty: idx_b starts at 0 (memblock.c:1377); the gap [0, MAX)
    // intersects every region wholly (:1411-1414, :1423-1429).
    let mut mem = RegionList::new();
    mem.add(0x1000, 0x1000).unwrap();
    mem.add(0x3000, 0x1000).unwrap();
    let res = RegionList::new();
    let got = collect(FreeRangesRev::new(&mem, &res));
    assert_eq!(got, vec![(0x3000, 0x4000), (0x1000, 0x2000)]);
}

#[test]
fn free_ranges_rev_empty_memory() {
    // idx_a = cnt-1 = -1 → the outer loop never runs (memblock.c:1375,1381).
    let mem = RegionList::new();
    let mut res = RegionList::new();
    res.add(0x1000, 0x1000).unwrap();
    assert_eq!(collect(FreeRangesRev::new(&mem, &res)), vec![]);
}

#[test]
fn free_ranges_rev_fully_covered_memory() {
    // Every memory region covered by reservations → no yields (the
    // intersections are empty; :1420-1427).
    let mut mem = RegionList::new();
    mem.add(0x1000, 0x2000).unwrap();
    let mut res = RegionList::new();
    res.add(0, 0x10000).unwrap(); // covers [0x1000,0x3000) entirely
    assert_eq!(collect(FreeRangesRev::new(&mem, &res)), vec![]);
}

#[test]
fn free_ranges_rev_multiple_reservations_one_region() {
    // memory [0x1000, 0x9000); reserved [0x2000,0x3000) + [0x5000,0x6000).
    // Free = [0x1000,0x2000) + [0x3000,0x5000) + [0x6000,0x9000);
    // descending. Pins the inner idx_b-- walk across several gaps of one
    // memory region (memblock.c:1406-1437).
    let mut mem = RegionList::new();
    mem.add(0x1000, 0x8000).unwrap();
    let mut res = RegionList::new();
    res.add(0x2000, 0x1000).unwrap();
    res.add(0x5000, 0x1000).unwrap();
    let got = collect(FreeRangesRev::new(&mem, &res));
    assert_eq!(
        got,
        vec![(0x6000, 0x9000), (0x3000, 0x5000), (0x1000, 0x2000)]
    );
}

#[test]
fn free_ranges_boundary_sampling_cross_check() {
    // Independent consistency check of the descending iterator (in the
    // spirit of the `covers` oracle in memblock_tests.rs): compute the free
    // SET by boundary sampling — every consecutive pair of region boundary
    // points is entirely inside or outside each list — and compare the
    // interval structure against the iterator (reversed).
    let mem = golden_memory();
    let res = golden_reserved();
    let mut points: Vec<u64> = vec![0];
    for r in mem.iter().chain(res.iter()) {
        points.push(r.base);
        points.push(r.end());
    }
    points.sort_unstable();
    points.dedup();
    let mut free: Vec<(u64, u64)> = Vec::new();
    for w in points.windows(2) {
        let (s, e) = (w[0], w[1]);
        let in_mem = mem.iter().any(|r| s >= r.base && e <= r.end());
        let in_res = res.iter().any(|r| s >= r.base && e <= r.end());
        if in_mem && !in_res {
            if let Some(last) = free.last_mut() {
                if last.1 == s {
                    last.1 = e;
                    continue;
                }
            }
            free.push((s, e));
        }
    }
    let mut desc = collect(FreeRangesRev::new(&mem, &res));
    desc.reverse();
    assert_eq!(free, desc);
}

// ---------------------------------------------------------------------------
// find_range_top_down — __memblock_find_range_top_down (memblock.c:269-291).
// ---------------------------------------------------------------------------

#[test]
fn find_top_down_picks_highest_slot() {
    // Golden geometry; top free range [0x122000, 0x7ffdf000):
    // cand = round_down(0x7ffdf000 - 0x1000, 0x1000) = 0x7ffde000
    // >= this_start 0x122000 → accepted (:285-287).
    let mem = golden_memory();
    let res = golden_reserved();
    let got = find_range_top_down(&mem, &res, 0x1000, 0x7ffdf000, 0x1000, 0x1000);
    assert_eq!(got, 0x7ffde000);
}

#[test]
fn find_top_down_skips_undersized_top_range() {
    // Top free range [0x100000, 0x100800) is 0x800 < size 0x1000:
    // this_end - size = 0x100800 - 0x1000 = 0xff800 → cand = round_down
    // (0xff800, 0x1000) = 0xff000 < this_start 0x100000 → REJECTED (the
    // slot [0xff000, 0x100000) lies below the free range — the acceptance
    // test `cand >= this_start` (:286-287) is what rejects it). The walk
    // continues to the next (lower) free range [0x1000, 0x2000): cand =
    // round_down(0x1000, 0x1000) = 0x1000 >= 0x1000 → accepted → 0x1000.
    let mut mem = RegionList::new();
    mem.add(0x1000, 0x1000).unwrap();
    mem.add(0x100000, 0x800).unwrap();
    let res = RegionList::new();
    let got = find_range_top_down(&mem, &res, 0, 0x200000, 0x1000, 0x1000);
    assert_eq!(got, 0x1000);
}

#[test]
fn find_top_down_faithful_end_lt_size_skip() {
    // The C compares the CLAMPED END ADDRESS against the SIZE
    // (:282-283 `if (this_end < size) continue;`) — odd but faithful. A free
    // range whose clamped end is numerically below `size` is skipped.
    // memory [0x1000, 0x1500) (non-page-aligned end — memblock ranges need
    // not be page-aligned), size 0x2000: this_end = 0x1500 < 0x2000 →
    // skip → no other range → 0.
    let mut mem = RegionList::new();
    mem.add(0x1000, 0x500).unwrap();
    let res = RegionList::new();
    let got = find_range_top_down(&mem, &res, 0x1000, 0x100000, 0x2000, 0x1000);
    assert_eq!(got, 0);
}

#[test]
fn find_top_down_alignment_rounding() {
    // cand = round_down(this_end - size, align) (math.h:29-35, power-of-2
    // multiples). memory [0x1000, 0x6800), size 0x100 → this_end - size =
    // 0x6700: align 0x4000 → 0x4000; align 0x2000 → 0x6000. Distinct
    // results pin the rounding.
    let mut mem = RegionList::new();
    mem.add(0x1000, 0x5800).unwrap();
    let res = RegionList::new();
    let a4 = find_range_top_down(&mem, &res, 0, 0x100000, 0x100, 0x4000);
    let a2 = find_range_top_down(&mem, &res, 0, 0x100000, 0x100, 0x2000);
    assert_eq!(a4, 0x4000);
    assert_eq!(a2, 0x6000);
}

// ---------------------------------------------------------------------------
// find_in_range_node — memblock.c:308-333 (start/end normalization + policy).
// ---------------------------------------------------------------------------

#[test]
fn find_in_range_node_avoids_first_page() {
    // memblock.c:319: start = max(start, PAGE_SIZE) ("avoid allocating
    // the first page"). Free range [0x100, 0x1000): WITHOUT the clamp a
    // candidate at 0xf00 (the first page's tail) would be accepted; WITH
    // it, this_start = 0x1000 → cand = round_down(0x1000 - 0x100, 0x100) =
    // 0xf00 < 0x1000 → rejected → 0.
    let mut mem = RegionList::new();
    mem.add(0x100, 0xf00).unwrap();
    let res = RegionList::new();
    let got = find_in_range_node(&mem, &res, 0x100, 0x100, 0, 0x100000);
    assert_eq!(got, 0);
    // The same shape with a range that CAN fit above the first page:
    // [0x100, 0x2000): this_start = 0x1000, this_end = 0x2000; cand =
    // round_down(0x1f00, 0x100) = 0x1f00 >= 0x1000 → 0x1f00.
    let mut mem2 = RegionList::new();
    mem2.add(0x100, 0x1f00).unwrap();
    let got2 = find_in_range_node(&mem2, &res, 0x100, 0x100, 0, 0x100000);
    assert_eq!(got2, 0x1f00);
}

#[test]
fn find_in_range_node_end_below_start_normalizes() {
    // memblock.c:320: end = max(start, end) — an inverted range yields an
    // empty clamped window → 0 (no panic, no wrap).
    let mem = golden_memory();
    let res = golden_reserved();
    let got = find_in_range_node(&mem, &res, 0x1000, 0x1000, 0x2000, 0x1000);
    assert_eq!(got, 0);
}

// ---------------------------------------------------------------------------
// alloc_range — memblock_alloc_range_nid slice (memblock.c:1559-1610,
// 1624-1634): find + reserve-on-success.
// ---------------------------------------------------------------------------

#[test]
fn alloc_range_top_down_sequence_and_reserve() {
    // Golden geometry; two successive 4K allocations (PAGE_SIZE align —
    // the relocate_initrd call shape, setup.c:328-329). Each success
    // RESERVES the found range (memblock.c:1587 → :1007-1016), shrinking
    // the top free range → the second allocation lands one page lower.
    // The two reservations are ADJACENT and share flags/node → the
    // baseline's memblock_merge_regions (memblock.c:535-562) merges them
    // into one region — mirrored by RegionList's union-merge (region.rs
    // doc): cnt grows by 1, not 2; covered size is identical.
    let mem = golden_memory();
    let mut res = golden_reserved();
    let end = highest_region_end(&mem); // model bound (design §3.6 decision 2)
    assert_eq!(end, 0x7ffdf000);
    let a1 = alloc_range(&mem, &mut res, 0x1000, 0x1000, 0, end);
    assert_eq!(a1, 0x7ffde000);
    let a2 = alloc_range(&mem, &mut res, 0x1000, 0x1000, 0, end);
    assert_eq!(a2, 0x7ffdd000);
    assert_eq!(res.cnt(), 3); // 64K-low + image + MERGED top pair
    assert!(res.iter().any(|r| *r == Region::new(0x7ffdd000, 0x2000)));
}

#[test]
fn alloc_range_no_free_space_returns_zero() {
    // All memory covered by reservations → find returns 0 → alloc returns 0
    // (the relocate_initrd panic decision point, setup.c:330-332 — the
    // slice models the DECISION; the panic emission is a recorded
    // deviation, design §3.6 decision 5).
    let mut mem = RegionList::new();
    mem.add(0x1000, 0x1000).unwrap();
    let mut res = RegionList::new();
    res.add(0, 0x10000).unwrap(); // covers [0x1000,0x2000)
    let got = alloc_range(&mem, &mut res, 0x1000, 0x1000, 0, 0x100000);
    assert_eq!(got, 0);
}

#[test]
fn alloc_range_reserve_failure_returns_zero() {
    // The found range exists, but the reserved list is at capacity →
    // RegionList::add fails (NoRoom; no resize — recorded out-of-slice) →
    // the baseline's __memblock_reserve returns -ENOMEM → the NUMA fallback
    // and MIRROR retry are skipped for this call shape → returns 0
    // (memblock.c:1587-1602). The failed add must NOT mutate the list.
    let mut mem = RegionList::new();
    mem.add(0x1000000, 0x1000).unwrap();
    let mut res = RegionList::new();
    for i in 0..memblock::MEMBLOCK_MAX_REGIONS {
        // disjoint, non-adjacent: no merge
        res.add(0x10000 * (i as u64 + 1), 0x100).unwrap();
    }
    assert_eq!(res.cnt(), memblock::MEMBLOCK_MAX_REGIONS);
    let got = alloc_range(&mem, &mut res, 0x1000, 0x1000, 0, 0x2000000);
    assert_eq!(got, 0);
    assert_eq!(res.cnt(), memblock::MEMBLOCK_MAX_REGIONS); // unmutated
}

#[test]
fn alloc_range_align_zero_uses_smp_cache_bytes() {
    // memblock.c:1578-1582: !align → align = SMP_CACHE_BYTES (64; the
    // dump_stack() is not modeled — recorded). memory [0x1000, 0x2040):
    // size 0x100 → this_end - size = 0x1f40; align 64 → cand 0x1f40
    // (0x1f40 = 64*125, already aligned); align 0x1000 would give 0x1000.
    // Distinct results pin the fallback constant.
    let mut mem = RegionList::new();
    mem.add(0x1000, 0x1040).unwrap();
    let mut res = RegionList::new();
    let got = alloc_range(&mem, &mut res, 0x100, 0, 0, 0x100000);
    assert_eq!(got, 0x1f40);
    assert_eq!(SMP_CACHE_BYTES, 64);
}

// ---------------------------------------------------------------------------
// phys_free — memblock_phys_free early-boot branch (memblock.c:988-1005).
// ---------------------------------------------------------------------------

#[test]
fn phys_free_excision_and_split() {
    // memblock_remove_range (:872-885) = isolate (split straddling regions
    // at the boundaries) + remove contained regions.
    let mut res = RegionList::new();
    res.add(0x100000, 0x20000).unwrap(); // [0x100000, 0x120000)
    // Excise the MIDDLE [0x108000, 0x118000): splits the region on both
    // sides.
    phys_free(&mut res, 0x108000, 0x10000);
    assert_eq!(res.cnt(), 2);
    assert!(res.iter().any(|r| *r == Region::new(0x100000, 0x8000)));
    assert!(res.iter().any(|r| *r == Region::new(0x118000, 0x8000)));
    // Excise [0x104000, 0x124000): swallows the head of the first fragment
    // (keeps [0x100000, 0x104000)) and the whole second region.
    phys_free(&mut res, 0x104000, 0x20000);
    assert_eq!(res.cnt(), 1);
    assert!(res.iter().any(|r| *r == Region::new(0x100000, 0x4000)));
}

#[test]
fn phys_free_golden_initrd_extent() {
    // The relocate flow (setup.c:389): after relocating, the OLD initrd
    // reservation is freed. Golden-ish: initrd reserved extent
    // [0x7ffcf000, PAGE_ALIGN(0x7ffcf000 + 1697)) = [0x7ffcf000, 0x7ffd0000)
    // inside a larger reserved region.
    let mut res = RegionList::new();
    res.add(0x7ffc0000, 0x20000).unwrap(); // [0x7ffc0000, 0x7ffe0000)
    phys_free(&mut res, 0x7ffcf000, 0x1000);
    // Splits into [0x7ffc0000, 0x7ffcf000) (0xf000) + [0x7ffd0000,
    // 0x7ffe0000) (0x10000).
    assert_eq!(res.cnt(), 2);
    assert!(res.iter().any(|r| *r == Region::new(0x7ffc0000, 0xf000)));
    assert!(res.iter().any(|r| *r == Region::new(0x7ffd0000, 0x10000)));
    // Freeing a range with NO intersection is a no-op.
    let cnt_before = res.cnt();
    phys_free(&mut res, 0x1000, 0x1000);
    assert_eq!(res.cnt(), cnt_before);
}

// ---------------------------------------------------------------------------
// The recorded slice MODELS (design §3.6 decisions 1-2).
// ---------------------------------------------------------------------------

#[test]
fn range_is_mapped_model_golden_and_boundaries() {
    // Decision 1: ∃ ONE memory region R with pfn_down(R.base) <= start_pfn
    // && end_pfn <= pfn_down(R.end()) (init.c:522-523 exclusive-end
    // containment convention).
    let mem = golden_memory();
    // Golden initrd: image pfn 0x7ffcf, end pfn 0x7ffd0 (design §3.5 RAMDISK
    // line): inside region B → EASY path.
    assert!(range_is_mapped_model(&mem, 0x7ffcf, 0x7ffd0));
    // Initrd ending exactly at region B's end pfn: 0x7ffdf <= 0x7ffdf →
    // contained (the baseline's exclusive-end convention).
    assert!(range_is_mapped_model(&mem, 0x7ffcf, 0x7ffdf));
    // Initrd straddling the A/B gap (gap = pfns [0x9f, 0x100)): inside no
    // SINGLE region → hard path. (A: 0x105 <= 0x9f fails; B: 0x100 <= 0x95
    // fails.)
    assert!(!range_is_mapped_model(&mem, 0x95, 0x105));
    // Initrd inside region A: [0x1000, 0x9fc00) → pfns [1, 0x9f].
    assert!(range_is_mapped_model(&mem, 0x10, 0x50));
    // Below region A: pfn_down(0x1000) = 1 <= 0 fails → not mapped.
    assert!(!range_is_mapped_model(&mem, 0x0, 0x1));
    // Empty memory → never mapped.
    let empty = RegionList::new();
    assert!(!range_is_mapped_model(&empty, 0x10, 0x20));
}

#[test]
fn highest_region_end_model_bound() {
    // Decision 2: the alloc bound PFN_PHYS(max_pfn_mapped) is modeled as
    // the exclusive end of the highest memory region (init.c:510 code-
    // authoritative max; the setup.c:64-65 "above 4 GB" comment is stale).
    assert_eq!(highest_region_end(&golden_memory()), 0x7ffdf000);
    assert_eq!(highest_region_end(&RegionList::new()), 0);
}
#[test]
fn phys_free_returns_the_extent_to_free_space() {
    // F.1 (2026-12-19) — the payload's managed-count identity gate
    // (mb45f: base_after == base_before + freed) rests on this
    // contract: after memblock_remove_range the extent is genuinely
    // back in the free space — a find over exactly the extent window
    // goes 0 (no space) -> the window base (the whole 4 KiB found),
    // and the list's byte total shrinks by exactly the requested
    // size (the delta the payload asserts).
    let mut mem = RegionList::new();
    mem.add(0, 0x8000_0000).unwrap(); // the -m 2048 RAM region
    let mut res = RegionList::new();
    res.add(0, 0x1_0000).unwrap(); // 64K low
    res.add(0x7ffcf000, 0x1000).unwrap(); // the RAMDISK entry
    // Reserved: the exact window yields nothing.
    assert_eq!(
        find_range_top_down(&mem, &res, 0x7ffcf000, 0x7ffd0000, 0x1000, 0x1000),
        0
    );
    let before: u64 = res.iter().map(|r| r.size).sum();
    phys_free(&mut res, 0x7ffcf000, 0x1000);
    let after: u64 = res.iter().map(|r| r.size).sum();
    assert_eq!(before - after, 0x1000, "the byte delta is exact");
    assert_eq!(
        find_range_top_down(&mem, &res, 0x7ffcf000, 0x7ffd0000, 0x1000, 0x1000),
        0x7ffcf000,
        "the extent is allocatable space again"
    );
}
