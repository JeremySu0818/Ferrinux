// SPDX-License-Identifier: GPL-2.0-only
//! M-B.22b host battery: the vmap_area allocator substrate — the
//! vn_id codecs (vmalloc.c:1029-1067), the pool family (:1932-2029)
//! and the list-op semantics (list.h). Hand-derived pins from the
//! frozen baseline (every assertion cites the C line it mirrors).

use vmalloc::vmap_alloc::{VmapAlloc, PAGE_SIZE, VMALLOC_SIZE_L4, VMALLOC_START_L4};

const VMS: u64 = VMALLOC_START_L4;
const VME: u64 = VMS + VMALLOC_SIZE_L4;

type A = VmapAlloc<16, 4, 4>;

fn new4() -> A {
    let mut a = A::new(VMS, VME);
    a.set_node_layer(4, 65536);
    a
}

// -- the vn_id codecs (:1022-1067) --

#[test]
fn codec_encode_decode_roundtrip() {
    let mut a = new4();
    // encode_vn_id: (id + 1) << 8 (:1034).
    assert_eq!(a.encode_vn_id(0), 1 << 8);
    assert_eq!(a.encode_vn_id(3), 4 << 8);
    // decode is the exact inverse (:1048).
    assert_eq!(a.decode_vn_id(1 << 8), 0);
    assert_eq!(a.decode_vn_id(4 << 8), 3);
    // The low 8 bits (the va_flags composite, e.g. VMAP_RAM|VMAP_BLOCK
    // :2113) are ignored by the decode.
    assert_eq!(a.decode_vn_id((1 << 8) | 0x55), 0);
    assert_eq!(a.decode_vn_id((4 << 8) | 0x14), 3);
    // is_vn_id_valid (:1062-1067).
    assert!(a.is_vn_id_valid(0) && a.is_vn_id_valid(3));
    assert!(!a.is_vn_id_valid(4));
    assert_eq!(a.warn_encode.count, 0);
    assert_eq!(a.warn_decode.count, 0);
}

#[test]
fn codec_invalid_legs() {
    let mut a = new4();
    // encode out of range → 0 + WARN_ONCE (:1036-1038).
    assert_eq!(a.encode_vn_id(4), 0);
    assert_eq!(a.encode_vn_id(999), 0);
    assert!(a.warn_encode.fired && a.warn_encode.count == 2);
    // decode(0): (0 >> 8) - 1 wraps to UINT_MAX → the NO-warn branch,
    // result = nr_vmap_nodes (:1048-1058).
    assert_eq!(a.decode_vn_id(0), 4);
    assert_eq!(a.warn_decode.count, 0, "the UINT_MAX wrap does not warn");
    // decode an out-of-range node (5 → id 4 = nr) → WARN + nr.
    assert_eq!(a.decode_vn_id(5 << 8), 4);
    assert!(a.warn_decode.fired && a.warn_decode.count == 1);
}

// -- size_to_va_pool (:1932-1941) --

#[test]
fn pool_idx_boundaries() {
    let a = new4();
    assert_eq!(a.size_to_pool_idx(PAGE_SIZE), Some(0)); // (4096-1)/4096 = 0
    assert_eq!(a.size_to_pool_idx(2 * PAGE_SIZE), Some(1));
    assert_eq!(a.size_to_pool_idx(256 * PAGE_SIZE), Some(255)); // (1048575)/4096
    assert_eq!(a.size_to_pool_idx(257 * PAGE_SIZE), None); // 256 >= MAX
                                                           // The size-0 underflow leg ((0 - 1)/4096 = ULONG_MAX/4096) → None.
    assert_eq!(a.size_to_pool_idx(0), None);
}

// -- node_pool_add_va / node_pool_del_va (:1943-1998) --

fn mk(a: &mut A, start: u64, size: u64) -> u32 {
    a.alloc_va(start, start + size).expect("pool bound")
}

