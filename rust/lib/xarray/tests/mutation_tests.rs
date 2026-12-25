// SPDX-License-Identifier: GPL-2.0-only
//! M-B.21d x.4 mutation-path host tests — the xas_store/xas_create/
//! xas_delete_node/xas_free_nodes/xas_shrink/xa_erase/xa_store mirror
//! (lib/xarray.c:254-961/:1632-1742 + radix-tree.c:290-305).
//!
//! The expected values are HAND-DERIVED from the frozen baseline
//! (v7.3.9 `d88db0afbbce`) with the derivations written into each
//! test. The environment model (design rcu-callback-slice.md §5 21d):
//! the static node cache (LIFO, ids ascending on first use), the
//! scripted GP step over the rcu-crate mirror's segcblist, and the
//! fail-injection knob.
//!
//! The tests share the process-wide env globals (the C globals the
//! frozen logic names) — hence the serialization lock (cargo's test
//! threads would otherwise interleave).

use xarray::*;

use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The fresh-environment opener every test starts with.
fn begin(cap: usize) -> MutexGuard<'static, ()> {
    let g = lock();
    // SAFETY: serialized fresh scenario with no surviving node users.
    unsafe { xa_env_reset(cap) };
    g
}

fn n(id: usize) -> u64 {
    node_cache().node_of(id)
}

/// # Safety — the test-local node derefs (the addresses are the
/// cache pool, live per the test's op sequence).
unsafe fn shift_of(node: u64) -> u8 {
    (*(node as *const XaNode)).shift
}
unsafe fn count_of(node: u64) -> u8 {
    (*(node as *const XaNode)).count
}
unsafe fn nr_values_of(node: u64) -> u8 {
    (*(node as *const XaNode)).nr_values
}
unsafe fn offset_field(node: u64) -> u8 {
    (*(node as *const XaNode)).offset
}
unsafe fn parent_of(node: u64) -> u64 {
    (*(node as *const XaNode))
        .parent
        .load(core::sync::atomic::Ordering::Relaxed)
}
unsafe fn slot(node: u64, off: usize) -> u64 {
    xa_entry_at(node, off as u64)
}
unsafe fn marks(node: u64, m: usize) -> u64 {
    (*(node as *const XaNode)).tags[m][0]
}

fn head(xa: &XArray) -> u64 {
    xa.xa_head.load(core::sync::atomic::Ordering::Relaxed)
}

/// Walk the per-cpu cblist's callback chain (the node ids, in
/// enqueue order).
fn cb_chain_ids() -> Vec<usize> {
    let rdp = rcu_data_this_cpu();
    let mut ids = Vec::new();
    let mut p = rdp.cblist.head();
    while !p.is_null() {
        let node_addr = p as u64 - XA_NODE_RCU_HEAD_OFFSET as u64;
        ids.push(
            node_cache()
                .id_of(node_addr)
                .expect("callback of a non-pool node"),
        );
        unsafe {
            p = (*p).next;
        }
    }
    ids
}

fn gp(seq: &mut u64) -> u64 {
    unsafe { xa_gp_step(seq) }
}

// ---------------------------------------------------------------------------
// Layout pins for the x.4 additions.
// ---------------------------------------------------------------------------

#[test]
fn mutation_layout_pins() {
    let _g = begin(4);
    // xarray.h:1168-1184 — 576 B (the x.1 pin; the rcu_head union
    // alias lives at the private_list offset).
    assert_eq!(core::mem::size_of::<XaNode>(), 576);
    assert_eq!(core::mem::offset_of!(XaNode, private_list), 24);
    assert_eq!(XA_NODE_RCU_HEAD_OFFSET, 24);
    // include/linux/rcupdate.h struct rcu_head / callback_head: 2 ptrs.
    assert_eq!(core::mem::size_of::<rcu::RcuHead>(), 16);
    // XA_FLAGS_MARK (xarray.h:277-278) — marks at bits 24/25/26 at
    // this reference config (__GFP_BITS_SHIFT = ___GFP_LAST_BIT = 24
    // with LOCKDEP=n/KASAN=n — the M-B.21d differential correction).
    assert_eq!(xa_flags_mark(0), 1 << 24);
    assert_eq!(xa_flags_mark(2), 1 << 26);
    // GFP_KERNEL (gfp_types.h:371) / GFP_NOWAIT (:373).
    assert_eq!(GFP_KERNEL, 0xCC0);
    assert_eq!(GFP_NOWAIT, 0x2800);
    assert!(gfpflags_allow_blocking(GFP_KERNEL));
    assert!(!gfpflags_allow_blocking(GFP_NOWAIT));
}

// ---------------------------------------------------------------------------
// The root-direct store (xas_expand head==NULL && max==0 ⇒ shift 0;
// allow_root — a value stores straight into xa_head).
// ---------------------------------------------------------------------------

