// SPDX-License-Identifier: GPL-2.0-only
//! M-B.21b host tests — the segcblist mirror (design
//! docs/design/rcu-callback-slice.md §5 inc 21b). Layout pins are
//! hand-derived from the pinned baseline structs; behavior tests walk
//! the baseline operations with cited expectations; the scripted fuzz
//! drives the legal operation combos (the enqueue/entrain/accelerate/
//! advance + the CPU-hotplug merge flow) and checks the structural
//! invariants (len == sum seglen, the chain walk == n_cbs, the
//! tail-position monotonicity + boundaries == segment lengths, and
//! "RCU_WAIT_TAIL cannot be empty unless RCU_NEXT_READY_TAIL is also
//! empty" — include/linux/rcu_segcblist.h:51-52).

// The C's raw-pointer identity tests (`tails[i] == tails[j]`, the
// head-slot address comparisons) are kept verbatim — the ptr_eq lint
// would only rename the same address test.
#![allow(clippy::ptr_eq)]
// The Box is DELIBERATE: stable per-head addresses across the pool's
// own storage (the C's individually-allocated rcu_heads).
#![allow(clippy::vec_box)]

use core::mem::{align_of, offset_of, size_of};
use core::ptr;
use rcu::*;

// ---- the layout pins (hand-derived from the C structs, x86-64) ----

#[test]
fn layout_pins() {
    // struct callback_head (types.h:254-257): next@0, func@8, size 16.
    assert_eq!(size_of::<RcuHead>(), 16);
    assert_eq!(offset_of!(RcuHead, next), 0);
    assert_eq!(offset_of!(RcuHead, func), 8);
    // struct rcu_gp_seq (rcupdate.h:61-64): norm@0, exp@8, size 16.
    assert_eq!(size_of::<RcuGpSeq>(), 16);
    assert_eq!(offset_of!(RcuGpSeq, norm), 0);
    assert_eq!(offset_of!(RcuGpSeq, exp), 8);
    // struct rcu_cblist (rcu_segcblist.h:24-28): head@0, tail@8,
    // len@16, size 24.
    assert_eq!(size_of::<RcuCblist>(), 24);
    assert_eq!(RcuCblist::HEAD_OFFSET, 0);
    assert_eq!(RcuCblist::TAIL_OFFSET, 8);
    assert_eq!(offset_of!(RcuCblist, len), 16);
    // struct rcu_segcblist (rcu_segcblist.h:183-193, plain-long len —
    // NOCB unset): head@0, tails[4]@8, gp_seq[4]@40, len@104,
    // seglen[4]@112, flags@144, size 152, align 8.
    assert_eq!(size_of::<SegCbList>(), 152);
    assert_eq!(align_of::<SegCbList>(), 8);
    assert_eq!(SegCbList::HEAD_OFFSET, 0);
    assert_eq!(SegCbList::TAIL_OFFSET, 8);
    assert_eq!(offset_of!(SegCbList, gp_seq), 40);
    assert_eq!(offset_of!(SegCbList, len), 104);
    assert_eq!(offset_of!(SegCbList, seglen), 112);
    assert_eq!(offset_of!(SegCbList, flags), 144);
    // The constants.
    assert_eq!((RCU_DONE_TAIL, RCU_WAIT_TAIL), (0, 1));
    assert_eq!((RCU_NEXT_READY_TAIL, RCU_NEXT_TAIL), (2, 3));
    assert_eq!(RCU_CBLIST_NSEGS, 4);
    assert_eq!((SEGCBLIST_ENABLED, SEGCBLIST_OFFLOADED), (1, 2));
    assert_eq!((RCU_GET_STATE_COMPLETED, RCU_GET_STATE_NOT_TRACKED), (1, 2));
    assert_eq!(
        (RCU_SEQ_CTR_SHIFT, RCU_SEQ_STATE_MASK, RCU_SEQ_GP),
        (2, 3, 4)
    );
}

// ---- the chain/segment inspection helpers ----

/// A pool of stably-addressed callback heads (the C's embedded
/// rcu_heads; the Box addresses never move).
struct Pool(Vec<Box<RcuHead>>);

