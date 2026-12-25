// SPDX-License-Identifier: GPL-2.0-only
//! M-B.26 host tests — the grace-period machine state transitions
//! (docs/design/rcu-grace-slice.md §7 G-1). These encode the
//! machine's per-transition invariants; the differential truth is the
//! oracle (tools/oracle/rcu, corpus-gp) — the C runs the frozen
//! tree.c/tree_plugin.h bodies and run.sh byte-diffs the dumps.

use core::ptr;
use rcu::gp::*;
use rcu::*;

const NUM_CPUS: usize = 4; // the harness geometry (design §1/§5)

fn head() -> Box<RcuHead> {
    Box::new(RcuHead {
        next: ptr::null_mut(),
        func: None,
    })
}

fn cb_a(_h: *mut RcuHead) {}

struct Boot {
    gp: Machine,
    rdp: [RcuData; NUM_CPUS],
}

/// The boot model (design §5; the C harness's reset_scenario_gp +
/// the rdp half of the interpreter's reset_boot). cblist.init is
/// NOT run here: the tails self-alias and returning `Boot` moves the
/// array (the crate's no-move-after-init contract) — the `request`
/// leg's `call_rcu` reaches the pin's early-boot rcu_segcblist_init
/// (tree.c:3194-3197) IN PLACE instead, the identical end state.
fn boot() -> Boot {
    let mut gp = Machine::new();
    gp.boot_gp(NUM_CPUS);
    let mut b = Boot {
        gp,
        rdp: core::array::from_fn(|_| RcuData::zeroed()),
    };
    for (c, r) in b.rdp.iter_mut().enumerate() {
        r.mynode_is_root = true;
        r.grpmask = 1u64 << c;
        r.beenonline = true;
        r.cpu_no_qs_norm = true;
        r.iw_gp_seq = r.gp_seq.wrapping_sub(1);
    }
    b
}

/// Set a GP REQUESTING state on cpu0 through the production entry:
/// a synthetic qlen makes the `call_rcu_core` guard TRUE for the
/// next enqueue (tree.c:3081-3082) — the corpus scenarios' leg, and
/// the only production path to gp_flags INIT / gp_seq_needed.
/// gp_init with flags 0 is the pin's "spurious wakeup" → false.
/// The caller keeps `h` ALIVE for the scenario (the cblist stores
/// the pointer — the oracle pool's stable-address model).
fn request(b: &mut Boot, h: &mut RcuHead) {
    b.rdp[0].qlen_last_fqs_check = -(DEFAULT_RCU_QHIMARK);
    unsafe {
        call_rcu(&mut b.rdp[0], h, Some(cb_a), false, &mut b.gp);
    }
}

/// One corpus `Q <cpu>` op: the tick+core quiescence pair.
fn q(gp: &mut Machine, rdp: &mut RcuData) {
    gp.rcu_qs(rdp);
    gp.check_quiescent_state(rdp);
}

/// One bare-`C` op: the fqs-loop EXIT gate -> rcu_gp_cleanup (the
/// harness gate, oracle_main.c). Returns whether cleanup ran.
fn bare_c(gp: &mut Machine, rdp: &mut RcuData) -> bool {
    let mut gfp = gp.state.gp_flags;
    if gp.gp_in_progress()
        && gp.gp_fqs_check_wake(&mut gfp)
        && gp.node.qsmask == 0
        && !gp.preempt_blocked_readers_cgp()
    {
        gp.gp_cleanup(rdp);
        true
    } else {
        false
    }
}

#[test]
fn boot_geometry_is_single_node_all_online() {
    let b = boot();
    assert_eq!(b.gp.node.qsmaskinitnext, 0xf);
    assert_eq!(b.gp.node.qsmask, 0); // no GP in progress
    assert_eq!(b.gp.state.gp_seq, 0);
    assert_eq!(b.gp.state.gp_flags, 0);
    // The rdp half: iw_gp_seq == gp_seq - 1 (tree.c:4349).
    for c in 0..NUM_CPUS {
        assert_eq!(b.rdp[c].iw_gp_seq, b.rdp[c].gp_seq.wrapping_sub(1));
        assert_eq!(b.rdp[c].grpmask, 1u64 << c);
        assert!(b.rdp[c].cpu_no_qs_norm);
    }
}