#[test]
fn store_index0_root_direct_then_erase() {
    let _g = begin(4);
    let xa = XArray::new();
    // store(0, value 7): max == 0 → no nodes at all.
    let old = unsafe { xa_store(&xa, 0, xa_mk_value(7), GFP_KERNEL) };
    assert_eq!(old, 0);
    assert_eq!(head(&xa), xa_mk_value(7));
    assert_eq!(node_cache().n_alloc, 0);
    assert_eq!(node_cache().n_free, 0);

    // xa_load follows the non-node head (xas_start: index 0 on a
    // non-node head is in scope).
    assert_eq!(unsafe { xa_load(&xa, 0) }, xa_mk_value(7));
    assert_eq!(unsafe { xa_load(&xa, 1) }, 0); // bounds

    // __xa_erase → the root-direct NULL store → head NULL, no frees.
    let old = unsafe { xa_erase(&xa, 0) };
    assert_eq!(old, xa_mk_value(7));
    assert_eq!(head(&xa), 0);
    assert!(xa.is_empty());
    assert_eq!(node_cache().n_alloc, 0);
}

// ---------------------------------------------------------------------------
// xas_expand's head-shift arithmetic (xarray.c:574-579): head==NULL:
// `while ((max >> shift) >= 64) shift += 6; return shift + 6` — the
// RETURN is head-shift + CHUNK_SHIFT (xas_create's loop allocates the
// head at return - 6). max 64 ⇒ return 12 ⇒ head shift 6 + leaf.
// ---------------------------------------------------------------------------

#[test]
fn store_index64_allocates_root_and_leaf() {
    let _g = begin(8);
    let xa = XArray::new();
    let old = unsafe { xa_store(&xa, 64, xa_mk_value(9), GFP_KERNEL) };
    assert_eq!(old, 0);
    assert_eq!(node_cache().n_alloc, 2); // root(6) + leaf(0)
    let (root, leaf) = (n(0), n(1));
    assert_eq!(head(&xa), xa_mk_node(root));
    unsafe {
        assert_eq!(shift_of(root), 6);
        assert_eq!(count_of(root), 1); // via xas_alloc parent->count++
        assert_eq!(nr_values_of(root), 0); // values live at the leaf
        assert_eq!(slot(root, 1), xa_mk_node(leaf)); // (64>>6)&63
        assert_eq!(offset_field(leaf), 1);
        assert_eq!(parent_of(leaf), root);
        assert_eq!(shift_of(leaf), 0);
        assert_eq!(count_of(leaf), 1);
        assert_eq!(nr_values_of(leaf), 1);
        assert_eq!(slot(leaf, 0), xa_mk_value(9)); // 64&63
    }
    assert_eq!(unsafe { xa_load(&xa, 64) }, xa_mk_value(9));
    assert_eq!(unsafe { xa_load(&xa, 65) }, 0);
    assert_eq!(unsafe { xa_load(&xa, 0) }, 0);

    // Overwrite the same slot (xas_store: first != entry → the
    // 1-slot loop; the counts are unchanged: count += !old - !new =
    // 0, values += 0).
    let old = unsafe { xa_store(&xa, 64, xa_mk_value(11), GFP_KERNEL) };
    assert_eq!(old, xa_mk_value(9));
    assert_eq!(node_cache().n_alloc, 2);
    unsafe {
        assert_eq!(count_of(leaf), 1);
        assert_eq!(nr_values_of(leaf), 1);
        assert_eq!(slot(leaf, 0), xa_mk_value(11));
    }

    // The same-value no-op early return (xas_store:805 `first ==
    // entry && !sibs`) — zero mutations.
    let old = unsafe { xa_store(&xa, 64, xa_mk_value(11), GFP_KERNEL) };
    assert_eq!(old, xa_mk_value(11));
    assert_eq!(node_cache().n_alloc, 2);
}

// ---------------------------------------------------------------------------
// The value-head expand chain (xarray.c:580-628 — head is a VALUE:
// shift starts at 0, the first alloc wraps the value at slots[0],
// then successive levels).
// ---------------------------------------------------------------------------

#[test]
fn store_value_head_then_high_index_expands_chain() {
    let _g = begin(8);
    let xa = XArray::new();
    unsafe { xa_store(&xa, 0, xa_mk_value(1), GFP_KERNEL) };
    assert_eq!(node_cache().n_alloc, 0);

    // store(4096): expand: 4096 > max_index(value)=0 → alloc leaf(0)
    // wrapping V; 4096 > max_index(leaf0)=63 → alloc node(6); 4096 >
    // max_index(node6)=4095 → alloc node(12) ⇒ 3 new nodes; the
    // create loop then allocates node(6)@off1 + leaf(0) ⇒ 5 total.
    let old = unsafe { xa_store(&xa, 4096, xa_mk_value(2), GFP_KERNEL) };
    assert_eq!(old, 0);
    assert_eq!(node_cache().n_alloc, 5);
    // id0 leaf(V) ← id1 node6 ← id2 root12; id3 node6@root.slot1 ←
    // id4 leaf@id3.slot0.
    let root = n(2);
    unsafe {
        assert_eq!(shift_of(root), 12);
        assert_eq!(count_of(root), 2); // expand's count=1 + the xas_alloc attach of id3
                                       // update_node (xarray.c:755-764) touches ONLY the stored
                                       // node — ancestor nr_values never receives the delta (the
                                       // value-side nr_values=1 lives on the leaf id0 from expand).
        assert_eq!(nr_values_of(root), 0);
        assert_eq!(count_of(n(1)), 1); // expand's count=1
        assert_eq!(count_of(n(0)), 1);
        assert_eq!(nr_values_of(n(0)), 1); // expand: value head
        assert_eq!(slot(root, 0), xa_mk_node(n(1)));
        assert_eq!(slot(n(1), 0), xa_mk_node(n(0)));
        assert_eq!(slot(n(0), 0), xa_mk_value(1));
        assert_eq!(slot(root, 1), xa_mk_node(n(3)));
        assert_eq!(slot(n(3), 0), xa_mk_node(n(4)));
        assert_eq!(slot(n(4), 0), xa_mk_value(2));
    }
    assert_eq!(unsafe { xa_load(&xa, 0) }, xa_mk_value(1));
    assert_eq!(unsafe { xa_load(&xa, 4096) }, xa_mk_value(2));
}

