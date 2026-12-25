// SPDX-License-Identifier: GPL-2.0-only
//! M-B.21c host tests — the call_rcu enqueue sequence (the
//! __call_rcu_common + call_rcu_core reference-config path; design
//! docs/design/rcu-callback-slice.md §5 inc 21c). The oracle
//! (tools/oracle/rcu) replays the identical scenario scripts against
//! the frozen C.

use core::ptr;
use rcu::gp::Machine;
use rcu::*;

// The callback identity checks (fn-pointer equality/casts) are the
// whole point of the func-storage tests — same-binary function
// identity, the oracle's fnid model.
#[allow(clippy::fn_to_numeric_cast_any)]
fn fnid(f: Option<unsafe fn(*mut RcuHead)>) -> usize {
    f.map(|g| g as usize).unwrap_or(0)
}

fn head() -> Box<RcuHead> {
    Box::new(RcuHead {
        next: ptr::null_mut(),
        func: None,
    })
}

// Compare the exact stored pointers. Reifying the same function
// again can yield a different address (including under Miri).
static CB_A: unsafe fn(*mut RcuHead) = cb_a;
static CB_B: unsafe fn(*mut RcuHead) = cb_b;

thread_local!(static TRACE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) });
fn cb_a(_h: *mut RcuHead) {
    TRACE.set(1);
}
fn cb_b(_h: *mut RcuHead) {
    TRACE.set(2);
}

fn cblist_state(s: &SegCbList) -> (i64, [i64; 4], bool, bool) {
    (
        s.n_cbs(),
        core::array::from_fn(|i| s.get_seglen(i)),
        s.is_enabled(),
        s.is_empty(),
    )
}

#[test]
fn first_call_inits_the_disabled_cblist_and_enqueues() {
    // tree.c:3188-3198 — the early-boot branch: not enabled + empty
    // -> rcu_segcblist_init, drop through to enqueue.
    let mut m = Machine::new();
    let mut rdp = RcuData::zeroed();
    assert!(!rdp.cblist.is_enabled());
    let mut h = head();
    unsafe { call_rcu(&mut rdp, &mut *h, Some(CB_A), false, true, &mut m) };
    assert!(rdp.cblist.is_enabled());
    assert_eq!(rdp.cblist.n_cbs(), 1);
    assert_eq!(rdp.cblist.get_seglen(RCU_NEXT_TAIL), 1);
    assert_eq!(rdp.cblist.head(), &mut *h as *mut RcuHead);
    assert_eq!(fnid(h.func), fnid(Some(CB_A)));
    assert!(h.next.is_null());
}

#[test]
fn enqueues_are_fifo_with_func_stored() {
    let mut m = Machine::new();
    let mut rdp = RcuData::zeroed();
    let mut hs: Vec<_> = (0..3).map(|_| head()).collect();
    unsafe {
        for (i, h) in hs.iter_mut().enumerate() {
            call_rcu(
                &mut rdp,
                &mut **h,
                if i == 1 { Some(CB_B) } else { Some(CB_A) },
                false,
                true,
                &mut m,
            );
        }
    }
    assert_eq!(cblist_state(&rdp.cblist), (3, [0, 0, 0, 3], true, false));
    // FIFO: head..next chain in call order; func per call.
    let mut p = rdp.cblist.head();
    let mut order = Vec::new();
    while !p.is_null() {
        assert_eq!(p, Box::as_mut_ptr(&mut hs[order.len()]));
        // SAFETY: these test callbacks only set the thread-local tag.
        unsafe { (*p).func.unwrap()(p) };
        assert_eq!(TRACE.get(), if order.len() == 1 { 2 } else { 1 });
        order.push(unsafe { fnid((*p).func) });
        p = unsafe { (*p).next };
    }
    assert_eq!(
        order,
        vec![fnid(Some(CB_A)), fnid(Some(CB_B)), fnid(Some(CB_A))]
    );
}

#[test]
fn null_func_returns_without_enqueuing() {
    // tree.c:3163-3165 (WARN_ON_ONCE(!func) -> return).
    let mut m = Machine::new();
    let mut rdp = RcuData::zeroed();
    let mut h = head();
    unsafe { call_rcu(&mut rdp, &mut *h, None, false, true, &mut m) };
    // Nothing enqueued; the cblist stays untouched (never even
    // init'd); the head's fields were NOT written.
    assert_eq!(cblist_state(&rdp.cblist), (0, [0, 0, 0, 0], false, true));
    assert!(h.func.is_none());
    // And a subsequent REAL call works normally.
    unsafe { call_rcu(&mut rdp, &mut *h, Some(CB_A), false, true, &mut m) };
    assert_eq!(rdp.cblist.n_cbs(), 1);
}

