// SPDX-License-Identifier: GPL-2.0-only
//! M-B.22c host battery: the vmap_area ALLOCATION path —
//! find_vmap_lowest_match (:1586-1648), the fit/clip family
//! (:1698-1846), __alloc_vmap_area (:1855-1888), alloc_vmap_area
//! (:2045-2172) and free_vmap_area (:1893-1909). The decisive guard is
//! the BRUTE-FORCE first-fit cross-check of the augmented walk in
//! EVERY fuzz state (design §7); hand-derived pins cover the fit-type
//! matrix, the adjust rule and the overflow/notifier legs.

use vmalloc::vmap_alloc::{
    align_up, FitType, VmapAlloc, EBUSY, EINVAL, ENOENT, ENOMEM, ERANGE, GFP_KERNEL, GFP_NOWAIT,
    PAGE_SIZE, VMALLOC_SIZE_L4, VMALLOC_START_L4,
};

const VMS: u64 = VMALLOC_START_L4;
const VME: u64 = VMS + VMALLOC_SIZE_L4;
const P: u64 = PAGE_SIZE;

type A = VmapAlloc<48, 4, 4>;

fn fresh() -> A {
    A::new(VMS, VME)
}

fn init4() -> A {
    let mut a = fresh();
    a.set_node_layer(4, 65536);
    a.vmap_initialized = true;
    a
}

fn free_ids(a: &A) -> Vec<(u64, u64)> {
    let mut v = Vec::new();
    a.walk_free_tree(&mut |id| {
        v.push((a.areas[id as usize].va_start, a.areas[id as usize].va_end))
    });
    v
}

fn busy_ids(a: &A, n: usize) -> Vec<(u64, u64)> {
    let mut v = Vec::new();
    a.walk_busy_tree(n, &mut |id| {
        v.push((a.areas[id as usize].va_start, a.areas[id as usize].va_end))
    });
    v
}

/// The brute-force first fit over the free tree in va_start order
/// (the C find_vmap_lowest_match's CONTRACT: the lowest placement
/// satisfying is_within_this_va — areas are non-overlapping, so the
/// placement is monotone and the first fit IS the lowest).
fn brute_lowest(a: &A, size: u64, align: u64, vstart: u64) -> Option<(u32, u64)> {
    let mut ids = Vec::new();
    a.walk_free_tree(&mut |id| ids.push(id));
    for id in ids {
        let ar = &a.areas[id as usize];
        let nva = if ar.va_start > vstart {
            align_up(ar.va_start, align)
        } else {
            align_up(vstart, align)
        };
        if nva.wrapping_add(size) < nva || nva < vstart {
            continue;
        }
        if nva + size <= ar.va_end {
            return Some((id, nva));
        }
    }
    None
}

/// The full-state invariant suite: free-tree in-order + disjointness,
/// the subtree_max consistency, the busy disjointness, the
/// cross-container membership uniqueness.
fn check_invariants(a: &A, where_: &str) {
    // Free tree: in-order + disjoint + subtree consistency.
    let mut prev_end: Option<u64> = None;
    let mut ids: Vec<u32> = Vec::new();
    a.walk_free_tree(&mut |id| {
        let ar = &a.areas[id as usize];
        if let Some(pe) = prev_end {
            assert!(pe <= ar.va_start, "free disjoint/ordered: {where_}");
        }
        prev_end = Some(ar.va_end);
        ids.push(id);
    });
    for &id in &ids {
        let l = a.free_tree.child(id, true);
        let r = a.free_tree.child(id, false);
        let mut m = a.areas[id as usize].va_end - a.areas[id as usize].va_start;
        if l != u32::MAX >> 2 {
            m = m.max(a.store.subtree[l as usize]);
        }
        if r != u32::MAX >> 2 {
            m = m.max(a.store.subtree[r as usize]);
        }
        assert_eq!(
            a.store.subtree[id as usize], m,
            "subtree consistency {id}: {where_}"
        );
    }
    // Busy trees: disjoint per node.
    let nr = a.nr_vmap_nodes as usize;
    for n in 0..nr {
        let mut pe: Option<u64> = None;
        for (s, e) in busy_ids(a, n) {
            if let Some(x) = pe {
                assert!(x <= s, "busy disjoint n{n}: {where_}");
            }
            pe = Some(e);
        }
    }
    // Membership uniqueness across every container.
    let mut seen = std::collections::HashSet::new();
    let mut touch = |id: u32, cont: &str| {
        assert!(seen.insert(id), "area {id} in {} twice: {where_}", cont);
    };
    a.walk_free_tree(&mut |id| touch(id, "free"));
    for n in 0..nr {
        a.walk_busy_tree(n, &mut |id| touch(id, "busy"));
        a.walk_lazy_tree(n, &mut |id| touch(id, "lazy"));
        for i in 0..vmalloc::MAX_VA_SIZE_PAGES {
            a.walk_pool(n, i, &mut |id| touch(id, "pool"));
        }
    }
    for slot in a.ne_fit_preload.iter().flatten() {
        touch(*slot, "preload");
    }
}