// ---------------------------------------------------------------------------
// Multi-index within a node: XA_STATE_ORDER(order 7) ⇒ xa_shift 6,
// xa_sibs 1 (xarray.h:1410-1414): the value + sibling pair at the
// shift-6 root's slots 0/1 (index 0, aligned to 128 ⇒ offset 0).
// ---------------------------------------------------------------------------

#[test]
fn order7_multi_index_pair_and_full_erase() {
    let _g = begin(8);
    let xa = XArray::new();
    // order 7 ⇒ xa_shift 6, xa_sibs 1 (XA_STATE_ORDER: index 0
    // aligned). xas_max (xarray.c:416-428 — the `xa_shift || xa_sibs`
    // gate): size = 2 << 6 = 128, mask 127, max = 0 | 127 = 127 ==
    // mask ⇒ max++ ⇒ 128. Expand head==NULL: (128 >> 0) >= 64 ⇒
    // shift 6; (128 >> 6) = 2 < 64 ⇒ RETURN 12. xas_create (order =
    // xa_shift = 6): loop 12 > 6 ⇒ shift = 6: the head slot is NULL
    // ⇒ xas_alloc(6) — the shift-6 ROOT; descend (0 >> 6) & 63 = 0
    // ⇒ NULL; loop 6 > 6 FALSE ⇒ positioned at the shift-6 root,
    // offset 0, sibs 1: the multi-index pair lives in the ROOT's
    // slots 0/1 (multi-entries may sit at interior levels). xas_alloc
    // left count 0; the store loop's update_node adds (2, 2).
    let r = unsafe {
        let mut xas = XaState::new_order(&xa, 0, 7);
        xas.store(xa_mk_value(5))
    };
    assert_eq!(r, 0);
    assert_eq!(node_cache().n_alloc, 1);
    let root = n(0);
    unsafe {
        assert_eq!(shift_of(root), 6); // the shift-6 root head
        assert_eq!(count_of(root), 2); // value + sibling slot
        assert_eq!(nr_values_of(root), 2); // (the arithmetic counts both)
        assert_eq!(slot(root, 0), xa_mk_value(5));
        assert_eq!(slot(root, 1), xa_mk_sibling(0));
    }
    // Loads across the pair (xas_descend's sibling follow).
    assert_eq!(unsafe { xa_load(&xa, 0) }, xa_mk_value(5));
    assert_eq!(unsafe { xa_load(&xa, 64) }, xa_mk_value(5));
    assert_eq!(unsafe { xa_load(&xa, 128) }, 0);

    // xa_erase at index 64 (the sibling position): xas_load follows
    // the sibling to offset 0, and the store's walk clears BOTH
    // slots (the sibling is not `!is_sibling` → the loop advances
    // past max through the sibling slot; count/values -2/-2 — the
    // baseline erases the whole multi-index entry).
    let old = unsafe { xa_erase(&xa, 64) };
    assert_eq!(old, xa_mk_value(5));
    unsafe {
        assert_eq!(slot(root, 0), 0);
        assert_eq!(slot(root, 1), 0);
        assert_eq!(count_of(root), 0); // before the free — node is freed
    }
    assert_eq!(cb_chain_ids(), vec![0]);
    assert_eq!(head(&xa), 0); // the !parent leg (xas_delete_node)
    let mut seq = 0u64;
    assert_eq!(gp(&mut seq), 0); // step 1: advance + accelerate
    assert_eq!(gp(&mut seq), 1); // step 2: DONE → invoke
    assert!(xa.is_empty());
    assert_eq!(node_cache().n_free, 1);
    assert_eq!(unsafe { xa_load(&xa, 0) }, 0);
}

// ---------------------------------------------------------------------------
// xas_free_nodes: an order-18 multi store at 0 replaces the root's
// slot-0 subtree; post-order free (deepest first).
// Tree: store(64) ⇒ id0 node6 + id1 leaf; store(262144) ⇒ expand
// id2(12) + id3(18), then create id4(12)@id3.slot1 + id5(6) + id6(0).
// ---------------------------------------------------------------------------