#[test]
fn pool_add_is_head_insert_lifo() {
    let mut a = new4();
    let ids: Vec<u32> = (0..3).map(|i| mk(&mut a, VMS + i * 4096, 4096)).collect();
    for id in &ids {
        assert!(a.node_pool_add_va(0, *id));
    }
    // list_add inserts at HEAD (:1954) → [2, 1, 0].
    let mut walk = Vec::new();
    a.walk_pool(0, 0, &mut |x| walk.push(x));
    assert_eq!(walk, vec![ids[2], ids[1], ids[0]]);
    assert_eq!(a.pool_len[0][0], 3);
    // del pops the FIRST entry (list_first_entry :1976) + len-1.
    let got = a.node_pool_del_va(0, 4096, 4096, VMS, VME).expect("hit");
    assert_eq!(got, ids[2]);
    assert_eq!(a.pool_len[0][0], 2);
    // A fresh del pops the next head.
    assert_eq!(a.node_pool_del_va(0, 4096, 4096, VMS, VME), Some(ids[1]));
    assert_eq!(a.pool_len[0][0], 1);
    assert_eq!(a.warn_pool_sanity.count, 0);
}

#[test]
fn pool_add_oversized_returns_false() {
    let mut a = new4();
    // A 1-MiB-area (257 pages) has no pool (:1949-1951) — untouched.
    let id = mk(&mut a, VMS, 257 * PAGE_SIZE);
    assert!(!a.node_pool_add_va(0, id));
    assert_eq!(a.pool_len[0][255], 0);
    assert_eq!(a.pool_walk_count(0, 255), 0);
    // 256 pages → pool 255 (the upper boundary lives).
    let id2 = mk(&mut a, VMS + 1024 * PAGE_SIZE, 256 * PAGE_SIZE);
    assert!(a.node_pool_add_va(0, id2));
    assert_eq!(a.pool_len[0][255], 1);
}

#[test]
fn pool_del_alignment_miss_rotates() {
    let mut a = new4();
    // Odd-page starts: all misaligned to 2 pages.
    let ids: Vec<u32> = (0..3)
        .map(|i| mk(&mut a, VMS + (2 * i + 1) * PAGE_SIZE, PAGE_SIZE))
        .collect();
    for id in &ids {
        a.node_pool_add_va(0, *id);
    }
    // Head order after adds: [2, 1, 0].
    let order = |a: &A| {
        let mut v = Vec::new();
        a.walk_pool(0, 0, &mut |x| v.push(x));
        v
    };
    assert_eq!(order(&a), vec![ids[2], ids[1], ids[0]]);
    // The misaligned head ROTATES to the tail (:1990) — None.
    assert_eq!(
        a.node_pool_del_va(0, PAGE_SIZE, 2 * PAGE_SIZE, VMS, VME),
        None
    );
    assert_eq!(order(&a), vec![ids[1], ids[0], ids[2]]);
    assert_eq!(a.pool_len[0][0], 3, "rotation does not change len");
    assert_eq!(
        a.node_pool_del_va(0, PAGE_SIZE, 2 * PAGE_SIZE, VMS, VME),
        None
    );
    assert_eq!(order(&a), vec![ids[0], ids[2], ids[1]]);
    assert_eq!(
        a.node_pool_del_va(0, PAGE_SIZE, 2 * PAGE_SIZE, VMS, VME),
        None
    );
    assert_eq!(order(&a), vec![ids[2], ids[1], ids[0]], "full cycle");
    assert_eq!(a.warn_pool_sanity.count, 0);
}

#[test]
fn pool_del_sanity_warn_legs() {
    let mut a = new4();
    // The err legs need a pool-resident area whose size != the del
    // size: pool idx (size-1)/PAGE groups sizes 1..=PAGE_SIZE, so a
    // 4096-size area and a 4000-size DEL query share pool 0 (only
    // reachable via the internal function — the public path
    // validates the page-multiple :2060).
    let id = mk(&mut a, VMS, 4096);
    a.node_pool_add_va(0, id);
    // err |= (va_size(va) != size) (:1979) → WARN + None + entry STAYS.
    assert_eq!(a.node_pool_del_va(0, 4000, PAGE_SIZE, VMS, VME), None);
    assert!(a.warn_pool_sanity.fired && a.warn_pool_sanity.count == 1);
    assert_eq!(a.pool_len[0][0], 1, "the WARN leg does not remove");
    // err |= (va->va_start < vstart) (:1980).
    let _ = a.node_pool_del_va(0, 4096, PAGE_SIZE, VMS + 1, VME);
    assert_eq!(a.warn_pool_sanity.count, 2);
    // err |= (va->va_end > vend) (:1981).
    let _ = a.node_pool_del_va(0, 4096, PAGE_SIZE, VMS, VMS + 2048);
    assert_eq!(a.warn_pool_sanity.count, 3);
    // The entry survives all three legs.
    assert_eq!(a.node_pool_del_va(0, 4096, PAGE_SIZE, VMS, VME), Some(id));
    assert_eq!(a.pool_len[0][0], 0);
}

