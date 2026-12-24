// SPDX-License-Identifier: GPL-2.0-only
// B4b PRE-EDIT repro (run against the pre-B4b tree, HEAD d122229,
// as tests appended to slab_tests.rs — witness log
// `repro-before-65th-partial.log`: both assertions PASSED, i.e. the
// invented `NodeListOverflow` was RAISED by the 65th add and by the
// production `alloc_from_new_slab` take. The pinned chain
// (`__add_partial`, slub.c:3603-3610 — list_add of slab_list) has no
// capacity: upstream cannot produce these failures. Re-anchored
// success pins after the move: n1 (100-record chain), bk3 (take with
// 100 members), free_tests smp_slab_free_partial_add_beyond_old_cap,
// shrink_tests chain surgery.)

#[test]
fn repro_b4b_65th_partial_overflow() {
    let mut lists = NodeLists::new();
    for i in 0..64u64 {
        lists.add_partial(1000 + i).unwrap();
    }
    assert_eq!(lists.partial_len(), 64);
    let r = lists.add_partial(1064);
    assert!(
        matches!(r, Err(SlabError::NodeListOverflow)),
        "witness (mismatch — the pin chains unbounded): {r:?}"
    );
}

#[test]
fn repro_b4b_65th_take_through_alloc_from_new_slab() {
    let mut model = seeded_model();
    let mut lists = NodeLists::new();
    for i in 0..64u64 {
        lists.add_partial(0x9000 + i).unwrap();
    }
    let base = 0x700u64;
    slabmem::init_slab(&mut model, base, 0, 0, 16, 64, 32).unwrap();
    let mut s = test_cache("t", 40, 64, 0, gfp::GFP_COMP, oo(0, 16), oo(0, 16));
    s.offset = 32;
    let mut out = [0u64; 16];
    let r = alloc_from_new_slab(&mut model, &mut lists, &s, base, &mut out, 1);
    assert!(
        matches!(r, Err(SlabError::NodeListOverflow)),
        "witness (mismatch — the production take cannot fail this way): {r:?}"
    );
}