#[test]
fn gp_init_arms_qsmask_minus_the_kthread_cpu() {
    // gp-basic: request (the kick leg) then G on cpu0 — qsmask 14
    // (cpu0 already through its context switch inside gp_init),
    // gp_seq 0 -> 1 (seq_start). Without a request gp_init is the
    // pin's spurious wakeup (gp-spurious): false, state untouched.
    let mut b = boot();
    assert!(!b.gp.gp_init(&mut b.rdp[0])); // gp-spurious
    assert_eq!(b.gp.state.gp_seq, 0);
    let mut hreq = head();
    request(&mut b, &mut hreq);
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    assert_eq!(b.gp.node.qsmask, 0xe);
    assert_eq!(b.gp.state.gp_seq, 1);
    assert_eq!(b.gp.node.gp_seq, 1);
    // A second G MID-GP is the spurious case (gp-mid-spurious):
    // ret 0, no state change.
    assert!(!b.gp.gp_init(&mut b.rdp[0]));
    assert_eq!(b.gp.state.gp_seq, 1);
    assert_eq!(b.gp.node.qsmask, 0xe);
}

#[test]
fn first_q_never_reports_second_does() {
    // FIRST-RUN BEHAVIOR (design §6): __note_gp_changes' new-GP leg
    // re-arms cpu_no_qs.b.norm on the cpu's first Q, so reporting
    // needs a PAIR. A single-Q-reporting implementation clears
    // qsmask here (the unit's M1 mutation probe).
    let mut b = boot();
    let mut hreq = head();
    request(&mut b, &mut hreq);
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    q(&mut b.gp, &mut b.rdp[1]); // cpu1's FIRST Q
    assert_eq!(b.gp.node.qsmask, 0xe); // NO report
    assert!(b.rdp[1].cpu_no_qs_norm); // re-armed by note_gp_changes
    assert!(b.rdp[1].core_needs_qs);
    q(&mut b.gp, &mut b.rdp[1]); // the SECOND Q reports
    assert_eq!(b.gp.node.qsmask, 0xc);
    // A THIRD Q (bit already cleared) is inert.
    q(&mut b.gp, &mut b.rdp[1]);
    assert_eq!(b.gp.node.qsmask, 0xc);
}

#[test]
fn full_gp_sequence_and_seq_progression() {
    // gp-basic in full: request, G, Q-pairs, cleanup gate only at
    // qsmask 0; gp_seq 0 -> 1 (start) -> 4 (endval), rdp gp_seq
    // caught up by the per-rdp note leg inside cleanup.
    let mut b = boot();
    let mut hreq = head();
    request(&mut b, &mut hreq);
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    // The gate is NOT open while any cpu is unreported.
    assert!(!bare_c(&mut b.gp, &mut b.rdp[0]));
    for c in 1..NUM_CPUS {
        q(&mut b.gp, &mut b.rdp[c]);
        q(&mut b.gp, &mut b.rdp[c]);
    }
    q(&mut b.gp, &mut b.rdp[0]);
    q(&mut b.gp, &mut b.rdp[0]);
    assert_eq!(b.gp.node.qsmask, 0);
    assert!(bare_c(&mut b.gp, &mut b.rdp[0]));
    assert_eq!(b.gp.state.gp_seq, 4);
    assert_eq!(b.gp.node.gp_seq, 4);
    assert_eq!(b.gp.node.gp_seq_needed, 4);
    assert_eq!(b.gp.state.gp_flags, 0); // no post-loop re-arm
                                        // The cleanup NOTES only the passed rdp (cpu0): it catches up to
                                        // 4; the others keep their last note-catch-up value 1 with
                                        // gp_seq_needed 4 (the push leg at their Q-leg note) — the
                                        // corpus P columns after gp-basic's `C`.
    assert_eq!(b.rdp[0].gp_seq, 4);
    assert_eq!(b.rdp[0].gp_seq_needed, 4);
    for r in b.rdp[1..].iter() {
        assert_eq!(r.gp_seq, 1);
        assert_eq!(r.gp_seq_needed, 4);
        assert!(!r.core_needs_qs);
    }
    // The completed-GP note leg ran for every rdp inside cleanup
    // (the note_calls counter — the C wrapper's calls-in count).
    assert!(b.gp.note_calls >= NUM_CPUS as i64);
    // No kthread exists to wake (fail-loud seam in the corpus).
    assert_eq!(b.gp.state.gp_wake_seq, 0);
}