#[test]
fn order18_store_frees_subtree_postorder() {
    let _g = begin(16);
    let xa = XArray::new();
    unsafe {
        xa_store(&xa, 64, xa_mk_value(20), GFP_KERNEL);
        xa_store(&xa, 262144, xa_mk_value(30), GFP_KERNEL);
    }
    assert_eq!(node_cache().n_alloc, 7);
    assert_eq!(unsafe { xa_load(&xa, 64) }, xa_mk_value(20));
    assert_eq!(unsafe { xa_load(&xa, 262144) }, xa_mk_value(30));

    // order 18 at 0: shift 18, sibs 0. xas_create: expand(head
    // node18) returns 24 without growth (max 262143 <= max_index);
    // the loop steps 24→18 descending the head to id2 at
    // xa_head... the store replaces xa_head-side? NO — the loop's
    // final descend positions at (id3=node18, slot 0) with first ==
    // the id2 subtree.
    let r = unsafe {
        let mut xas = XaState::new_order(&xa, 0, 18);
        xas.store(xa_mk_value(40))
    };
    assert_eq!(r, xa_mk_node(n(2))); // the old subtree root
                                     // free_nodes(id2): walk id2.slot0 = id0(node6) → descend id0:
                                     // slot1 = id1(leaf): free id1 first, then id0, then id2.
    assert_eq!(cb_chain_ids(), vec![1, 0, 2]);
    assert_eq!(node_cache().n_free, 0); // RCU-pending only
    let mut seq = 0u64;
    assert_eq!(gp(&mut seq), 0); // step 1: the accelerate leg stamps
    assert_eq!(gp(&mut seq), 3); // step 2: DONE → invoke 3
    assert_eq!(node_cache().n_free, 3);

    // The survivor side is intact; Z covers 0..262143.
    assert_eq!(unsafe { xa_load(&xa, 64) }, xa_mk_value(40));
    assert_eq!(unsafe { xa_load(&xa, 0) }, xa_mk_value(40));
    assert_eq!(unsafe { xa_load(&xa, 262143) }, xa_mk_value(40));
    assert_eq!(unsafe { xa_load(&xa, 262144) }, xa_mk_value(30));
    // V30 is a SINGLE-index entry — its leaf's other slots stay NULL
    // (1234-style sibling reach does not apply).
    assert_eq!(unsafe { xa_load(&xa, 262188) }, 0);
}

// ---------------------------------------------------------------------------
// The xas_shrink promotion chain (xarray.c:445-480 via
// xas_delete_node:518): erasing the deep side empties the chain,
// then the root's SLOT-0 promotions run to the value head (the
// baseline's hardcoded `xa_entry_locked(xa, node, 0)` — the slot-0
// quirk, mirrored verbatim).
// ---------------------------------------------------------------------------

#[test]
fn erase_cascade_then_shrink_chain_to_value() {
    let _g = begin(8);
    let xa = XArray::new();
    unsafe {
        xa_store(&xa, 0, xa_mk_value(1), GFP_KERNEL);
        xa_store(&xa, 4096, xa_mk_value(2), GFP_KERNEL);
    }
    assert_eq!(node_cache().n_alloc, 5); // id0..id4 (derived above)

    let old = unsafe { xa_erase(&xa, 4096) };
    assert_eq!(old, xa_mk_value(2));
    // delete_node cascade: id4, id3; then shrink at the root id2:
    // id2 (slot0 = id1) → id1 (slot0 = id0) → id0 (slot0 = the
    // VALUE: head = V, slots[0] = RETRY, free id0).
    assert_eq!(cb_chain_ids(), vec![4, 3, 2, 1, 0]);
    assert_eq!(head(&xa), xa_mk_value(1));
    assert_eq!(unsafe { xa_load(&xa, 0) }, xa_mk_value(1));
    assert_eq!(unsafe { xa_load(&xa, 4096) }, 0);

    let mut seq = 0u64;
    assert_eq!(gp(&mut seq), 0); // step 1: advance + accelerate
    assert_eq!(gp(&mut seq), 5); // step 2: DONE → invoke 5
    assert_eq!(node_cache().n_free, 5);
    assert_eq!(node_cache().free_count(), 8); // all back

    // LIFO reuse (the SLUB head-pop model): the next allocations
    // come back in reverse free order: id0 first (freed last).
    // store(1234) with the VALUE head V1: max 1234 ⇒ expand allocs
    // leaf id0 (V1 wrapped, count/nv 1) then node6 id1 (max_index
    // 4095 ≥ 1234 stops it; RETURN 12); the create loop (order 0)
    // descends (1234 >> 6) & 63 = 19 and allocs the leaf id2.
    unsafe { xa_store(&xa, 1234, xa_mk_value(3), GFP_KERNEL) };
    assert_eq!(node_cache().n_alloc, 8); // 5 + three reuses
    assert_eq!(head(&xa), xa_mk_node(n(1))); // the shift-6 root
    unsafe {
        assert_eq!(shift_of(n(1)), 6);
        assert_eq!(slot(n(1), 0), xa_mk_node(n(0))); // V1's side
        assert_eq!(slot(n(0), 0), xa_mk_value(1));
        assert_eq!(slot(n(1), 19), xa_mk_node(n(2))); // (1234>>6)&63
        assert_eq!(slot(n(2), 18), xa_mk_value(3)); // 1234 & 63 = 18
    }
    assert_eq!(unsafe { xa_load(&xa, 0) }, xa_mk_value(1));
    assert_eq!(unsafe { xa_load(&xa, 1234) }, xa_mk_value(3));

    // Erase index 0: V1's leaf id0 empties → the cascade frees id0;
    // the root id1's count 2 → 1, so the loop breaks and shrink's
    // slot-0 inspection stops at the now-NULL slot 0 (head unchanged).
    let old = unsafe { xa_erase(&xa, 0) };
    assert_eq!(old, xa_mk_value(1));
    assert_eq!(head(&xa), xa_mk_node(n(1)));
    assert_eq!(cb_chain_ids(), vec![0]);
    assert_eq!(gp(&mut seq), 0);
    assert_eq!(gp(&mut seq), 1);
    assert_eq!(node_cache().n_free, 6);
    assert_eq!(unsafe { xa_load(&xa, 0) }, 0);
    assert_eq!(unsafe { xa_load(&xa, 1234) }, xa_mk_value(3));
}