impl Pool {
    fn new(n: usize) -> Self {
        Pool(
            (0..n)
                .map(|_| {
                    Box::new(RcuHead {
                        next: ptr::null_mut(),
                        func: None,
                    })
                })
                .collect(),
        )
    }
    fn ptr(&mut self, id: usize) -> *mut RcuHead {
        Box::as_mut_ptr(&mut self.0[id])
    }
    fn id_of(&self, p: *mut RcuHead) -> usize {
        self.0
            .iter()
            .position(|b| Box::as_ptr(b) == p)
            .unwrap_or_else(|| panic!("foreign head pointer"))
    }
}

/// Walk the chain from `start`, return the pool ids in order.
fn chain_ids(mut p: *mut RcuHead, pool: &Pool) -> Vec<usize> {
    let mut out = Vec::new();
    while !p.is_null() {
        let id = pool.id_of(p);
        out.push(id);
        unsafe {
            p = (*p).next;
        }
        assert!(out.len() <= 4096, "cycle in the callback chain");
    }
    out
}

/// The position of a tail slot along the full chain: 0 for &head,
/// k+1 when the slot is the `next` of pool slot k.
fn tail_pos(t: *mut *mut RcuHead, s: &SegCbList, pool: &Pool) -> usize {
    if t == s.head_slot() as *mut *mut RcuHead {
        return 0;
    }
    for (k, b) in pool.0.iter().enumerate() {
        if t == &raw const b.next as *mut *mut RcuHead {
            return k + 1;
        }
    }
    panic!("tail slot aliases nothing in the pool/segcblist")
}

/// The four segment boundaries along the chain (positions of the
/// tail slots).
fn bounds(s: &SegCbList, pool: &Pool) -> [usize; RCU_CBLIST_NSEGS] {
    core::array::from_fn(|i| tail_pos(s.tails()[i], s, pool))
}

/// The structural invariants of a quiesced segcblist (no extraction
/// in flight).
fn check_quiescent(s: &SegCbList, pool: &Pool) {
    // len == the sum of the segment lengths.
    assert_eq!(s.n_cbs(), s.n_segment_cbs(), "len == sum seglen");
    // The chain walk matches n_cbs.
    let chain = chain_ids(s.head(), pool);
    assert_eq!(chain.len() as i64, s.n_cbs(), "chain == n_cbs");
    // The tail positions are monotonic; the NEXT tail terminates the
    // chain.
    let b = bounds(s, pool);
    for i in 1..RCU_CBLIST_NSEGS {
        assert!(b[i - 1] <= b[i], "tail monotonicity: {b:?}");
    }
    assert_eq!(b[RCU_NEXT_TAIL], chain.len(), "NEXT tail terminates");
    // segment lengths == boundary differences.
    let mut prev = 0;
    for i in 0..RCU_CBLIST_NSEGS {
        assert_eq!(
            s.get_seglen(i),
            (b[i] - prev) as i64,
            "seglen[{i}] vs bounds {b:?}"
        );
        prev = b[i];
    }
    // "RCU_WAIT_TAIL cannot be empty unless RCU_NEXT_READY_TAIL is
    // also empty" (rcu_segcblist.h:51-52) — i.e. a non-empty
    // NEXT_READY implies a non-empty WAIT (the converse is legal —
    // post-accelerate WAIT-only is the normal state).
    if !s.segempty(RCU_NEXT_READY_TAIL) {
        assert!(!s.segempty(RCU_WAIT_TAIL), "WAIT/NEXT_READY");
    }
}

// ---- behavior tests ----

#[test]
fn init_enables_and_aliases() {
    let mut s = SegCbList::zeroed();
    let empty_pool = Pool::new(1);
    s.init();
    assert!(s.is_enabled());
    assert_eq!(s.n_cbs(), 0);
    assert!(s.is_empty());
    for i in 0..RCU_CBLIST_NSEGS {
        assert_eq!(s.get_seglen(i), 0);
        assert_eq!(
            s.tails()[i],
            s.head_slot().cast_mut(),
            "tail {i} aliases head"
        );
    }
    assert!(!s.ready_cbs());
    assert!(!s.pend_cbs());
    assert!(s.first_cb().is_null());
    assert!(s.first_pend_cb().is_null());
    assert!(s.nextgp().is_none());
    check_quiescent(&s, &empty_pool);
    // disable clears the ENABLED bit (rcu_segcblist.c:257-263).
    s.disable();
    assert!(!s.is_enabled());
    s.init();
    assert!(s.is_enabled());
}