#[test]
fn gate_closed_until_quiescence_and_after_completion() {
    let mut b = boot();
    assert!(!bare_c(&mut b.gp, &mut b.rdp[0])); // no GP at all
    let mut hreq = head();
    request(&mut b, &mut hreq);
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    for c in 0..NUM_CPUS {
        q(&mut b.gp, &mut b.rdp[c]);
        q(&mut b.gp, &mut b.rdp[c]);
    }
    assert!(bare_c(&mut b.gp, &mut b.rdp[0]));
    // Post-completion: gp_in_progress is false -> the gate stays
    // shut (a second bare C would have tripped the C's fail-loud
    // WARN model; the corpus never issues it — the spurious case).
    assert!(!bare_c(&mut b.gp, &mut b.rdp[0]));
    assert_eq!(b.gp.state.gp_seq, 4);
}

#[test]
fn kick_guard_is_strict_and_requests_the_next_gp() {
    // The M-B.26 replacement of the gp_kick_hit seam, through the
    // PRODUCTION entry (lib call_rcu): with ten real callbacks the
    // guard sits at the exact boundary (n_cbs == qlen + qhimark,
    // tree.c:3081: strict `>`) — NOTHING happens; the eleventh fires
    // the real body: note_gp_changes + rcu_start_this_gp (gp_flags
    // INIT, rnp->gp_seq_needed = rcu_seq_snap(0) = 4). (The
    // guard-strictness mutation is the unit's M3 probe.)
    let mut gp = Machine::new();
    let mut rdp = RcuData::zeroed();
    rdp.mynode_is_root = true;
    rdp.qlen_last_fqs_check = 10 - DEFAULT_RCU_QHIMARK; // qlen+qhi = 10
    let mut hs: Vec<_> = (0..11).map(|_| head()).collect();
    for h in hs.iter_mut().take(10) {
        unsafe { call_rcu(&mut rdp, &mut **h, Some(cb_a), false, &mut gp) };
    }
    assert_eq!(rdp.cblist.n_cbs(), 10); // the exact boundary
    assert_eq!(gp.note_calls, 0);
    assert_eq!(gp.state.gp_flags, 0);
    assert_eq!(gp.node.gp_seq_needed, 0);
    // One above the boundary fires the real machine.
    unsafe { call_rcu(&mut rdp, &mut *hs[10], Some(cb_a), false, &mut gp) };
    assert_eq!(gp.note_calls, 1);
    assert_eq!(gp.state.gp_flags, RCU_GP_FLAG_INIT);
    assert_eq!(gp.node.gp_seq_needed, 4);
    assert_eq!(gp.state.gp_wake_seq, 0); // rcu_gp_kthread_wake: !t
}

#[test]
fn seq_cmp_wraps_like_the_c_macros() {
    // ULONG_CMP_LT/GE, rcu_seq_started/completed_gp/new_gp against
    // the rcu.h macro forms (wrapping signed difference).
    assert!(ULONG_CMP_LT(u64::MAX - 3, 4));
    assert!(!ULONG_CMP_LT(4, u64::MAX - 3));
    assert!(ULONG_CMP_GE(4, u64::MAX - 3));
    assert!(!ULONG_CMP_GE(u64::MAX - 3, 4));
    // 1 (START state) -> 4 (endval): completed for a cpu at 1, new
    // for a cpu at... neither leg for equal seqs.
    assert!(rcu_seq_completed_gp(1, 4));
    assert!(!rcu_seq_completed_gp(1, 1));
    assert!(rcu_seq_new_gp(0, 1));
    assert!(!rcu_seq_new_gp(1, 4));
    assert!(rcu_seq_started(4, 1));
    assert!(!rcu_seq_started(0, 1));
}