// ---------------------------------------------------------------------------
// XA_FLAGS_TRACK_FREE (the __xa_store zero substitution + the
// xas_create node_mark_all + the __xa_store per-pass FREE-mark clear).
// ---------------------------------------------------------------------------

#[test]
fn track_free_zero_entries_and_mark_aggregate() {
    let _g = begin(8);
    // XA_FLAGS_ALLOC = TRACK_FREE | XA_FLAGS_MARK(XA_FREE_MARK)
    // (xarray.h:281) = 4 | (1<<24) at this config.
    let xa = XArray::new();
    xa.init_flags(4 | (1 << 24));
    assert!(xa_track_free(&xa));

    // store(64, NULL): __xa_store substitutes XA_ZERO_ENTRY; the
    // entry is non-NULL so xas_init_marks is NOT called; the fresh
    // nodes get node_mark_all(FREE); __xa_store then clears the
    // single position's mark.
    unsafe { xa_store(&xa, 64, 0, GFP_KERNEL) };
    let (root, leaf) = (n(0), n(1));
    unsafe {
        assert_eq!(slot(leaf, 0), XA_ZERO_ENTRY);
        assert_eq!(marks(leaf, 0), !1u64); // bit0 cleared (offset 0)
        assert_eq!(marks(root, 0), !0u64); // marked, never touched
    }
    // The xa_marked aggregate: XA_FLAGS_ALLOC's mark bit (1<<24) IS
    // the aggregate — it starts SET; node_mark_all never touches it
    // and the per-store xas_clear_mark walks stop at their node
    // (other bits remain) — so it stays set through the stores.
    assert!(xa.xa_marked(XA_FREE_MARK));
    // load: the zero entry reads as NULL (xa_zero_to_null).
    assert_eq!(unsafe { xa_load(&xa, 64) }, 0);

    // A real value at 0 (same leaf, offset... (64>>0)&63 side):
    // store(0... index 0 is in the OTHER leaf chunk — allocates
    // id2 + clear bit0 of ITS marks.
    unsafe { xa_store(&xa, 0, xa_mk_value(7), GFP_KERNEL) };
    assert_eq!(node_cache().n_alloc, 3);
    unsafe {
        assert_eq!(slot(n(2), 0), xa_mk_value(7));
        assert_eq!(marks(n(2), 0), !1u64);
    }

    // __xa_erase bypasses the substitution (the true NULL store):
    // xas_init_marks FIRES (the FREE-mark set-walk from (id1, 0)
    // falls THROUGH the marked nodes to the head → the xa_marked
    // aggregate SETS — the faithful path), then the slot goes NULL
    // with count -1 → the leaf empties.
    let old = unsafe { __xa_erase(&xa, 64) };
    // __xa_erase returns xas_result(xa_zero_to_null(xas_store(..)))
    // (xarray.c:1651-1657) — the erased ZERO entry surfaces as NULL
    // (faithful; the internal store loop still saw XA_ZERO_ENTRY).
    assert_eq!(old, 0);
    // The cascade (derived): id1 freed; id0's count 2 → 1 → break →
    // shrink (id0 count 1, slot0 = id2 node) promotes id2 to head
    // and frees id0; id2 (count 1, slot0 = V7, shift 0) → head = V7,
    // slot0 = RETRY, freed. cb order: id1, id0, id2.
    assert_eq!(cb_chain_ids(), vec![1, 0, 2]);
    assert_eq!(head(&xa), xa_mk_value(7));
    // The aggregate: set by the init_marks walk, then the id2 shrink
    // leg clears it (its slot-0 FREE mark was cleared post-store).
    assert!(!xa.xa_marked(XA_FREE_MARK));
    let mut seq = 0u64;
    assert_eq!(gp(&mut seq), 0);
    assert_eq!(gp(&mut seq), 3);
    assert_eq!(node_cache().n_free, 3);
    assert_eq!(unsafe { xa_load(&xa, 64) }, 0);
    assert_eq!(unsafe { xa_load(&xa, 0) }, xa_mk_value(7));
}

// ---------------------------------------------------------------------------
// The ENOMEM legs: xas_alloc's -ENOMEM error state + __xas_nomem's
// refill-and-retry loop (the __xa_store do/while) + the hard-fail
// XA_ERROR result.
// ---------------------------------------------------------------------------