#[test]
fn enqueue_is_fifo_in_next() {
    let mut pool = Pool::new(4);
    let mut s = SegCbList::zeroed();
    s.init();
    unsafe {
        for id in 0..4 {
            s.enqueue(pool.ptr(id));
        }
    }
    // All callbacks land in the NEXT segment (rcu_segcblist.c:334),
    // FIFO (the tail splices :336-338).
    assert_eq!(chain_ids(s.head(), &pool), vec![0, 1, 2, 3]);
    assert_eq!(
        [
            s.get_seglen(0),
            s.get_seglen(1),
            s.get_seglen(2),
            s.get_seglen(3)
        ],
        [0, 0, 0, 4]
    );
    assert_eq!(s.n_cbs(), 4);
    assert_eq!(s.first_pend_cb(), pool.ptr(0));
    check_quiescent(&s, &pool);
}

#[test]
fn entrain_lands_in_the_oldest_open_segment() {
    let mut pool = Pool::new(8);
    let mut s = SegCbList::zeroed();
    s.init();
    // empty -> false, no change (rcu_segcblist.c:356-357).
    unsafe { assert!(!s.entrain(pool.ptr(0))) };
    assert_eq!(s.n_cbs(), 0);

    unsafe {
        for id in 0..2 {
            s.enqueue(pool.ptr(id));
        }
        // entrain while NEXT is the last non-empty segment.
        assert!(s.entrain(pool.ptr(2)));
    }
    assert_eq!(chain_ids(s.head(), &pool), vec![0, 1, 2]);
    assert_eq!(s.n_cbs(), 3);
    check_quiescent(&s, &pool);

    // Accelerate (labels the WAIT segment, empties NEXT), then
    // entrain must land in the OLD segment (the i-scan :361-363).
    let gs = RcuGpSeq {
        norm: 100,
        exp: RCU_GET_STATE_NOT_TRACKED,
    };
    assert!(s.accelerate(&gs));
    assert_eq!(s.get_seglen(RCU_WAIT_TAIL), 3);
    assert_eq!(s.get_seglen(RCU_NEXT_TAIL), 0);
    unsafe { assert!(s.entrain(pool.ptr(3))) };
    assert_eq!(chain_ids(s.head(), &pool), vec![0, 1, 2, 3]);
    assert_eq!(s.get_seglen(RCU_WAIT_TAIL), 4);
    assert_eq!(s.n_cbs(), 4);
    check_quiescent(&s, &pool);
}

#[test]
fn accelerate_labels_and_merges() {
    let mut pool = Pool::new(4);
    let mut s = SegCbList::zeroed();
    s.init();
    let gs = RcuGpSeq {
        norm: 100,
        exp: RCU_GET_STATE_NOT_TRACKED,
    };
    // Nothing pending -> false (:549-550).
    assert!(!s.accelerate(&gs));
    unsafe {
        s.enqueue(pool.ptr(0));
        s.enqueue(pool.ptr(1));
    }
    assert!(s.accelerate(&gs));
    // The NEXT segment merged into the WAIT segment (i = 1), labelled
    // (:604-608): tails 1..3 collapse onto the NEXT tail.
    assert_eq!(
        [
            s.get_seglen(0),
            s.get_seglen(1),
            s.get_seglen(2),
            s.get_seglen(3)
        ],
        [0, 2, 0, 0]
    );
    assert_eq!(s.gp_seq[RCU_WAIT_TAIL], gs);
    assert_eq!(s.gp_seq[RCU_NEXT_READY_TAIL], gs);
    assert_eq!(s.tails()[1], s.tails()[3]);
    assert_eq!(s.tails()[2], s.tails()[3]);
    assert_eq!(s.n_cbs(), 2);
    check_quiescent(&s, &pool);

    // accelerate with a NEWER gp: the scan finds all segments at-or-
    // after gs -> false (:589-591), no change.
    let newer = RcuGpSeq {
        norm: 200,
        exp: RCU_GET_STATE_NOT_TRACKED,
    };
    assert!(!s.accelerate(&newer));
    assert_eq!(s.gp_seq[RCU_WAIT_TAIL], gs);
    check_quiescent(&s, &pool);
}