// -- classify_va_fit_type (:1698-1722) --

#[test]
fn fit_type_matrix() {
    let mut a = fresh();
    let id = a.alloc_va(100, 200).unwrap();
    assert_eq!(a.classify_va_fit_type(id, 100, 100), FitType::FlFit);
    assert_eq!(a.classify_va_fit_type(id, 100, 50), FitType::LeFit);
    assert_eq!(a.classify_va_fit_type(id, 150, 50), FitType::ReFit);
    assert_eq!(a.classify_va_fit_type(id, 120, 60), FitType::NeFit);
    assert_eq!(a.classify_va_fit_type(id, 99, 100), FitType::NothingFit);
    assert_eq!(a.classify_va_fit_type(id, 150, 60), FitType::NothingFit);
    assert_eq!(a.classify_va_fit_type(id, 90, 200), FitType::NothingFit);
}

// -- va_clip (:1725-1822) --

#[test]
fn clip_fl_unlinks_and_frees() {
    let mut a = fresh();
    let id = a.seed_free_area(0x1000, 0x2000);
    assert!(a.va_clip(0, id, 0x1000, 0x1000).is_ok());
    assert!(free_ids(&a).is_empty(), "FL removes the area");
    assert_eq!(a.cache.n_free, 1, "FL kmem_cache_frees it (:1741)");
    check_invariants(&a, "clip FL");
}

#[test]
fn clip_le_re_shift_and_recompute() {
    let mut a = fresh();
    let id = a.seed_free_area(0, 4 * P);
    // LE: [0,4P) clip [0,P) → [P,4P).
    a.va_clip(0, id, 0, P).unwrap();
    assert_eq!(free_ids(&a), vec![(P, 4 * P)]);
    assert_eq!(a.store.scalar[id as usize], 3 * P, "the scalar sync");
    assert_eq!(a.store.subtree[id as usize], 3 * P, "the propagate");
    assert_eq!(a.cache.n_free, 0);
    // RE: [P,4P) clip [3P,4P) → [P,3P).
    a.va_clip(0, id, 3 * P, P).unwrap();
    assert_eq!(free_ids(&a), vec![(P, 3 * P)]);
    check_invariants(&a, "clip LE/RE");
}

#[test]
fn clip_ne_consumes_preload_or_allocs() {
    // The preload-consumed leg.
    let mut a = fresh();
    let id = a.seed_free_area(0, 4 * P);
    let lva = a.alloc_va(0, 0).unwrap(); // the preloaded object
    a.ne_fit_preload[0] = Some(lva);
    a.va_clip(0, id, P, 2 * P).unwrap(); // carve [P,3P)
                                         // lva = [0,P), va = [3P,4P).
    assert_eq!(free_ids(&a), vec![(0, P), (3 * P, 4 * P)]);
    assert_eq!(a.ne_fit_preload[0], None, "xchg'd to NULL (:1790)");
    assert_eq!(a.cache.n_alloc, 2, "no new object was needed");
    check_invariants(&a, "clip NE preload");

    // The GFP_NOWAIT fallback leg: a fresh object from the cache.
    let mut a = fresh();
    let id = a.seed_free_area(0, 4 * P);
    a.va_clip(0, id, P, 2 * P).unwrap();
    assert_eq!(free_ids(&a), vec![(0, P), (3 * P, 4 * P)]);
    assert_eq!(a.cache.n_alloc, 2);

    // The fallback ENOMEM leg: the tree is UNTOUCHED.
    let mut a = fresh();
    let id = a.seed_free_area(0, 4 * P);
    a.cache.fail_knob = 1;
    assert_eq!(a.va_clip(0, id, P, 2 * P), Err(ENOMEM));
    assert_eq!(free_ids(&a), vec![(0, 4 * P)], "untouched");
    assert_eq!(a.cache.n_fail, 1);
}