#[test]
fn pool_del_empty_returns_none() {
    let mut a = new4();
    assert_eq!(a.node_pool_del_va(0, 4096, 4096, VMS, VME), None);
    assert_eq!(a.node_pool_del_va(0, 5 * PAGE_SIZE, 4096, VMS, VME), None);
    assert!(a.size_to_pool_idx(300 * PAGE_SIZE).is_none());
    assert_eq!(a.node_pool_del_va(0, 300 * PAGE_SIZE, 4096, VMS, VME), None);
}

// -- node_alloc (:2004-2029) --

#[test]
fn node_alloc_single_node_fallback() {
    let mut a = new4();
    a.set_node_layer(1, 1); // the pre-expansion defaults (:983-984)
    let id = mk(&mut a, VMS, 4096);
    a.node_pool_add_va(0, id);
    // nr_vmap_nodes == 1 → the global fallback, vn_id 0 NOT encoded
    // (:2016-2019).
    assert_eq!(a.node_alloc(0, 4096, 4096, VMS, VME), (None, 0));
    assert_eq!(a.pool_len[0][0], 1, "the pool was not consulted");
}

#[test]
fn node_alloc_bounds_fallback() {
    let mut a = new4();
    let id = mk(&mut a, VMS, 4096);
    a.node_pool_add_va(0, id);
    // vstart != VMALLOC_START → fallback (:2016).
    assert_eq!(a.node_alloc(0, 4096, 4096, VMS + PAGE_SIZE, VME), (None, 0));
    // vend != VMALLOC_END → fallback.
    assert_eq!(a.node_alloc(0, 4096, 4096, VMS, VME - PAGE_SIZE), (None, 0));
    assert_eq!(a.pool_len[0][0], 1);
}

#[test]
fn node_alloc_cpu_routing_and_encoding() {
    let mut a = new4();
    // cpu 5 → node 5 % 4 = 1 (:2021); a size-4096 VA into node 1.
    let id = mk(&mut a, VMS + 65536, 4096);
    assert!(a.node_pool_add_va(1, id));
    let (hit, vn) = a.node_alloc(5, 4096, 4096, VMS, VME);
    assert_eq!(hit, Some(id));
    assert_eq!(vn, (1 + 1) << 8, "the ENCODED vn_id (:2023)");
    // The hit area's addr is its va_start (the caller reads it —
    // :2025-2027).
    assert_eq!(a.areas[id as usize].va_start, VMS + 65536);
    // A miss still returns the ENCODED vn_id (the global-heap
    // allocation returns the area with this vn_id :2127).
    assert_eq!(a.node_alloc(5, 4096, 4096, VMS, VME), (None, 2 << 8));
    // cpu 6 → node 2 → vn (2+1)<<8.
    assert_eq!(a.node_alloc(6, 4096, 4096, VMS, VME), (None, 3 << 8));
    // cpu 4 → node 0.
    assert_eq!(a.node_alloc(4, 4096, 4096, VMS, VME), (None, 1 << 8));
    // The fallback leg returns vn 0 (NOT encoded) — checked above.
}

#[test]
fn node_geometry_pins() {
    let a = new4(); // nr 4, zone 65536
                    // addr_to_node_id (:993-996).
    let base = ((VMS / 65536) % 4) as usize;
    assert_eq!(a.addr_to_node_id(VMS), base);
    assert_eq!(a.addr_to_node_id(VMS + 65536), (base + 1) % 4);
    assert_eq!(a.addr_to_node_id(VMS + 3 * 65536), (base + 3) % 4);
    assert_eq!(a.addr_to_node_id(VMS + 4 * 65536), base);
    // id_to_node (:1003-1006) — the modulo.
    assert_eq!(a.id_to_node(0), 0);
    assert_eq!(a.id_to_node(3), 3);
    assert_eq!(a.id_to_node(7), 3);
    assert_eq!(a.node_to_id(2), 2);
}