#[test]
fn nomem_injection_retry_recovers() {
    let _g = begin(8);
    let xa = XArray::new();
    node_cache().fail_next = 1; // the create-loop's first alloc fails
    let old = unsafe { xa_store(&xa, 64, xa_mk_value(9), GFP_KERNEL) };
    assert_eq!(old, 0); // the retry SUCCEEDED
                        // Ops: alloc#1 (root) fails → xas ENOMEM → __xas_nomem allocs
                        // the refill (success) → retry: the refill becomes the root, a
                        // second alloc takes the leaf.
    assert_eq!(node_cache().n_fail, 1);
    assert_eq!(node_cache().n_alloc, 2);
    assert_eq!(unsafe { xa_load(&xa, 64) }, xa_mk_value(9));
    assert_eq!(head(&xa), xa_mk_node(n(0)));
}

#[test]
fn nomem_hard_fail_returns_xa_error() {
    let _g = begin(8);
    let xa = XArray::new();
    node_cache().fail_next = 5;
    let r = unsafe { xa_store(&xa, 64, xa_mk_value(9), GFP_KERNEL) };
    // XA_ERROR(-ENOMEM) (xarray.h:1371): (errno << 2) | 2.
    assert_eq!(r, xa_mk_internal(ENOMEM_ERR as u64));
    assert_eq!(xa_err(r), -12);
    assert!(xa.is_empty());
    // create's alloc fail + nomem's alloc fail = 2 attempts.
    assert_eq!(node_cache().n_fail, 2);
    assert_eq!(node_cache().n_alloc, 0);
    assert_eq!(unsafe { xa_load(&xa, 64) }, 0);
}

// ---------------------------------------------------------------------------
// xas_create_range (xarray.c:712-753): the literal walk semantics —
// the shift-0 walk loop breaks immediately at the leaf (the
// `node->shift >= shift` test), so a (128, sibs 127) range creates
// the path to 255 and the second create at 191 descends to the
// SAME chunk's... the literal trace (both sides' shared text):
// create(255) allocates root node6 + leaf@chunk3; 255 > 191 → 191;
// the up-walk no-ops (leaf shift 0 >= 0); create(191) with the stale
// (leaf, offset 63) position allocates nothing; 191 <= 191 ⇒
// SUCCESS. 2 allocations — the frozen behaviour (the C-oracle leg
// re-verifies it differentially).
// ---------------------------------------------------------------------------

#[test]
fn create_range_shift0_literal_walk() {
    let _g = begin(8);
    let xa = XArray::new();
    unsafe {
        let mut xas = XaState::new(&xa, 128);
        xas.xa_sibs = 127;
        xas.create_range();
        assert_eq!(xas.error(), 0);
        // The restore/success field rewrites (xarray.c:743-752).
        assert_eq!(xas.xa_index, 128);
        assert_eq!(xas.xa_shift, 0);
        assert_eq!(xas.xa_sibs, 127);
        assert_eq!(xas.xa_offset, 0); // xas_set_offset(128, leaf shift 0)
    }
    assert_eq!(node_cache().n_alloc, 2); // root + one leaf
    unsafe {
        assert_eq!(shift_of(n(0)), 6);
        assert_eq!(slot(n(0), 3), xa_mk_node(n(1))); // 255>>6 == 3
        assert_eq!(parent_of(n(1)), n(0));
    }
}

// ---------------------------------------------------------------------------
// The invariant fuzz: seeded LCG op scripts (S/R/G/F) over the
// shared index set — the tree-walk invariants + the shadow map +
// the cache conservation law, checked at every step.
// ---------------------------------------------------------------------------

fn walk_invariants(xa: &XArray) -> usize {
    // DFS from the head: returns the live node count.
    let h = head(xa);
    if h == 0 || !xa_is_node(h) {
        return 0;
    }
    let mut stack = vec![xa_to_node(h)];
    let mut seen: Vec<usize> = Vec::new();
    while let Some(node) = stack.pop() {
        let id = node_cache().id_of(node).expect("foreign node in the tree");
        assert!(!seen.contains(&id), "node reached twice");
        seen.push(id);
        unsafe {
            assert_eq!(
                count_of(node) as usize,
                (0..64).filter(|i| slot(node, *i) != 0).count(),
                "count != non-null slots on node {id}"
            );
            let mut nv = 0;
            for i in 0..64 {
                let e = slot(node, i);
                if xa_is_node(e) {
                    let child = xa_to_node(e);
                    assert_eq!(parent_of(child), node, "child parent link of {id}");
                    assert_eq!(offset_field(child), i as u8, "child offset of {id}");
                    stack.push(child);
                } else if xa_is_value(e) || xa_is_zero(e) || xa_is_sibling(e) {
                    nv += 1; // value-ish per the store arithmetic (siblings count)
                }
            }
            if shift_of(node) == 0 {
                assert_eq!(nr_values_of(node) as usize, nv, "nr_values of {id}");
            }
        }
    }
    // The root has no parent.
    unsafe {
        assert_eq!(parent_of(xa_to_node(head(xa))), 0, "root parent");
    }
    seen.len()
}