// -- va_alloc (:1825-1846) + __alloc_vmap_area (:1855-1888) --

#[test]
fn va_alloc_alignment_and_erange() {
    let mut a = fresh();
    let id = a.seed_free_area(VMS, VMS + 4 * P);
    // The aligned position: vstart VMS, align 2P.
    let nva = a.va_alloc(0, id, 2 * P, 2 * P, VMS, VME).unwrap();
    assert_eq!(nva, VMS);
    assert_eq!(free_ids(&a), vec![(VMS + 2 * P, VMS + 4 * P)]);
    // A fresh instance for the -ERANGE leg.
    let mut a = fresh();
    let id = a.seed_free_area(VMS, VMS + 4 * P);
    assert_eq!(a.va_alloc(0, id, 4 * P, P, VMS, VMS + 3 * P), Err(ERANGE));
    // vstart ahead of va_start: the ALIGN comes from VSTART (the C
    // :1831-1834 branch).
    let mut a = fresh();
    let id = a.seed_free_area(VMS, VMS + 8 * P);
    let nva = a.va_alloc(0, id, P, 2 * P, VMS + P, VME).unwrap();
    assert_eq!(nva, align_up(VMS + P, 2 * P));
}

#[test]
fn adjust_search_size_rule_pins() {
    // align > PAGE && (vend - vstart) == size → NO adjust → fits.
    let mut a = fresh();
    a.vmap_initialized = true;
    a.set_node_layer(1, 1);
    a.seed_free_area(VMS, VMS + 2 * P);
    let r = a.__alloc_vmap_area(0, 2 * P, 2 * P, VMS, VMS + 2 * P);
    assert_eq!(r, Ok(VMS), "the exact-range leg skips the adjust");
    // align <= PAGE_SIZE → no adjust (fits).
    let mut a = fresh();
    a.vmap_initialized = true;
    a.set_node_layer(1, 1);
    a.seed_free_area(VMS, VMS + 2 * P);
    let r = a.__alloc_vmap_area(0, 2 * P, P, VMS, VME);
    assert_eq!(r, Ok(VMS));
    // The adjust is OBSERVABLE only through the descent pruning (the
    // SELF-match never consults length): the fit [VMS, VMS+3P) lives
    // in the LEFT subtree of root [VMS+4P, VMS+5P) — subtree max 3P
    // lies in [size 2P, length 2P+2P-1). Seed root-first so the wide
    // area becomes the left child.
    let mut a = fresh();
    let root_id = a.seed_free_area(VMS + 4 * P, VMS + 5 * P);
    let left_id = a.seed_free_area(VMS, VMS + 3 * P);
    assert_eq!(a.free_tree.root(), root_id, "the crafted shape");
    assert_eq!(a.free_tree.child(root_id, true), left_id);
    // adjust TRUE (align 2P, vend VME ≠ size): length 4P-1 > 3P → the
    // subtree is pruned, the self-fit fails → nothing found.
    assert_eq!(
        a.find_vmap_lowest_match(2 * P, 2 * P, VMS, true),
        None,
        "the adjust prunes the left subtree"
    );
    // adjust FALSE: the descent enters the subtree and finds the fit.
    assert_eq!(
        a.find_vmap_lowest_match(2 * P, 2 * P, VMS, false),
        Some(left_id)
    );
    assert_eq!(a.__alloc_vmap_area(0, 2 * P, 2 * P, VMS, VME), Err(ENOENT));
}