#[test]
fn advance_moves_done_and_compacts() {
    let mut pool = Pool::new(8);
    let mut s = SegCbList::zeroed();
    s.init();
    let gs = RcuGpSeq {
        norm: 100,
        exp: RCU_GET_STATE_NOT_TRACKED,
    };
    unsafe {
        s.enqueue(pool.ptr(0));
        s.enqueue(pool.ptr(1));
        s.enqueue(pool.ptr(2));
    }
    s.accelerate(&gs);

    // GP NOT done (99 < 100, both halves): advance changes nothing.
    let mut gp = GpPollState {
        root_gp_seq: 99,
        expedited_sequence: 99,
    };
    s.advance(&gp);
    assert_eq!(s.get_seglen(RCU_WAIT_TAIL), 3);
    assert_eq!(s.get_seglen(RCU_DONE_TAIL), 0);
    assert!(!s.ready_cbs());
    check_quiescent(&s, &pool);

    // GP done (100): the WAIT segment moves to DONE; the compaction
    // pulls the (empty) NEXT_READY up (here everything moves).
    gp.root_gp_seq = 104;
    s.advance(&gp);
    assert_eq!(
        [
            s.get_seglen(0),
            s.get_seglen(1),
            s.get_seglen(2),
            s.get_seglen(3)
        ],
        [3, 0, 0, 0]
    );
    assert!(s.ready_cbs());
    assert!(!s.pend_cbs());
    check_quiescent(&s, &pool);

    // Enqueue + accelerate again; the second GP moves segment-wise:
    // DONE (3) + WAIT (2) coexist.
    unsafe {
        s.enqueue(pool.ptr(3));
        s.enqueue(pool.ptr(4));
    }
    let gs2 = RcuGpSeq {
        norm: 120,
        exp: RCU_GET_STATE_NOT_TRACKED,
    };
    s.accelerate(&gs2);
    assert_eq!(s.get_seglen(RCU_DONE_TAIL), 3);
    assert_eq!(s.get_seglen(RCU_WAIT_TAIL), 2);
    // 119 < 120: the second batch stays.
    let mut gp2 = GpPollState {
        root_gp_seq: 119,
        expedited_sequence: 119,
    };
    s.advance(&gp2);
    assert_eq!(s.get_seglen(RCU_DONE_TAIL), 3);
    assert_eq!(s.get_seglen(RCU_WAIT_TAIL), 2);
    // 120: all done.
    gp2.root_gp_seq = 120;
    s.advance(&gp2);
    assert_eq!(s.get_seglen(RCU_DONE_TAIL), 5);
    assert_eq!(s.get_seglen(RCU_WAIT_TAIL), 0);
    check_quiescent(&s, &pool);
    // DONE order preserved: 0,1,2 then 3,4.
    assert_eq!(chain_ids(s.head(), &pool), vec![0, 1, 2, 3, 4]);
}

#[test]
fn extract_insert_done_roundtrip() {
    let mut pool = Pool::new(4);
    let mut s = SegCbList::zeroed();
    s.init();
    let gs = RcuGpSeq {
        norm: 8,
        exp: RCU_GET_STATE_NOT_TRACKED,
    };
    unsafe {
        for id in 0..3 {
            s.enqueue(pool.ptr(id));
        }
    }
    s.accelerate(&gs);
    let gp = GpPollState {
        root_gp_seq: 8,
        expedited_sequence: 8,
    };
    s.advance(&gp);
    assert!(s.ready_cbs());

    // Extract the done segment (rcu_segcblist.c:375-397): the
    // cblist takes the chain; the len KEEPS its old value (the
    // documented disagree — insert_count owns it).
    let mut cb = RcuCblist::zeroed();
    cb.init();
    unsafe { s.extract_done_cbs(&mut cb) };
    assert_eq!(cb.len, 3);
    assert_eq!(chain_ids(cb.head(), &pool), vec![0, 1, 2]);
    assert!(s.head().is_null());
    assert_eq!(s.get_seglen(RCU_DONE_TAIL), 0);
    assert_eq!(s.n_cbs(), 3); // the documented disagree
    for i in 0..RCU_CBLIST_NSEGS {
        assert_eq!(s.tails()[i], s.head_slot().cast_mut(), "aliases re-pointed");
    }

    // Insert onto a fresh list: counts THEN the list (:637-640).
    let mut s2 = SegCbList::zeroed();
    s2.init();
    s2.insert_count(&cb);
    unsafe { s2.insert_done_cbs(&mut cb) };
    assert_eq!(s2.n_cbs(), 3);
    assert_eq!(chain_ids(s2.head(), &pool), vec![0, 1, 2]);
    assert_eq!(s2.get_seglen(RCU_DONE_TAIL), 3);
    assert!(cb.head().is_null());
    check_quiescent(&s2, &pool);
}