#[test]
fn mutation_invariant_fuzz() {
    for seed in [0xFEE1u64, 0xBEEF2026, 0xABCD_EF01] {
        let _g = begin(128);
        let xa = XArray::new();
        let mut state = seed;
        let mut next = move || {
            // xorshift64* — the 21b/21c LCG-pattern seeded stream.
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let indices = [0u64, 1, 63, 64, 4095, 4096, 4097, 4160, 1 << 18];
        let mut map: [Option<u64>; 9] = [None; 9];
        let mut gp_seq = 0u64;

        for step in 0..400 {
            let k = (next() % (indices.len() as u64 * 2 + 4)) as usize;
            if k < indices.len() {
                let i = indices[k];
                let v = xa_mk_value(i + 1);
                let old = unsafe { xa_store(&xa, i, v, GFP_KERNEL) };
                if xa_err(old) != 0 {
                    // A legitimately injected allocation failure
                    // (fail_next or pool exhaustion — the env model's
                    // documented NULL-ENOMEM equivalence): __xa_store
                    // returns XA_ERROR and the SLOT is unchanged (the
                    // baseline may keep partially created nodes —
                    // mirrored; the walk invariants cover them).
                    assert_eq!(xa_err(old), -12, "store err @ {k} step {step}");
                } else {
                    assert_eq!(old, map[k].unwrap_or(0), "store shadow @ {k} step {step}");
                    map[k] = Some(v);
                }
            } else if k < 2 * indices.len() {
                let i = indices[k - indices.len()];
                let old = unsafe { xa_erase(&xa, i) };
                assert_eq!(
                    old,
                    map[k - indices.len()].unwrap_or(0),
                    "erase shadow @ {k}"
                );
                map[k - indices.len()] = None;
            } else if k == 2 * indices.len() {
                gp(&mut gp_seq);
            } else if k == 2 * indices.len() + 1 {
                // One more GP tick. With the accelerate leg the
                // per-step invoke counts depend on the enqueue
                // interleaving — no per-tick assertion; the
                // conservation law below covers every step.
                gp(&mut gp_seq);
            } else if k == 2 * indices.len() + 2 {
                node_cache().fail_next = (next() % 3) as i32;
            } else {
                node_cache().fail_next = 0;
            }

            // The tree invariants.
            let live = walk_invariants(&xa);
            // Conservation: live + in-flight(pending callbacks) ==
            // allocs - frees.
            let inflight = {
                let rdp = rcu_data_this_cpu();
                rdp.cblist.n_cbs() as usize
            };
            let c = node_cache();
            assert_eq!(
                c.n_alloc as usize - c.n_free as usize,
                live + inflight,
                "cache conservation step {step} seed {seed}"
            );
            // The shadow map.
            for (j, i) in indices.iter().enumerate() {
                assert_eq!(
                    unsafe { xa_load(&xa, *i) },
                    map[j].unwrap_or(0),
                    "load shadow idx {i} step {step} seed {seed}"
                );
            }
        }
        // Drain and check the full conservation.
        for _ in 0..40 {
            gp(&mut gp_seq);
        }
        let live = walk_invariants(&xa);
        let c = node_cache();
        assert_eq!(
            c.n_alloc as usize - c.n_free as usize,
            live + rcu_data_this_cpu().cblist.n_cbs() as usize
        );
    }
}

// ---------------------------------------------------------------------------
// xas_destroy (xarray.c:270-281): the xa_alloc chain frees are
// SYNCHRONOUS (never published — no grace period).
// ---------------------------------------------------------------------------

#[test]
fn xas_destroy_frees_without_grace_period() {
    let _g = begin(8);
    let xa = XArray::new();
    unsafe {
        let mut xas = XaState::new(&xa, 1 << 18); // a deep path
        node_cache().fail_next = 1; // the create's first alloc fails
        let _ = xas.store(xa_mk_value(1)); // -ENOMEM
        assert_eq!(xas.error(), -12);
        assert_eq!(node_cache().n_fail, 1);
        // The refill (xas_nomem): xa_alloc = id0 with parent NULL.
        // (A second nomem would NOT chain — nomem with a non-ENOMEM
        // xa_node destroys first, xarray.c:302-305.)
        assert!(xas.nomem(GFP_KERNEL));
        assert_eq!(node_cache().n_alloc, 1);
        assert_eq!(node_cache().n_free, 0);
        assert!(rcu_data_this_cpu().cblist.head().is_null());
        // destroy: the xa_alloc chain freed SYNCHRONOUSLY via the
        // direct radix_tree_node_rcu_free call — no call_rcu, no GP
        // (xarray.c:270-280).
        xas.destroy();
        assert_eq!(node_cache().n_free, 1);
        assert_eq!(node_cache().free_count(), 8);
        assert!(rcu_data_this_cpu().cblist.head().is_null()); // no GP needed
    }
}

// ---------------------------------------------------------------------------
// x.5 (M-B.18f.4a): the cmpxchg/insert family
// (lib/xarray.c:1746-1826 + xarray.h:692/:778). Hand-derived from the
// frozen baseline; the C oracle (tools/oracle/xarray, ops I/M) pins the
// same semantics byte-exactly.
// ---------------------------------------------------------------------------

#[test]
fn insert_matrix() {
    let _g = begin(8);
    let xa = XArray::new();
    unsafe {
        // Fresh insert (direct-root value): 0.
        assert_eq!(xa_insert(&xa, 3, xa_mk_value(7), GFP_KERNEL), 0);
        assert_eq!(xa_load(&xa, 3), xa_mk_value(7));
        // Duplicate: the raw cmpxchg sees curr != NULL -> -EBUSY.
        assert_eq!(xa_insert(&xa, 3, xa_mk_value(9), GFP_KERNEL), -16);
        assert_eq!(xa_load(&xa, 3), xa_mk_value(7));
        // Insert NULL stores a ZERO_ENTRY (the reserve shape): the
        // load reads NULL, the NEXT insert is -EBUSY anyway.
        assert_eq!(xa_insert(&xa, 5, 0, GFP_KERNEL), 0);
        assert_eq!(xa_load(&xa, 5), 0); // zero_to_null view
        assert_eq!(xa_insert(&xa, 5, xa_mk_value(4), GFP_KERNEL), -16);
        // cmpxchg against the reserved slot: raw curr = ZERO_ENTRY
        // != old(NULL) -> NO store; __xa_cmpxchg's xa_zero_to_null
        // converts the RETURN to NULL (the false-success quirk — but
        // the slot is unchanged: the next insert still EBUSYs).
        assert_eq!(xa_cmpxchg(&xa, 5, 0, xa_mk_value(6), GFP_KERNEL), 0);
        assert_eq!(xa_insert(&xa, 5, xa_mk_value(6), GFP_KERNEL), -16);
    }
}

#[test]
fn cmpxchg_matrix() {
    let _g = begin(8);
    let xa = XArray::new();
    unsafe {
        assert_eq!(xa_store(&xa, 3, xa_mk_value(8), GFP_KERNEL), 0);
        // Match: returns the OLD, stores the new.
        assert_eq!(
            xa_cmpxchg(&xa, 3, xa_mk_value(8), xa_mk_value(9), GFP_KERNEL),
            xa_mk_value(8)
        );
        assert_eq!(xa_load(&xa, 3), xa_mk_value(9));
        // Mismatch: returns the CURRENT, no store.
        assert_eq!(
            xa_cmpxchg(&xa, 3, xa_mk_value(8), xa_mk_value(7), GFP_KERNEL),
            xa_mk_value(9)
        );
        assert_eq!(xa_load(&xa, 3), xa_mk_value(9));
        // No-op swap (old == new == curr): the store re-runs
        // (identity), returns old.
        assert_eq!(
            xa_cmpxchg(&xa, 3, xa_mk_value(9), xa_mk_value(9), GFP_KERNEL),
            xa_mk_value(9)
        );
        // cmpxchg-to-NULL ERASES (no ZERO_ENTRY substitution unlike
        // __xa_store's track-free leg): the node frees, the head
        // shrinks to NULL.
        assert_eq!(
            xa_cmpxchg(&xa, 3, xa_mk_value(9), 0, GFP_KERNEL),
            xa_mk_value(9)
        );
        assert_eq!(xa_load(&xa, 3), 0);
        assert!(xa.xa_head.load(core::sync::atomic::Ordering::Relaxed) == 0);
    }
}

#[test]
fn insert_enomem_legs() {
    let _g = begin(8);
    let xa = XArray::new();
    unsafe {
        // The match-leg store at 64 (empty tree) needs one node:
        // the create fails (1), the __xas_nomem refill fails (2),
        // the loop exits with the xas error -> xas_result ->
        // __xa_insert decodes xa_err = -12.
        node_cache().fail_next = 2;
        assert_eq!(xa_insert(&xa, 64, xa_mk_value(5), GFP_KERNEL), -12);
        assert_eq!(xa_load(&xa, 64), 0);
        assert_eq!(node_cache().n_fail, 2);
        // The MISMATCH leg never allocates: the armed knob stays
        // untouched (no consumption).
        assert_eq!(
            xa_cmpxchg(&xa, 64, xa_mk_value(5), xa_mk_value(6), GFP_KERNEL),
            0
        );
        assert_eq!(node_cache().n_fail, 2);
        // Disarm: the same insert now succeeds.
        node_cache().fail_next = 0;
        assert_eq!(xa_insert(&xa, 64, xa_mk_value(5), GFP_KERNEL), 0);
        assert_eq!(xa_load(&xa, 64), xa_mk_value(5));
    }
}

#[test]
fn cmpxchg_track_free_legs() {
    let _g = begin(8);
    let xa = XArray::new();
    xa.xa_flags
        .store(XA_FLAGS_TRACK_FREE, core::sync::atomic::Ordering::Relaxed);
    unsafe {
        // track-free: the store NULL -> ZERO_ENTRY substitution.
        assert_eq!(xa_store(&xa, 9, 0, GFP_KERNEL), 0);
        // insert onto the reserved slot: -EBUSY (curr ZERO != NULL).
        assert_eq!(xa_insert(&xa, 9, xa_mk_value(5), GFP_KERNEL), -16);
        // The cmpxchg NULL->value FREE_MARK-clear leg (entry &&
        // !curr with track-free): the deep index builds the path.
        assert_eq!(xa_cmpxchg(&xa, 70000, 0, xa_mk_value(4), GFP_KERNEL), 0);
        assert_eq!(xa_load(&xa, 70000), xa_mk_value(4));
    }
}