#[test]
fn lowest_match_cross_check_crafted() {
    // A crafted two-area tree + a vstart forcing past the first.
    let mut a = fresh();
    a.seed_free_area(0, 2 * P);
    a.seed_free_area(4 * P, 5 * P);
    for &(size, align, vstart) in &[
        (P, P, 0u64),
        (P, P, 4 * P),
        (P, P, 2 * P),
        (P, P, 5 * P),
        (2 * P, P, 0),
        (2 * P, P, 3 * P),
    ] {
        for &adjust in &[true, false] {
            let got = a.find_vmap_lowest_match(size, align, vstart, adjust);
            let want = brute_lowest(&a, size, align, vstart);
            // The walk's candidate must match the brute-force first
            // fit WHEN the adjust is irrelevant (align == P) or
            // consistent (adjusted: brute filtered by length).
            if !adjust {
                assert_eq!(
                    got.map(|i| (i, placement(&a, i, size, align, vstart))),
                    want,
                    "size {size} align {align} vstart {vstart}"
                );
            }
        }
    }
}

fn placement(a: &A, id: u32, size: u64, align: u64, vstart: u64) -> u64 {
    let ar = &a.areas[id as usize];
    let nva = if ar.va_start > vstart {
        align_up(ar.va_start, align)
    } else {
        align_up(vstart, align)
    };
    assert!(
        nva.wrapping_add(size) <= ar.va_end,
        "placement does not fit {id}"
    );
    nva
}

// -- alloc_vmap_area (:2045-2172) --

#[test]
fn alloc_validation_and_ebusy() {
    let mut a = fresh();
    // :2060-2062 — size 0, non-page size, non-power align.
    assert_eq!(
        a.alloc_vmap_area(0, 0, P, VMS, VME, GFP_KERNEL, 0),
        Err(EINVAL)
    );
    assert_eq!(
        a.alloc_vmap_area(0, 5000, P, VMS, VME, GFP_KERNEL, 0),
        Err(EINVAL)
    );
    assert_eq!(
        a.alloc_vmap_area(0, P, 3, VMS, VME, GFP_KERNEL, 0),
        Err(EINVAL)
    );
    // :2064 — !vmap_initialized (a is not init'ed).
    assert_eq!(
        a.alloc_vmap_area(0, P, P, VMS, VME, GFP_KERNEL, 0),
        Err(EBUSY)
    );
    assert_eq!(a.cache.n_alloc, 0, "the validation precedes any alloc");
}

#[test]
fn alloc_global_path_single_node() {
    let mut a = fresh();
    a.vmap_initialized = true; // nr = 1 (the single default)
    a.seed_free_area(VMS, VMS + 4 * P);
    let n0 = a.cache.n_alloc;
    let obj = a
        .alloc_vmap_area(0, P, P, VMS, VME, GFP_KERNEL, 0x14)
        .unwrap();
    assert_eq!(a.areas[obj as usize].va_start, VMS);
    assert_eq!(a.areas[obj as usize].va_end, VMS + P);
    // nr = 4 (the default layer): node_alloc MISSES the pool but
    // still returns the ENCODED vn_id (:2022-2023 — C keeps it even
    // on the global-path fallback: `va->flags = flags | vn_id` :2127).
    assert_eq!(a.areas[obj as usize].flags, 0x14 | (1 << 8));
    // The area sits in node 0's busy tree (nr=1 → addr_to_node 0).
    assert_eq!(busy_ids(&a, 0), vec![(VMS, VMS + P)]);
    // The free remainder LE-clipped.
    assert_eq!(free_ids(&a), vec![(VMS + P, VMS + 4 * P)]);
    // Fresh object + the preload fill.
    assert_eq!(a.cache.n_alloc, n0 + 2);
    assert!(a.ne_fit_preload[0].is_some(), "preloaded at the retry leg");
    assert_eq!(a.cond_resched_count, 1, "allow_block → cond_resched");
    check_invariants(&a, "alloc global");
}