#[test]
fn extract_insert_pend_roundtrip() {
    let mut pool = Pool::new(4);
    let mut s = SegCbList::zeroed();
    s.init();
    let gs = RcuGpSeq {
        norm: 8,
        exp: RCU_GET_STATE_NOT_TRACKED,
    };
    unsafe {
        for id in 0..3 {
            s.enqueue(pool.ptr(id));
        }
    }
    s.accelerate(&gs);

    // Extract the pending (all of it): the cblist takes the chain
    // (:403-420); the segcblist empties but keeps len.
    let mut cb = RcuCblist::zeroed();
    cb.init();
    unsafe { s.extract_pend_cbs(&mut cb) };
    assert_eq!(cb.len, 3);
    assert_eq!(chain_ids(cb.head(), &pool), vec![0, 1, 2]);
    assert!(s.head().is_null());
    assert!(!s.pend_cbs());
    for i in 0..RCU_CBLIST_NSEGS {
        assert_eq!(s.get_seglen(i), 0);
    }

    // Re-insert as pending on a fresh list: the pending lands in NEXT
    // (rcu_segcblist.c:455-465).
    let mut s2 = SegCbList::zeroed();
    s2.init();
    s2.insert_count(&cb);
    unsafe { s2.insert_pend_cbs(&mut cb) };
    assert_eq!(s2.n_cbs(), 3);
    assert_eq!(chain_ids(s2.head(), &pool), vec![0, 1, 2]);
    assert_eq!(s2.get_seglen(RCU_NEXT_TAIL), 3);
    check_quiescent(&s2, &pool);

    // nextgp (rcu_segcblist.c:313-320): accelerate s2 then read.
    assert!(s2.accelerate(&gs)); // NEXT (3) merges into WAIT, labelled
    assert_eq!(s2.get_seglen(RCU_WAIT_TAIL), 3);
    assert_eq!(s2.nextgp(), Some(gs));
}

#[test]
fn merge_moves_everything_and_reinits_src() {
    let mut pool = Pool::new(8);
    let mut dst = SegCbList::zeroed();
    dst.init();
    let mut src = SegCbList::zeroed();
    src.init();
    unsafe {
        dst.enqueue(pool.ptr(0));
        dst.enqueue(pool.ptr(1));
        src.enqueue(pool.ptr(2));
    }
    let gs = RcuGpSeq {
        norm: 40,
        exp: RCU_GET_STATE_NOT_TRACKED,
    };
    src.accelerate(&gs); // src's 1 cb -> WAIT
                         // SAFETY: initialized stationary lists, heads owned by the live pool.
    unsafe {
        dst.merge(&mut src);
    }
    // dst: 0,1 (NEXT) then 2 (appended by insert_pend) — len 3.
    assert_eq!(chain_ids(dst.head(), &pool), vec![0, 1, 2]);
    assert_eq!(dst.n_cbs(), 3);
    // src: re-initialized (rcu_segcblist.c:642).
    assert!(src.is_enabled());
    assert_eq!(src.n_cbs(), 0);
    assert!(src.head().is_null());
    for i in 0..RCU_CBLIST_NSEGS {
        assert_eq!(src.tails()[i], src.head_slot().cast_mut());
    }
    check_quiescent(&dst, &pool);
    check_quiescent(&src, &pool);
}

#[test]
fn poll_full_semantics() {
    // The norm == COMPLETED short-circuit (tree.c:3624).
    let gp = GpPollState {
        root_gp_seq: 0,
        expedited_sequence: 0,
    };
    assert!(gp.poll_full(&RcuGpSeq {
        norm: RCU_GET_STATE_COMPLETED,
        exp: RCU_GET_STATE_NOT_TRACKED
    }));
    // exp == COMPLETED also completes (:3626).
    assert!(gp.poll_full(&RcuGpSeq {
        norm: 1000,
        exp: RCU_GET_STATE_COMPLETED
    }));
    // norm pending (a 1-gp lag — INSIDE the done_exact guard band),
    // exp NOT_TRACKED -> false (:3627 guard). NOTE: done_exact
    // (rcu.h:182-188) deliberately reports completion for lags of 2+
    // GPs (possible only across a counter wrap) — the baseline
    // semantics, mirrored.
    let gpx = GpPollState {
        root_gp_seq: 999,
        expedited_sequence: 999,
    };
    assert!(!gpx.poll_full(&RcuGpSeq {
        norm: 1000,
        exp: RCU_GET_STATE_NOT_TRACKED
    }));
    // norm done (root >= norm) -> true.
    let gp2 = GpPollState {
        root_gp_seq: 1000,
        expedited_sequence: 0,
    };
    assert!(gp2.poll_full(&RcuGpSeq {
        norm: 1000,
        exp: RCU_GET_STATE_NOT_TRACKED
    }));
}