// -- the head table + list-op semantics (list.h) --

#[test]
fn heads_index_scheme_disjoint() {
    use vmalloc::va_heap::{head_ref, is_head_ref, HeadTable};
    let h = <vmalloc::va_heap::VaHeads<4>>::new();
    // The global free head starts self-linked.
    {
        let href = head_ref(0);
        let (n, p) = h.head_of(href);
        assert!(is_head_ref(n) && is_head_ref(p));
        assert_eq!((n, p), (href, href), "free_vmap_area_list INIT");
    }
    for n in 0..4usize {
        for (href, tag) in [
            (
                vmalloc::vmap_alloc::VmapAlloc::<4, 4, 1>::busy_head(n),
                "busy",
            ),
            (
                vmalloc::vmap_alloc::VmapAlloc::<4, 4, 1>::lazy_head(n),
                "lazy",
            ),
            (
                vmalloc::vmap_alloc::VmapAlloc::<4, 4, 1>::purge_head(n),
                "purge",
            ),
        ] {
            let (a, b) = h.head_of(href);
            assert_eq!((a, b), (href, href), "{tag}[{n}]");
        }
        for i in [0, 1, 255] {
            let href = vmalloc::vmap_alloc::VmapAlloc::<4, 4, 1>::pool_head(n, i);
            let (a, b) = h.head_of(href);
            assert_eq!((a, b), (href, href), "pool[{n}][{i}]");
        }
    }
    let d = <A>::decay_head();
    let l = <A>::local_head();
    assert_eq!(h.head_of(d), (d, d), "decay transient");
    assert_eq!(h.head_of(l), (l, l), "local transient");
    // All indices distinct.
    let mut seen = std::collections::HashSet::new();
    for href in [head_ref(0), d, l] {
        assert!(seen.insert(href));
    }
    for n in 0..4usize {
        for href in [
            vmalloc::vmap_alloc::VmapAlloc::<4, 4, 1>::busy_head(n),
            vmalloc::vmap_alloc::VmapAlloc::<4, 4, 1>::lazy_head(n),
            vmalloc::vmap_alloc::VmapAlloc::<4, 4, 1>::purge_head(n),
        ] {
            assert!(seen.insert(href), "head collision");
        }
    }
}

#[test]
fn list_ops_semantics_pin() {
    use vmalloc::va_heap::{
        head_ref, list_add, list_add_tail, list_del_init, list_empty, list_move_tail,
        list_replace_init, HeadSlot, HeadTable,
    };
    fn walk(heads: &[HeadSlot; 2], areas: &[vmalloc::VmapArea], href: u32) -> Vec<u32> {
        let mut v = Vec::new();
        let mut x = heads.head_of(href).0;
        while x != href {
            v.push(x);
            x = areas[x as usize].list_next;
        }
        v
    }
    // A two-head table (the slice HeadTable impl) over 4 areas.
    let mut heads = [HeadSlot::init(head_ref(0)), HeadSlot::init(head_ref(1))];
    let mut areas = [const { vmalloc::VmapArea::new() }; 4];
    let (h0, h1) = (head_ref(0), head_ref(1));

    // add 0,1,2 → [2,1,0]; add_tail 3 → [2,1,0,3].
    list_add(&mut areas, &mut heads[..], 0, h0);
    list_add(&mut areas, &mut heads[..], 1, h0);
    list_add(&mut areas, &mut heads[..], 2, h0);
    list_add_tail(&mut areas, &mut heads[..], 3, h0);
    assert_eq!(walk(&heads, &areas, h0), vec![2, 1, 0, 3]);
    assert!(!list_empty(&heads[..], h0));
    // move_tail(2) → [1,0,3,2].
    list_move_tail(&mut areas, &mut heads[..], 2, h0);
    assert_eq!(walk(&heads, &areas, h0), vec![1, 0, 3, 2]);
    // del_init(0) → [1,3,2], 0 self-linked.
    list_del_init(&mut areas, &mut heads[..], 0);
    assert_eq!(walk(&heads, &areas, h0), vec![1, 3, 2]);
    assert_eq!((areas[0].list_next, areas[0].list_prev), (0, 0));
    // replace_init(h0, h1): the chain MOVES, h0 re-INITs.
    list_replace_init(&mut areas, &mut heads[..], h0, h1);
    assert!(list_empty(&heads[..], h0));
    assert_eq!(walk(&heads, &areas, h1), vec![1, 3, 2]);
    assert!(!list_empty(&heads[..], h1));
    // The neighbor links still route entries of h1's chain: a del of
    // h1's first entry updates h1 (the ends' prev/next reference h1).
    let e = heads[1].next; // h1's first entry
    let n = areas[e as usize].list_next; // its successor
    list_del_init(&mut areas, &mut heads[..], e);
    assert_eq!(heads[1].next, n);
    assert_eq!(areas[n as usize].list_prev, h1);
}