#[test]
fn alloc_pool_hit_skips_the_search() {
    let mut a = init4();
    // cpu 5 → node 1. A pool-ready area on node 1 (addr chosen so it
    // belongs to node 1's zone too — irrelevant for the pool, but the
    // busy insert routes by addr: VMS + 65536*1 + 8*VME? keep it
    // inside the vmalloc range: node_of(VMS + 65536) = (base+1)%4).
    let base = a.addr_to_node_id(VMS) as u64;
    let want = 1u64;
    let off = ((want + 4 - base) % 4) * 65536;
    let addr = VMS + off + 4096 * 16;
    let id = a.alloc_va(addr, addr + P).unwrap();
    assert!(a.node_pool_add_va(1, id));
    let n0 = a.cache.n_alloc;
    let f0 = a.free_tree.root();
    let obj = a
        .alloc_vmap_area(5, P, P, VMS, VME, GFP_KERNEL, 0x10)
        .unwrap();
    assert_eq!(obj, id, "the pool area IS the object");
    assert_eq!(
        a.areas[obj as usize].flags,
        0x10 | (2 << 8),
        "va_flags|encoded vn"
    );
    assert_eq!(a.cache.n_alloc, n0, "NO fresh alloc, NO preload");
    assert_eq!(a.free_tree.root(), f0, "the global tree untouched");
    let n = a.addr_to_node(addr);
    assert!(busy_ids(&a, n).contains(&(addr, addr + P)));
    assert!(a.ne_fit_preload.iter().all(|s| s.is_none()));
    check_invariants(&a, "alloc pool hit");
}

#[test]
fn alloc_fresh_enomem() {
    let mut a = init4();
    a.cache.fail_knob = 1; // the fresh kmem_cache_alloc_node fails
    assert_eq!(
        a.alloc_vmap_area(0, P, P, VMS, VME, GFP_KERNEL, 0),
        Err(ENOMEM)
    );
    assert_eq!(a.cache.n_fail, 1);
}

#[test]
fn alloc_nonblock_overflow_fails_fast() {
    let mut a = init4();
    // Empty global heap, NOWAIT (non-blocking): out_free_va path.
    let obj_res = a.alloc_vmap_area(0, P, P, VMS, VME, GFP_NOWAIT, 0);
    assert_eq!(obj_res, Err(EBUSY));
    assert_eq!(a.reclaim_seam_count, 0, "no reclaim without blocking");
    assert_eq!(a.notifier_count, 0);
    assert_eq!(a.pr_warn_count, 0, "GFP_NOWAIT carries NOWARN");
    assert_eq!(a.cache.n_free, 1, "the object went back (:2170)");
    assert_eq!(a.cond_resched_count, 0, "non-blocking: no resched");
}

#[test]
fn alloc_block_overflow_full_legs() {
    let mut a = init4();
    // Empty heap, GFP_KERNEL: retry → overflow (seam) → retry →
    // notifier (0) → pr_warn → EBUSY.
    assert_eq!(
        a.alloc_vmap_area(0, P, P, VMS, VME, GFP_KERNEL, 0),
        Err(EBUSY)
    );
    assert_eq!(a.reclaim_seam_count, 1);
    assert_eq!(a.notifier_count, 1);
    assert_eq!(a.pr_warn_count, 1, "GFP_KERNEL has no NOWARN");
    assert_eq!(a.cache.n_free, 1);
    assert_eq!(a.cond_resched_count, 2, "two search legs");
}

#[test]
fn alloc_overflow_recovers_via_reclaim_inject() {
    let mut a = init4();
    a.seam_inject = Some((VMS + P, VMS + 3 * P)); // the purge "freed" a hole
    let obj = a.alloc_vmap_area(0, P, P, VMS, VME, GFP_KERNEL, 0).unwrap();
    // The inject landed on the FIRST overflow; the retry searched the
    // injected [VMS+P, VMS+3P) → the placement is VMS+P.
    assert_eq!(a.areas[obj as usize].va_start, VMS + P);
    assert_eq!(a.reclaim_seam_count, 1);
    assert_eq!(a.notifier_count, 0);
    check_invariants(&a, "overflow recovery");
}

#[test]
fn alloc_overflow_notifier_recovers() {
    let mut a = init4();
    // The reclaim frees nothing; the notifier reports freed > 0 — the
    // retry fails again and the SECOND overflow's seam frees the hole.
    a.notifier_freed = 1;
    a.seam_inject_at = 2;
    a.seam_inject = Some((VMS + 8 * P, VMS + 9 * P));
    let obj = a.alloc_vmap_area(0, P, P, VMS, VME, GFP_KERNEL, 0).unwrap();
    assert_eq!(a.areas[obj as usize].va_start, VMS + 8 * P);
    assert_eq!(a.reclaim_seam_count, 2);
    assert_eq!(a.notifier_count, 1, "consumed on the first overflow pass");
}