#[test]
fn rcu_seq_arithmetic() {
    // rcu_seq_ctr / rcu_seq_state (rcu.h:78-91).
    assert_eq!(rcu_seq_ctr(0b10100), 0b101);
    assert_eq!(rcu_seq_state(0b10100), 0);
    assert_eq!(rcu_seq_state(0b10111), 3);
    // rcu_seq_done_exact (rcu.h:182-188) — the ULONG_CMP wrap model.
    assert!(rcu_seq_done_exact(100, 100)); // equal
    assert!(rcu_seq_done_exact(104, 100)); // ahead
    assert!(!rcu_seq_done_exact(96, 100)); // behind (outside guard)
    assert!(!rcu_seq_done_exact(92, 100)); // one full gp behind
    assert!(rcu_seq_done_exact(91, 100)); // past the 2-gp guard band
                                          // wrap: snapshot near MAX, current just past the wrap -> done.
    assert!(rcu_seq_done_exact(8, u64::MAX - 3));
}

// ---- the scripted fuzz (legal op combos, seeded LCG) ----

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> usize {
        (self.next() % n) as usize
    }
}

#[test]
fn scripted_fuzz_invariants() {
    // Seeds pinned (the oracle replays the identical script — 21c).
    for seed in [1u64, 20261217, 0xABCD, 7, 99991] {
        let mut rng = Lcg(seed);
        // Callback heads are NEVER recycled while queued (no callback
        // invocation in this slice) — a fixed supply per run.
        let mut pool = Pool::new(256);
        let mut alloc = 0usize;
        let mut s = SegCbList::zeroed();
        s.init();
        let mut gp = GpPollState {
            root_gp_seq: 4,
            expedited_sequence: 4,
        };
        let mut next_gp = 8u64;

        for _step in 0..600 {
            match rng.below(10) {
                0..=2 => {
                    if alloc < 256 {
                        unsafe { s.enqueue(pool.ptr(alloc)) };
                        alloc += 1;
                    }
                }
                3 => {
                    // entrain (a fresh head — the barrier-style use).
                    if alloc < 256 && s.n_cbs() > 0 {
                        unsafe {
                            assert!(s.entrain(pool.ptr(alloc)));
                        }
                        alloc += 1;
                    }
                }
                4..=5 => {
                    // GP advance (the clock moves).
                    gp.root_gp_seq = gp.root_gp_seq.wrapping_add(4);
                    s.advance(&gp);
                }
                6 => {
                    // accelerate with a snapshot ahead of the clock.
                    let gs = RcuGpSeq {
                        norm: next_gp.wrapping_add(8),
                        exp: RCU_GET_STATE_NOT_TRACKED,
                    };
                    if s.accelerate(&gs) {
                        next_gp = next_gp.wrapping_add(4);
                    }
                }
                7 => {
                    // advance at the current state.
                    s.advance(&gp);
                }
                _ => {
                    // The CPU-hotplug merge flow (rcu_segcblist.c:
                    // 614-643): sweep the WHOLE segcblist into a
                    // freshly-initialized list and sweep back (merge
                    // re-inits the src — the sweep-back restores the
                    // primary list with its contents).
                    let mut t = SegCbList::zeroed();
                    t.init();
                    // SAFETY: initialized stationary lists, heads owned by the live pool.
                    unsafe {
                        t.merge(&mut s);
                    }
                    check_quiescent(&t, &pool);
                    check_quiescent(&s, &pool);
                    // SAFETY: initialized stationary lists, heads owned by the live pool.
                    unsafe {
                        s.merge(&mut t);
                    }
                    assert_eq!(t.n_cbs(), 0);
                    // The chain survived both sweeps.
                    let _ = chain_ids(s.head(), &pool);
                }
            }
            check_quiescent(&s, &pool);
        }
    }
}
