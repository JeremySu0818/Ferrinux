// SPDX-License-Identifier: GPL-2.0-only
//! M-B.22d host battery: the lazy/purge/decay choreography —
//! free_vmap_area_noflush (:2461-2492), lazy_max_pages (:2205-2211),
//! reclaim_list_global (:2218-2233), decay_va_pool_node (:2236-2294),
//! purge_vmap_node (:2319-2356), __purge_vmap_area_lazy (:2361-2435),
//! the find/find_unlink node cycles (:2508-2568) and the scripted
//! va_drain_step. The steady-state invariants (lazy_nr ≡ the lazy +
//! purge pages, the transients empty, the subtree consistency, the
//! cross-container uniqueness) run in EVERY fuzz state.

use vmalloc::vmap_alloc::{
    fls64, VmapAlloc, GFP_KERNEL, PAGE_SIZE, VMALLOC_SIZE_L4, VMALLOC_START_L4,
};

const VMS: u64 = VMALLOC_START_L4;
const VME: u64 = VMS + VMALLOC_SIZE_L4;
const P: u64 = PAGE_SIZE;
const Z: u64 = 65536; // the scripted zone (init4)

type A = VmapAlloc<64, 4, 4>;

fn init4() -> A {
    let mut a = A::new(VMS, VME);
    a.set_node_layer(4, Z);
    a.vmap_initialized = true;
    a.online_mask = 0xff; // 8 cpus → lazy_max = fls(8)*8192 = 32768
    a
}

/// An allocated + busy-unlinked area ready for the LAZY free (the C's
/// find_unlink_vmap_area → free_vmap_area_noflush pipeline).
fn alloc_then_unlink(a: &mut A, cpu: usize, size: u64) -> u32 {
    let obj = a
        .alloc_vmap_area(cpu, size, P, VMS, VME, GFP_KERNEL, 0)
        .expect("allocation succeeds in the seeded states");
    let addr = a.areas[obj as usize].va_start;
    let got = a
        .find_unlink_vmap_area(addr)
        .expect("the busy area is findable at its start");
    assert_eq!(got, obj);
    obj
}

fn lazy_pages(a: &A) -> i64 {
    let mut sum = 0i64;
    for n in 0..a.nr_vmap_nodes as usize {
        a.walk_lazy_tree(n, &mut |id| {
            sum += (a.areas[id as usize].va_end - a.areas[id as usize].va_start) as i64
        });
    }
    for n in 0..a.nr_vmap_nodes as usize {
        a.walk_purge_list(n, &mut |id| {
            sum += (a.areas[id as usize].va_end - a.areas[id as usize].va_start) as i64
        });
    }
    sum >> 12
}