// -- free_vmap_area (:1893-1909) --

#[test]
fn free_merges_adjacent_globaly() {
    let mut a = fresh();
    a.vmap_initialized = true;
    a.seed_free_area(VMS, VMS + 4 * P);
    let obj = a
        .alloc_vmap_area(0, 2 * P, P, VMS, VME, GFP_KERNEL, 0)
        .unwrap();
    assert_eq!(a.areas[obj as usize].va_start, VMS);
    assert_eq!(busy_ids(&a, 0), vec![(VMS, VMS + 2 * P)]);
    a.free_vmap_area(obj);
    // The forward merge (:1490-1502) absorbs obj: the free heap is
    // ONE area again spanning [VMS, VMS+4P).
    assert_eq!(free_ids(&a), vec![(VMS, VMS + 4 * P)]);
    assert_eq!(a.cache.n_free, 1, "the absorbed sibling was freed");
    check_invariants(&a, "free merge");
}

// -- the fuzz: the brute-force cross-check in every state --

#[test]
fn alloc_free_fuzz_cross_check() {
    let mut a = init4();
    // Seed a gap-laden global heap (single-node routing: nr=4 pools
    // unused; the busy trees route by addr).
    for i in 0..6u64 {
        a.seed_free_area(VMS + (i * 16 + 2) * P, VMS + (i * 16 + 10) * P);
    }
    let mut seed: u64 = 0xDEADBEEFCAFEBABE;
    let mut rng = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut busy: Vec<u32> = Vec::new();
    let aligns = [P, 2 * P, 4 * P];
    for it in 0..600 {
        let r = rng() % 100;
        if r < 60 || busy.is_empty() {
            // alloc: probe the search vs brute BEFORE mutating.
            let size = (1 + rng() % 4) * P;
            let align = aligns[(rng() % 3) as usize];
            let vstart = VMS; // the vmalloc bounds (pool path is
                              // nr>1: exercises node_alloc too)
            let adjust = align > P;
            let got = a.find_vmap_lowest_match(size, align, vstart, adjust);
            let want = brute_lowest(&a, size, align, vstart);
            if let Some((wid, wnva)) = want {
                // A brute hit exists; the walk may find it OR (with
                // the adjust) legitimately miss when the adjusted
                // length exceeds the subtree.
                if let Some(gid) = got {
                    let g = placement(&a, gid, size, align, vstart);
                    assert!(
                        a.is_within_this_va(gid, size, align, vstart),
                        "walk returned a non-fitting area it {it}"
                    );
                    let _ = g;
                    if align == P {
                        // adjust FALSE (align == PAGE): the C walk's
                        // contract IS the lowest match — exact.
                        assert_eq!(gid, wid, "lowest-match drift it {it}");
                        let _ = wnva;
                    }
                } else {
                    assert_ne!(align, P, "walk missed an exact-fit match it {it}");
                }
            } else {
                // No fit exists even unadjusted (align==P case) → the
                // walk must find nothing when align == P (the adjust
                // can only shrink the candidate set).
                if align == P {
                    assert!(got.is_none(), "false positive it {it}");
                }
            }
            let cpu = (rng() % 4) as usize;
            let gfp = if rng() % 4 == 0 {
                GFP_NOWAIT
            } else {
                GFP_KERNEL
            };
            // ENOMEM (knob never set here) / EBUSY (overflow-empty)
            // are possible shapes.
            if let Ok(obj) = a.alloc_vmap_area(cpu, size, align, VMS, VME, gfp, 0x10) {
                busy.push(obj);
            }
        } else {
            let k = (rng() as usize) % busy.len();
            let id = busy.remove(k);
            a.free_vmap_area(id);
        }
        check_invariants(&a, &format!("fuzz it {it}"));
    }
    assert_eq!(a.warn_pool_sanity.count, 0);
    assert_eq!(a.warn_encode.count, 0);
    assert_eq!(a.warn_overlap, 0);
    assert!(a.reclaim_seam_count <= 600);
}