#[test]
fn disabled_nonempty_cblist_drops_through_without_reinit() {
    // tree.c:3188-3198: the init is guarded by is_empty — a disabled
    // NON-empty cblist (the WARN case; diagnostics elided, control
    // flow continues) drops through to the plain enqueue.
    let mut m = Machine::new();
    let mut rdp = RcuData::zeroed();
    rdp.cblist.init();
    let mut h0 = head();
    unsafe { call_rcu(&mut rdp, &mut *h0, Some(CB_A), false, true, &mut m) };
    rdp.cblist.disable();
    let mut h1 = head();
    unsafe { call_rcu(&mut rdp, &mut *h1, Some(CB_A), false, true, &mut m) };
    assert!(!rdp.cblist.is_enabled()); // NOT re-inited
    assert_eq!(rdp.cblist.n_cbs(), 2);
    assert_eq!(rdp.cblist.get_seglen(RCU_NEXT_TAIL), 2);
}

#[test]
fn irqs_disabled_gates_the_kick_guard() {
    // tree.c:3072-3074: with the caller's irqs disabled, call_rcu
    // returns after the enqueue — the guard is never evaluated.
    // (The guard is made arithmetically TRUE by a synthetic
    // qlen_last_fqs_check so the gate is observable: the machine's
    // note_gp_changes CALLS-IN counter.)
    let mut m = Machine::new();
    let mut rdp = RcuData::zeroed();
    rdp.qlen_last_fqs_check = -(DEFAULT_RCU_QHIMARK); // guard: n_cbs > 0
    let mut h = head();
    unsafe { call_rcu(&mut rdp, &mut *h, Some(CB_A), true, true, &mut m) };
    assert_eq!(rdp.cblist.n_cbs(), 1); // enqueued anyway
    assert_eq!(m.note_calls, 0); // gated before the guard
                                 // Same state, irqs enabled: the guard fires and — M-B.26 — the
                                 // BODY is the real machine (tree.c:3083-3087): note_gp_changes
                                 // runs (no-op: 0 == 0 gp_seq), then the no-GP-running leg
                                 // (rcu_accelerate_cbs_unlocked -> rcu_accelerate_cbs ->
                                 // rcu_start_this_gp): gp_flags gains RCU_GP_FLAG_INIT and
                                 // rnp->gp_seq_needed = rcu_seq_snap(0) = 4.
    let mut m2 = Machine::new();
    let mut rdp2 = RcuData::zeroed();
    rdp2.qlen_last_fqs_check = -(DEFAULT_RCU_QHIMARK);
    let mut h2 = head();
    unsafe { call_rcu(&mut rdp2, &mut *h2, Some(CB_A), false, true, &mut m2) };
    assert_eq!(m2.note_calls, 1);
    assert_eq!(m2.state.gp_flags, gp::RCU_GP_FLAG_INIT);
    assert_eq!(m2.node.gp_seq_needed, 4);
    assert_eq!(m2.state.gp_wake_seq, 0); // no kthread to wake
}

#[test]
fn kick_guard_is_strict_greater_than() {
    // tree.c:3081: n_cbs > qlen + qhimark — the equality boundary
    // (the machine's note counter exposes the guard's evaluation).
    let mut m = Machine::new();
    let mut rdp = RcuData::zeroed();
    rdp.qlen_last_fqs_check = 10 - DEFAULT_RCU_QHIMARK; // qlen+qhi = 10
    rdp.cblist.init();
    // Synthetic seglen bump (the guard reads n_cbs only):
    rdp.cblist.set_len(10);
    let mut h = head();
    unsafe { call_rcu(&mut rdp, &mut *h, Some(CB_A), false, true, &mut m) }; // n_cbs 11
    assert_eq!(m.note_calls, 1);
    let mut m2 = Machine::new();
    let mut rdp2 = RcuData::zeroed();
    rdp2.qlen_last_fqs_check = 10 - DEFAULT_RCU_QHIMARK; // qlen+qhi = 10
    rdp2.cblist.init();
    rdp2.cblist.set_len(9); // +1 = 10 == boundary -> NO fire
    let mut h2 = head();
    unsafe { call_rcu(&mut rdp2, &mut *h2, Some(CB_A), false, true, &mut m2) };
    assert_eq!(m2.note_calls, 0);
    assert_eq!(m2.state.gp_flags, 0);
}

#[test]
fn reference_qhimark_is_unreachable_for_a_boot_corpus() {
    // The recorded untested-case evidence: 256 enqueues (the oracle
    // pool bound) keep the guard FALSE at the reference qhimark.
    let mut m = Machine::new();
    let mut rdp = RcuData::zeroed();
    let mut hs: Vec<_> = (0..256).map(|_| head()).collect();
    unsafe {
        for h in hs.iter_mut() {
            call_rcu(&mut rdp, &mut **h, Some(CB_A), false, true, &mut m);
        }
    }
    assert_eq!(rdp.cblist.n_cbs(), 256);
    assert_eq!(m.note_calls, 0);
    assert_eq!(m.state.gp_seq, 0); // no GP machinery stirred
}