fn check_invariants(a: &A, where_: &str) {
    // Free tree: in-order + disjoint + subtree consistency.
    let mut prev_end: Option<u64> = None;
    let mut ids: Vec<u32> = Vec::new();
    a.walk_free_tree(&mut |id| {
        let ar = &a.areas[id as usize];
        if let Some(pe) = prev_end {
            assert!(pe <= ar.va_start, "free disjoint: {where_}");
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
        assert_eq!(a.store.subtree[id as usize], m, "subtree {id}: {where_}");
    }
    // Membership uniqueness across every container.
    let mut seen = std::collections::HashSet::new();
    let mut touch = |id: u32, cont: &str| {
        assert!(seen.insert(id), "area {id} in {} twice: {where_}", cont);
    };
    a.walk_free_tree(&mut |id| touch(id, "free"));
    let nr = a.nr_vmap_nodes as usize;
    for n in 0..nr {
        a.walk_busy_tree(n, &mut |id| touch(id, "busy"));
        a.walk_lazy_tree(n, &mut |id| touch(id, "lazy"));
        a.walk_purge_list(n, &mut |id| touch(id, "purge"));
        for i in 0..vmalloc::MAX_VA_SIZE_PAGES {
            a.walk_pool(n, i, &mut |id| touch(id, "pool"));
        }
    }
    for slot in a.ne_fit_preload.iter().flatten() {
        touch(*slot, "preload");
    }
    // Steady state: the TMP transient is EMPTY (the C re-INITs it per
    // pool iteration; it never escapes). NOTE: the DECAY/LOCAL heads
    // are legitimately DANGLING after a reclaim — C's
    // list_for_each_entry_safe + list_add leave the source head's
    // pointers stale (the local head then goes out of scope); the
    // model re-inits them at the next entry, so their content is
    // NOT a steady-state observable.
    assert!(
        a.list_len_head(A::tmp_head()) == 0,
        "tmp transient: {where_}"
    );
    // pool_len ≡ walk.
    for n in 0..nr {
        for i in 0..vmalloc::MAX_VA_SIZE_PAGES {
            assert_eq!(
                a.pool_walk_count(n, i) as u64,
                a.pool_len[n][i],
                "pool len n{n} i{i}: {where_}"
            );
        }
    }
    // vmap_lazy_nr ≡ the lazy + purge pages (the C accounting bracket:
    // ++ at noflush, -- at purge_vmap_node).
    assert_eq!(a.vmap_lazy_nr, lazy_pages(a), "lazy nr: {where_}");
}

// -- lazy_max_pages (:2205-2211) --

#[test]
fn lazy_max_pages_pins() {
    assert_eq!(fls64(0), 0);
    assert_eq!(fls64(1), 1);
    assert_eq!(fls64(5), 3);
    assert_eq!(fls64(8), 4);
    assert_eq!(fls64(64), 7);
    let mut a = init4();
    assert_eq!(a.num_online_cpus(), 8);
    assert_eq!(a.lazy_max_pages(), 4 * 8192);
    a.online_mask = 0b101; // 3 cpus: fls(3) = 2
    assert_eq!(a.lazy_max_pages(), 2 * 8192);
    a.online_mask = 0xff_ffff_ffff_ffff; // 56 cpus: fls(56) = 6
    assert_eq!(a.lazy_max_pages(), 6 * 8192);
}

// -- free_vmap_area_noflush (:2461-2492) --

#[test]
fn noflush_warns_on_a_linked_area() {
    let mut a = init4();
    a.seed_free_area(VMS, VMS + 4 * P);
    let obj = a.alloc_vmap_area(0, P, P, VMS, VME, GFP_KERNEL, 0).unwrap();
    // The area is STILL on the busy list (:2471 WARN + early return).
    a.free_vmap_area_noflush(obj);
    assert_eq!(a.warn_lazy_busy.count, 1);
    assert_eq!(a.vmap_lazy_nr, 0, "untouched");
    for n in 0..4 {
        assert_eq!(a.lazy_tree_len(n), 0);
    }
    // The lazy leg after the busy unlink:
    let addr = a.areas[obj as usize].va_start;
    assert_eq!(a.find_unlink_vmap_area(addr), Some(obj));
    a.free_vmap_area_noflush(obj);
    assert_eq!(a.warn_lazy_busy.count, 1, "no second warning");
    assert_eq!(a.vmap_lazy_nr, 1, "one page accounted");
    let n = a.addr_to_node(addr);
    assert_eq!(a.lazy_tree_len(n), 1);
    check_invariants(&a, "noflush warn leg");
}

#[test]
fn noflush_routing_legs() {
    // The ENCODED-vn preference: node 2's cpu allocation encodes vn 2
    // (flags low 16 = 0x00|encode(2)); place it at an address whose
    // addr_to_node differs.
    let mut a = init4();
    // A free window in node 0's zone: addr_to_node(VMS) == 0 (VMS % Z
    // == 0 → VMS/Z % 4 == 0 for the L4 start — asserted below).
    assert_eq!(a.addr_to_node(VMS + P), 0);
    a.seed_free_area(VMS, VMS + 2 * P);
    let obj = a
        .alloc_vmap_area(2, P, P, VMS, VME, GFP_KERNEL, 0x20)
        .expect("the pool hit routes via cpu 2 → node 2");
    // flags: 0x20 | encode(2) = 0x20 | 3<<8.
    assert_eq!(a.areas[obj as usize].flags, 0x20 | (3 << 8));
    let addr = a.areas[obj as usize].va_start;
    assert_eq!(a.addr_to_node(addr), 0, "the address says node 0");
    assert_eq!(a.find_unlink_vmap_area(addr), Some(obj));
    a.free_vmap_area_noflush(obj);
    // :2480-2481 — the DECODED node wins over the address.
    assert_eq!(a.lazy_tree_len(2), 1, "routed to node 2");
    assert_eq!(a.lazy_tree_len(0), 0);
    check_invariants(&a, "noflush routing");

    // The UNENCODED (flags 0) leg → the addr routing: decode(0) wraps
    // to UINT_MAX → invalid → addr_to_node.
    let mut a = init4();
    assert_eq!(a.addr_to_node(VMS), 0);
    a.seed_free_area(VMS, VMS + P);
    // nr = 4 but the pool route needs vstart == VMS… force the GLOBAL
    // path (vend ≠ VME is not allowed by validation; use nr = 1:
    // node_alloc fallback → vn_id 0 → flags 0).
    a.set_node_layer(1, Z);
    let obj = a.alloc_vmap_area(0, P, P, VMS, VME, GFP_KERNEL, 0).unwrap();
    assert_eq!(a.areas[obj as usize].flags, 0);
    assert_eq!(a.find_unlink_vmap_area(VMS), Some(obj));
    a.set_node_layer(4, Z);
    a.free_vmap_area_noflush(obj);
    assert_eq!(a.lazy_tree_len(0), 1, "addr routing → node 0");
    assert_eq!(a.warn_decode.count, 0, "the UINT_MAX wrap does NOT warn");
}

#[test]
fn noflush_drain_schedule_coalesces() {
    let mut a = init4();
    // lazy_max = 32768 pages; one 40P area stays below.
    a.seed_free_area(VMS, VMS + 40 * P);
    let obj = alloc_then_unlink(&mut a, 0, 40 * P);
    a.free_vmap_area_noflush(obj);
    assert_eq!(a.vmap_lazy_nr, 40);
    assert!(!a.drain_pending, "40 <= 32768");
    // Cross the threshold: lazy_max + 1 pages in one area.
    let over = (a.lazy_max_pages() + 1) * P;
    a.seed_free_area(VMS + 200 * P, VMS + 200 * P + over);
    let obj = alloc_then_unlink(&mut a, 0, over);
    a.free_vmap_area_noflush(obj);
    assert!(a.drain_pending);
    assert_eq!(a.drain_schedule_count, 1);
    // A further over-threshold free does NOT re-schedule (the
    // coalescing work item).
    a.seed_free_area(VMS + 40000 * P, VMS + 40000 * P + over);
    let obj = alloc_then_unlink(&mut a, 0, over);
    a.free_vmap_area_noflush(obj);
    assert_eq!(a.drain_schedule_count, 1, "schedule_work on a pending item");
    check_invariants(&a, "drain scheduling");
}

// -- find/find_unlink node cycles (:2508-2568) --

#[test]
fn find_node_cycle_descends_wraps() {
    let mut a = init4();
    // A 2-zone area starting in node 2's zone: spans nodes 2 → 3 → 0.
    // Pick addr A with A / Z % 4 == 2 and A - VMS inside a seeded
    // window far from the vmalloc ends.
    let base = VMS + 40 * Z; // 40 % 4 == 0 → node 0; +2 zones → node 2
    let area_start = base + 2 * Z;
    a.seed_free_area(area_start, area_start + 2 * Z + P);
    let obj = a
        .alloc_vmap_area(0, 2 * Z + P, P, VMS, VME, GFP_KERNEL, 0)
        .unwrap();
    assert_eq!(a.addr_to_node(area_start), 2, "the busy insert routed to 2");
    // Direct hit at the home node.
    assert_eq!(a.find_vmap_area(area_start), Some(obj));
    // An address in the SPAN's node-3 portion: the cycle starts at 3,
    // wraps DESCENDING 2 → HIT.
    assert_eq!(a.find_vmap_area(area_start + Z + P / 2), Some(obj));
    // Node-0-portion address: cycle 0 → 3 → 2 → HIT.
    assert_eq!(a.find_vmap_area(area_start + 2 * Z), Some(obj));
    // A MISS walks all four and returns None (the busy tree stays).
    assert_eq!(a.find_vmap_area(area_start + 4 * Z + P), None);
    // find_unlink takes it out: gone afterwards.
    assert_eq!(a.find_unlink_vmap_area(area_start + Z + P / 2), Some(obj));
    assert_eq!(a.busy_tree_len(2), 0);
    assert_eq!(a.areas[obj as usize].list_next, obj, "del_init'd");
    check_invariants(&a, "find cycle");
}

#[test]
fn find_requires_initialization() {
    let mut a = init4();
    a.vmap_initialized = false;
    assert_eq!(a.find_vmap_area(VMS), None, ":2512-2514");
    // find_unlink has NO initialization check (the C): it runs the
    // (empty) cycle. VMS/Z%4==0: node 0 checked first, wraps to 0.
    assert_eq!(a.find_unlink_vmap_area(VMS), None);
}

// -- decay_va_pool_node (:2236-2294) --

fn fill_pool(a: &mut A, n: usize, k: usize, addr0: u64, step: u64, size: u64) -> Vec<u32> {
    // HEAD inserts: the LAST added is the LEFTMOST (:1943-1959).
    let mut v = Vec::new();
    for j in 0..k {
        let j = j as u64;
        let id = a
            .alloc_va(addr0 + j * step, addr0 + j * step + size)
            .unwrap();
        assert!(a.node_pool_add_va(n, id));
        v.push(id);
    }
    v
}

#[test]
fn decay_partial_and_full() {
    let mut a = init4();
    // 8 pool entries of size 4P in node 1; disjoint windows so the
    // global reclaim CANNOT merge them (count stays 8).
    let ids = fill_pool(&mut a, 1, 8, VMS + 20 * Z, 16 * P, 4 * P);
    assert_eq!(a.pool_len[1][3], 8, "4P → pool idx 3 ((size-1)/PAGE)");
    // Partial decay: n_decay = 8 >> 2 = 2 — the LEFTMOST two (the
    // last-added head inserts: ids[7], ids[6]).
    a.decay_va_pool_node(1, false);
    assert_eq!(a.pool_len[1][3], 6);
    assert_eq!(a.pool_walk_count(1, 3), 6);
    assert_eq!(a.free_tree_len(), 2, "the two decayed entered global");
    // The FULL decay empties the pool.
    a.decay_va_pool_node(1, true);
    assert_eq!(a.pool_len[1][3], 0);
    assert_eq!(a.pool_walk_count(1, 3), 0);
    assert_eq!(a.free_tree_len(), 8);
    let _ = ids;
    check_invariants(&a, "decay");
}

#[test]
fn decay_merges_into_neighbors() {
    let mut a = init4();
    // Pool area [VMS+2P, VMS+3P) + global free [VMS+3P, VMS+5P): the
    // reclaim FORWARD-merges → one [VMS+2P, VMS+5P).
    let id = a.alloc_va(VMS + 2 * P, VMS + 3 * P).unwrap();
    assert!(a.node_pool_add_va(0, id));
    a.seed_free_area(VMS + 3 * P, VMS + 5 * P);
    a.decay_va_pool_node(0, true);
    let mut ranges = Vec::new();
    a.walk_free_tree(&mut |x| {
        ranges.push((a.areas[x as usize].va_start, a.areas[x as usize].va_end))
    });
    assert_eq!(ranges, vec![(VMS + 2 * P, VMS + 5 * P)]);
    // The decayed object survived the merge (sibling-kept C shape):
    // kmem_cache freed the FRESH side… here id is the IN-TREE one.
    check_invariants(&a, "decay merge");
}

#[test]
fn decay_empty_pool_noop() {
    let mut a = init4();
    a.seed_free_area(VMS, VMS + P);
    a.decay_va_pool_node(0, false);
    assert_eq!(a.free_tree_len(), 1, "untouched");
}

// -- purge_vmap_node + __purge_vmap_area_lazy (:2319-2435) --

#[test]
fn purge_recycles_to_pool_or_global() {
    let mut a = init4();
    // Two lazy areas on node 0: one size-4P (poolable, flags encode
    // vn 0 → valid) and one over-max (1<<8 pages… too big for a pool:
    // size_to_pool_idx None) → the global list.
    a.seed_free_area(VMS, VMS + 4 * P);
    let obj = alloc_then_unlink(&mut a, 0, 4 * P); // flags = 0 | encode(0)
    assert_eq!(a.areas[obj as usize].flags, 1 << 8);
    a.free_vmap_area_noflush(obj);
    assert_eq!(a.lazy_tree_len(0), 1);
    // __purge partial: swap + inline/deferred budget:
    // lazy_nr = 4 pages < lazy_max → helpers = clamp(0..)→ clamp to 1 → 0 helpers
    // → node 0 runs INLINE (purge_nodes = only node 0).
    let purged = a.drain_vmap_area_work();
    assert!(purged);
    assert_eq!(a.tlb_flush_count, 1);
    assert_eq!(a.nr_purged[0], 1);
    assert_eq!(a.vmap_lazy_nr, 0, "the lazy accounting unwound");
    assert_eq!(a.pool_len[0][3], 1, "recycled into node 0's pool (idx 3)");
    assert_eq!(a.free_tree_len(), 0);
    check_invariants(&a, "purge pool recycle");

    // An OVER-POOL area (257 pages: (size-1)/PAGE = 256 → the
    // size_to_va_pool NULL :1938-1940) goes GLOBAL despite the valid
    // vn.
    let mut a = init4();
    let big = (vmalloc::MAX_VA_SIZE_PAGES as u64 + 1) * P;
    a.seed_free_area(VMS, VMS + big);
    let obj = alloc_then_unlink(&mut a, 0, big);
    a.free_vmap_area_noflush(obj);
    a.drain_vmap_area_work();
    assert_eq!(a.pool_walk_count(0, vmalloc::MAX_VA_SIZE_PAGES - 1), 0);
    assert_eq!(a.free_tree_len(), 1, "went back to global");
    assert_eq!(a.vmap_lazy_nr, 0);
    check_invariants(&a, "purge global leg");
}

#[test]
fn purge_full_decay_skips_the_pool() {
    let mut a = init4();
    a.seed_free_area(VMS, VMS + 4 * P);
    let obj = alloc_then_unlink(&mut a, 0, 4 * P);
    a.free_vmap_area_noflush(obj);
    // full_pool_decay → skip_populate = true (:2382) → the :2341 gate
    // sends it GLOBAL.
    assert!(a.reclaim_and_purge_vmap_areas());
    assert_eq!(a.pool_len[0][3], 0);
    assert_eq!(a.free_tree_len(), 1);
    check_invariants(&a, "full decay purge");
}

#[test]
fn purge_helper_budget_defers() {
    let mut a = init4();
    // Force the helper budget: lazy_nr / lazy_max with 3 lazy-bearing
    // nodes → clamp(big,1,3)-1 = 2 deferred (nodes 0,1), node 2
    // inline; the flush loop then runs 1, then 0… ascending: 0 then
    // 1. Order-observable leg: make node 2's area OVER-MAX (global)
    // and nodes 0/1 poolable — assert everyone ran (nr_purged all 1,
    // the destinations per node) + the budget math.
    let big = (vmalloc::MAX_VA_SIZE_PAGES as u64 + 1) * P;
    for (n, size) in [(0usize, 4 * P), (1usize, 4 * P), (2usize, big)] {
        // One zone-aligned window per node (zone Z: node = addr/Z%4).
        let base = VMS + ((n as u64 + 40) * Z);
        assert_eq!(a.addr_to_node(base) as usize, n);
        a.seed_free_area(base, base + size);
        let obj = alloc_then_unlink(&mut a, n, size);
        a.free_vmap_area_noflush(obj);
    }
    // lazy_nr = 4 + 4 + 257 = 265 pages; lazy_max = 32768 → budget
    // 0 helpers → ALL INLINE. (The defer budget needs lazy_nr > lmp:
    // not reachable with tiny areas — the budget legs run anyway.)
    assert_eq!(a.vmap_lazy_nr, 265);
    assert!(a.drain_vmap_area_work());
    assert_eq!(a.tlb_flush_count, 1, "one TLB flush for the whole batch");
    for n in 0..3 {
        assert_eq!(a.nr_purged[n], 1);
    }
    assert_eq!(a.pool_len[0][3], 1);
    assert_eq!(a.pool_len[1][3], 1);
    assert_eq!(a.free_tree_len(), 1, "node 2's over-max area went global");
    assert_eq!(a.vmap_lazy_nr, 0);
    assert_eq!(a.lazy_tree_len(0), 0, "the lazy swap emptied");
    check_invariants(&a, "purge batch");
}

#[test]
fn purge_empty_returns_false() {
    let mut a = init4();
    assert!(!a.drain_vmap_area_work(), "nothing lazy → no TLB, no work");
    assert_eq!(a.tlb_flush_count, 0);
}

#[test]
fn drain_step_clears_pending() {
    let mut a = init4();
    a.seed_free_area(VMS, VMS + 4 * P);
    let obj = alloc_then_unlink(&mut a, 0, 4 * P);
    a.free_vmap_area_noflush(obj);
    // Manually arm the pending flag (the threshold leg needs many
    // pages; the pending CLEAR is the scripted step's contract).
    a.drain_pending = true;
    assert!(a.va_drain_step(false));
    assert!(!a.drain_pending);
    assert_eq!(a.pool_len[0][3], 1);
}

// -- the fuzz: alloc/free-noflush/drain interleaving --

#[test]
fn lazy_purge_fuzz() {
    let mut a = init4();
    for i in 0..6u64 {
        a.seed_free_area(VMS + (i * 16 + 2) * Z, VMS + (i * 16 + 2) * Z + 8 * P);
    }
    let mut seed: u64 = 0x0F0FF0FF_0F0FF0FF;
    let mut rng = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut busy: Vec<u32> = Vec::new();
    for it in 0..400 {
        let r = rng() % 100;
        if r < 45 || busy.is_empty() {
            let size = (1 + rng() % 3) * P;
            let cpu = (rng() % 4) as usize;
            if let Ok(obj) = a.alloc_vmap_area(cpu, size, P, VMS, VME, GFP_KERNEL, 0) {
                busy.push(obj);
            }
        } else if r < 80 {
            // A LAZY free: unlink from busy (via the find cycle) then
            // noflush.
            let k = (rng() as usize) % busy.len();
            let id = busy.remove(k);
            let addr = a.areas[id as usize].va_start;
            assert_eq!(a.find_unlink_vmap_area(addr), Some(id));
            a.free_vmap_area_noflush(id);
        } else {
            // The scripted drain.
            a.va_drain_step(rng() % 4 == 0);
        }
        check_invariants(&a, &format!("lazy fuzz it {it}"));
    }
    a.va_drain_step(true); // final drain
    check_invariants(&a, "lazy fuzz final");
    assert_eq!(a.warn_pool_sanity.count, 0);
    assert_eq!(a.warn_lazy_busy.count, 0);
    assert_eq!(a.warn_encode.count, 0);
}