// -- the fail knob + the cache counters (the 21d discipline) --

#[test]
fn fail_knob_and_lifo() {
    let mut a = new4();
    let id0 = a.alloc_va(VMS, VMS + 4096).unwrap();
    assert_eq!(id0, 0);
    a.cache.fail_knob = 1; // the NEXT alloc fails
    assert_eq!(a.alloc_va(VMS + 4096, VMS + 8192), None);
    assert_eq!(a.cache.n_fail, 1);
    assert_eq!(a.cache.fail_knob, 0, "the knob disarms");
    // LIFO reuse: free then alloc returns the SAME id (:1496/:1527).
    a.free_va(id0);
    let again = a.alloc_va(VMS + 8192, VMS + 12288).unwrap();
    assert_eq!(again, id0);
    assert_eq!(a.cache.n_alloc, 2);
    assert_eq!(a.cache.n_free, 1);
    // The fresh object is the zalloc ZERO (the flags/vm/list reset).
    assert_eq!(a.areas[again as usize].flags, 0);
    assert_eq!(a.areas[again as usize].vm, 0);
}

// -- a small scripted fuzz over the pool family (invariants) --

#[test]
fn pool_fuzz_invariants() {
    let mut a = new4();
    let mut seed: u64 = 0x9E3779B97F4A7C15;
    let mut rng = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut resident: Vec<(u32, u64, usize)> = Vec::new(); // (id, size, node)
    for _ in 0..400 {
        let r = rng() % 100;
        if r < 55 && a.cache.used < 12 {
            // add: page-size 1..8, aligned slot in the vmalloc range.
            let pages = 1 + rng() % 8;
            let slot = VMS + (rng() % 64) * PAGE_SIZE * 8;
            let id = a.alloc_va(slot, slot + pages * PAGE_SIZE).unwrap();
            let n = (rng() % 4) as usize;
            if a.node_pool_add_va(n, id) {
                resident.push((id, pages * PAGE_SIZE, n));
            } else {
                a.free_va(id);
            }
        } else if r >= 55 {
            // del: a random size class on a random node.
            let pages = 1 + rng() % 8;
            let n = (rng() % 4) as usize;
            if let Some(id) = a.node_pool_del_va(n, pages * PAGE_SIZE, PAGE_SIZE, VMS, VME) {
                let before = resident.len();
                resident.retain(|(i, _, _)| *i != id);
                assert_eq!(resident.len(), before - 1, "the popped id was tracked");
                // The popped area's size matches its pool class (the
                // sanity leg never fired — sizes are page-exact).
                assert_eq!(a.va_size(id), pages * PAGE_SIZE);
                a.free_va(id);
            }
        }
        // The per-pool len ≡ the walk length after EVERY op.
        for n in 0..4usize {
            for i in 0..vmalloc::MAX_VA_SIZE_PAGES {
                assert_eq!(
                    a.pool_walk_count(n, i) as u64,
                    a.pool_len[n][i],
                    "pool[{n}][{i}] len after ops"
                );
            }
        }
    }
    assert_eq!(a.warn_pool_sanity.count, 0);
    assert_eq!(a.warn_encode.count, 0);
}
