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
        r.blimit = DEFAULT_RCU_BLIMIT; // tree.c:4327 (rcu_cpu_blimit
                                       // boot, G-4b — observable via
                                       // the P `blimit` column)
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
        call_rcu(&mut b.rdp[0], h, Some(cb_a), false, true, &mut b.gp);
    }
}

/// One corpus `Q <cpu>` op: the tick+core quiescence pair.
fn q(gp: &mut Machine, rdp: &mut RcuData) {
    gp.rcu_qs(rdp);
    gp.check_quiescent_state(rdp);
}

/// The interpreter's `R` op (G-4b): ONE RCU_SOFTIRQ dispatch
/// (consuming the raise bit) then the frozen `rcu_core` for cpu 0.
fn r_op(b: &mut Boot) {
    b.gp.si_pending = false;
    // The legacy unit tests carry no task pool: the C harness's
    // zeroed current — the M-B.32 deferred-QS leg never fires with
    // defer_qs_pending IDLE, the task argument is inert.
    b.gp.rcu_core(&mut b.rdp[0], &mut task::Task::new());
}

// G-4b invoke-order model: the corpus V record's unit-level stand-in
// — cb_log heads record their own identity when INVOKED (the oracle's
// trace_rcu_invoke_callback position). Tests are single-threaded per
// body; the thread_local keeps parallel test bodies isolated.
thread_local! {
    static INVOKED: std::cell::RefCell<Vec<*mut RcuHead>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn cb_log(h: *mut RcuHead) {
    INVOKED.with(|v| v.borrow_mut().push(h));
}

fn take_invoked() -> Vec<*mut RcuHead> {
    INVOKED.with(|v| core::mem::take(&mut *v.borrow_mut()))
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
        unsafe { call_rcu(&mut rdp, &mut **h, Some(cb_a), false, true, &mut gp) };
    }
    assert_eq!(rdp.cblist.n_cbs(), 10); // the exact boundary
    assert_eq!(gp.note_calls, 0);
    assert_eq!(gp.state.gp_flags, 0);
    assert_eq!(gp.node.gp_seq_needed, 0);
    // One above the boundary fires the real machine.
    unsafe { call_rcu(&mut rdp, &mut *hs[10], Some(cb_a), false, true, &mut gp) };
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

// ---- G-4a FQS forcing (design rcu-grace-slice.md §7) ----

#[test]
fn fqs_save_credits_eqs_cpus_without_noting_rdrs() {
    // The corpus gp-fqs-idle mechanism: cpus 1-3 sit in EQS at the
    // SAVE snapshot — in_eqs credits ALL THREE through
    // rcu_report_qs_rnp. The credits never note the rdp (rdp gp_seq
    // STAYS 0; the key delta vs an impl reporting through the rdp).
    let mut b = boot();
    let mut hreq = head();
    request(&mut b, &mut hreq);
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    assert_eq!(b.gp.node.qsmask, 0b1110);
    b.gp.gp_fqs(true, &mut b.rdp, &[1, 0, 0, 0]); // the D legs
    assert_eq!(b.gp.node.qsmask, 0, "all three EQS cpus credited");
    assert_eq!(b.gp.state.n_force_qs, 1);
    assert_eq!(b.gp.state.gp_flags & RCU_GP_FLAG_FQS, 0, "clear inert");
    for c in 1..NUM_CPUS {
        assert_eq!(b.rdp[c].watching_snap, 0, "cpu{c} saved snap");
        assert_eq!(b.rdp[c].gp_seq, 0, "credits never note the rdp");
    }
}

#[test]
fn fqs_recheck_credits_a_progressed_odd_watcher() {
    // The corpus gp-fqs-recheck mechanism: the SAVE pass snapshots
    // watchers (no credits); then cpu1's counter moves 1 -> 3 (still
    // ODD). stopped_since tests snap != current — NOT parity — so
    // cpu1 is credited DESPITE the odd current value (a
    // "current-even" impl would diverge; the parity flip is the
    // in_eqs mutation probe).
    let mut b = boot();
    let mut hreq = head();
    request(&mut b, &mut hreq);
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    b.gp.gp_fqs(true, &mut b.rdp, &[1; NUM_CPUS]); // the SAVE pass
    assert_eq!(
        b.gp.node.qsmask, 0b1110,
        "watchers are never saved-credited"
    );
    assert_eq!(b.gp.state.n_force_qs, 1);
    for c in 1..NUM_CPUS {
        assert_eq!(b.rdp[c].watching_snap, 1);
    }
    b.gp.gp_fqs(false, &mut b.rdp, &[1, 3, 1, 1]); // recheck
    assert_eq!(b.gp.node.qsmask, 0b1100, "only the progressed cpu1");
    assert_eq!(b.gp.state.n_force_qs, 2);
    // Unchanged watchers (snap == current) stay uncredited.
    b.gp.gp_fqs(false, &mut b.rdp, &[1; NUM_CPUS]);
    assert_eq!(b.gp.node.qsmask, 0b1100);
}

#[test]
fn fqs_watchers_never_credited_gate_stays_closed() {
    // The corpus gp-fqs-watch mechanism: cpus 1-3 never leave the
    // kernel. save + two rechecks credit nothing — the age/urgent
    // legs are inert (jiffies 0, jiffies_to_sched_qs 0,
    // time_after(0, 0) false, cbovld false) — and the fqs-loop EXIT
    // gate (the C op) stays CLOSED (the kthread keeps waiting).
    let mut b = boot();
    let mut hreq = head();
    request(&mut b, &mut hreq);
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    b.gp.gp_fqs(true, &mut b.rdp, &[1; NUM_CPUS]);
    b.gp.gp_fqs(false, &mut b.rdp, &[1; NUM_CPUS]);
    b.gp.gp_fqs(false, &mut b.rdp, &[1; NUM_CPUS]);
    assert_eq!(b.gp.node.qsmask, 0b1110, "qsmask stays 1110 throughout");
    assert_eq!(b.gp.state.n_force_qs, 3);
    for c in 1..NUM_CPUS {
        assert!(!b.rdp[c].rcu_urgent_qs, "age legs inert at jiffies 0");
        assert!(!b.rdp[c].rcu_need_heavy_qs);
        assert!(!b.rdp[c].iw_pending, "ffmask is never set");
    }
    assert_eq!(b.gp.seams.resched, 0);
    assert_eq!(b.gp.seams.irq_work, 0);
    assert!(
        !bare_c(&mut b.gp, &mut b.rdp[0]),
        "the C op is gated while cpus 1-3 are watched"
    );
    assert_eq!(b.gp.state.gp_state, RCU_GP_INIT, "cleanup never ran");
}

#[test]
fn fqs_kick_sets_the_flag_and_gp_fqs_clears_it() {
    // The corpus gp-kick-fqs mechanism — the PRODUCTION FQS
    // trigger: mid-GP, a second enqueue over the re-armed kick
    // guard takes call_rcu_core's ELSE branch (first_pend_cb !=
    // head) -> the now-REAL rcu_force_quiescent_state sets
    // gp_flags FQS; one gp_fqs round (all watch: no credits)
    // clears it, nfqs 1. A stub-fqs impl loses the set (and the
    // clear — dropping gp_fqs's tail is the mutation probe).
    let mut b = boot();
    let mut h0 = head();
    let mut h1 = head();
    request(&mut b, &mut h0);
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    assert_eq!(b.gp.state.gp_flags & RCU_GP_FLAG_FQS, 0, "G cleared INIT");
    request(&mut b, &mut h1); // the kick -> the real body
    assert_eq!(b.gp.state.gp_flags & RCU_GP_FLAG_FQS, RCU_GP_FLAG_FQS);
    assert_eq!(b.gp.state.gp_wake_seq, 0, "rcu_gp_kthread_wake: !t");
    b.gp.gp_fqs(true, &mut b.rdp, &[1; NUM_CPUS]);
    assert_eq!(
        b.gp.state.gp_flags & RCU_GP_FLAG_FQS,
        0,
        "gp_fqs clears the flag to prevent immediate re-entry"
    );
    assert_eq!(b.gp.state.n_force_qs, 1);
    assert_eq!(b.gp.node.qsmask, 0b1110, "watchers are not saved-credited");
}

// ---- G-4b: the callback-invoke machinery (M-B.28) ----
// These replays mirror corpus-gp scenarios through the production
// entries (call_rcu + Machine methods); the byte-exact truth of the
// same sequences is the differential (run.sh).

#[test]
fn eqs_enqueue_raises_the_softirq_bit() {
    // gp-invoke-eqs-raise, the raise leg alone: an enqueue whose
    // rcu_is_watching() env read is FALSE runs the frozen
    // call_rcu_core's invoke_rcu_core() (tree.c:3068-3070) — with
    // USE_SOFTIRQ the machine's raise bit (P `sw`) sets; nothing is
    // invoked (P `invk` stays 0).
    let mut b = boot();
    assert!(!b.gp.si_pending);
    let mut h = head();
    unsafe {
        call_rcu(
            &mut b.rdp[0],
            &mut *h,
            Some(cb_log),
            false,
            false,
            &mut b.gp,
        );
    }
    assert!(b.gp.si_pending, "!rcu_is_watching enqueue must raise");
    assert_eq!(b.rdp[0].n_cbs_invoked, 0);
    assert_eq!(b.gp.seams.kthread, 0, "the !use_softirq leg is dead");
    // A watching enqueue raises nothing (the retired always-true
    // constant's replacement: the parameter IS the env read).
    b.gp.si_pending = false;
    let mut h2 = head();
    unsafe {
        call_rcu(
            &mut b.rdp[0],
            &mut *h2,
            Some(cb_log),
            false,
            true,
            &mut b.gp,
        );
    }
    assert!(!b.gp.si_pending);
}

#[test]
fn invoke_rcu_core_sets_the_raise_bit() {
    // Frozen invoke_rcu_core (tree.c:2965-2973): use_softirq ≡ true
    // (CONFIG_RCU_BOOST unset) — set the bit; the kthread else-leg
    // (the retired fail-loud seam) stays at 0.
    let mut b = boot();
    b.gp.invoke_rcu_core();
    assert!(b.gp.si_pending);
    assert_eq!(b.gp.seams.kthread, 0);
    // The R op's dispatch consumes the bit before serving (the
    // interpreter clears it, then runs rcu_core).
    b.gp.si_pending = false;
    b.gp.rcu_core(&mut b.rdp[0], &mut task::Task::new()); // no callbacks: every leg inert
    assert!(!b.gp.si_pending);
    assert_eq!(b.rdp[0].n_cbs_invoked, 0);
}

#[test]
fn do_batch_quantum_splits_invokes_and_re_raises() {
    // gp-invoke-quantum end-to-end: GP1 (accelerate-leg request,
    // NO kick — blimit STAYS 10) invokes cb0 and takes the qlen
    // reset; 15 plain enqueues (guard false at qlen 0); GP2
    // advances all 15 to DONE; then the QUANTUM: bl = max(10,
    // 15>>7) = 10 with in_serving_softirq && !is_idle ⇒ EXACTLY 10
    // invoked in DONE (FIFO) order, 5 RE-QUEUED DONE, and the
    // re-raise leg sets the bit; R#4 drains the 5 and clears.
    let mut b = boot();
    assert_eq!(b.rdp[0].blimit, DEFAULT_RCU_BLIMIT); // the boot blimit
    let mut hs: Vec<_> = (0..16).map(|_| head()).collect();
    let ptrs: Vec<*mut RcuHead> = hs.iter_mut().map(|h| (&mut **h) as *mut RcuHead).collect();
    // GP1 via the kick GUARD (W -10000 + E 0): guard TRUE with GP
    // NOT in progress takes the accelerate leg — no kick, blimit
    // untouched (the kick2 contrast below).
    b.rdp[0].qlen_last_fqs_check = -DEFAULT_RCU_QHIMARK;
    unsafe {
        call_rcu(&mut b.rdp[0], ptrs[0], Some(cb_log), false, true, &mut b.gp);
    }
    assert_eq!(b.rdp[0].blimit, DEFAULT_RCU_BLIMIT, "accelerate != kick");
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    for c in 1..NUM_CPUS {
        q(&mut b.gp, &mut b.rdp[c]);
        q(&mut b.gp, &mut b.rdp[c]);
    }
    assert!(bare_c(&mut b.gp, &mut b.rdp[0])); // cb0 -> DONE
                                               // R#1: invoke cb0; the qlen reset leg (n_cbs 0 && qlen != 0).
    take_invoked();
    r_op(&mut b);
    assert_eq!(take_invoked(), vec![ptrs[0]]);
    assert_eq!(b.rdp[0].n_cbs_invoked, 1);
    assert_eq!(b.rdp[0].qlen_last_fqs_check, 0, "the reset leg");
    assert_eq!(b.rdp[0].n_force_qs_snap, b.gp.state.n_force_qs);
    assert_eq!(b.rdp[0].cblist.n_cbs(), 0);
    assert!(!b.gp.si_pending);
    // 15 plain enqueues: the guard is FALSE (n_cbs <= qlen 0 +
    // qhimark) — no kick, blimit stays 10.
    for &p in &ptrs[1..16] {
        unsafe {
            call_rcu(&mut b.rdp[0], p, Some(cb_log), false, true, &mut b.gp);
        }
    }
    assert_eq!(b.rdp[0].cblist.n_cbs(), 15);
    assert_eq!(b.rdp[0].blimit, DEFAULT_RCU_BLIMIT);
    // The pre-GP R (corpus op 26): the no-GP accelerate leg stamps
    // all 15 (GP REQUEST) — but ready_cbs (DONE-only in this pin)
    // is FALSE: NO batch, NO raise.
    r_op(&mut b);
    assert!(take_invoked().is_empty());
    assert_eq!(b.gp.state.gp_flags & RCU_GP_FLAG_INIT, RCU_GP_FLAG_INIT);
    assert!(!b.gp.si_pending);
    // GP2 advances all 15 to DONE at cleanup.
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    for c in 1..NUM_CPUS {
        q(&mut b.gp, &mut b.rdp[c]);
        q(&mut b.gp, &mut b.rdp[c]);
    }
    assert!(bare_c(&mut b.gp, &mut b.rdp[0]));
    assert_eq!(b.rdp[0].cblist.get_seglen(RCU_DONE_TAIL), 15);
    // R#3 — the QUANTUM: stop at count >= bl = 10.
    take_invoked();
    r_op(&mut b);
    assert_eq!(take_invoked(), ptrs[1..11], "FIFO invoke to the quantum");
    assert_eq!(b.rdp[0].cblist.n_cbs(), 5, "the re-queued tail");
    assert_eq!(b.rdp[0].cblist.get_seglen(RCU_DONE_TAIL), 5);
    assert_eq!(b.rdp[0].n_cbs_invoked, 11);
    assert!(b.gp.si_pending, "the re-raise leg");
    assert_eq!(b.rdp[0].blimit, DEFAULT_RCU_BLIMIT, "recovery gate FALSE");
    // R#4: dispatch clears the bit; the 5 drain naturally (5 < bl,
    // no stop); no callbacks remain -> no new raise.
    take_invoked();
    r_op(&mut b);
    assert_eq!(take_invoked(), ptrs[11..16]);
    assert_eq!(b.rdp[0].n_cbs_invoked, 16);
    assert_eq!(b.rdp[0].cblist.n_cbs(), 0);
    assert!(!b.gp.si_pending);
    assert_eq!(b.rdp[0].qlen_last_fqs_check, 0, "reset leg inert");
}

#[test]
fn do_batch_kick_raises_blimit_and_recovers() {
    // gp-invoke-kick2: the mid-GP second enqueue over the guard
    // takes the kick ELSE-leg (tree.c:3087-3095): blimit -> 10000,
    // qlen <- n_cbs; the FQS sub-leg stays inert (n_force_qs == snap
    // but first_pend == head — the single newest-cb hysteresis). At
    // cleanup only cb0 (stamped BEFORE the GP) advances — advance is
    // STRICT against the endval. R#1: ONE invoke (bl = 10000, no
    // stop); the RECOVERY leg (blimit >= 10000 && n_cbs 1 <= 100)
    // brings blimit back to 10; the qlen legs stay INERT (n_cbs 1:
    // neither reset nor else-if) — qlen STAYS 2. R#2 (GP idle):
    // accelerate REQUESTS and merges — ready_cbs FALSE, no batch.
    let mut b = boot();
    let mut h0 = head();
    let mut h1 = head();
    let mut h2 = head();
    let p0 = &mut *h0 as *mut RcuHead;
    b.rdp[0].qlen_last_fqs_check = -DEFAULT_RCU_QHIMARK;
    unsafe {
        call_rcu(
            &mut b.rdp[0],
            &mut *h0,
            Some(cb_log),
            false,
            true,
            &mut b.gp,
        );
    }
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    b.rdp[0].qlen_last_fqs_check = -DEFAULT_RCU_QHIMARK;
    unsafe {
        call_rcu(
            &mut b.rdp[0],
            &mut *h1,
            Some(cb_log),
            false,
            true,
            &mut b.gp,
        );
    }
    assert_eq!(b.rdp[0].blimit, DEFAULT_MAX_RCU_BLIMIT, "the kick leg");
    assert_eq!(b.rdp[0].qlen_last_fqs_check, 2);
    assert_eq!(b.gp.state.n_force_qs, 0, "first_pend == head: no FQS");
    assert_eq!(b.rdp[0].n_force_qs_snap, 0);
    for c in 1..NUM_CPUS {
        q(&mut b.gp, &mut b.rdp[c]);
        q(&mut b.gp, &mut b.rdp[c]);
    }
    assert!(bare_c(&mut b.gp, &mut b.rdp[0]));
    assert_eq!(b.rdp[0].cblist.get_seglen(RCU_DONE_TAIL), 1, "only cb0");
    take_invoked();
    r_op(&mut b);
    assert_eq!(take_invoked(), vec![p0]);
    assert_eq!(b.rdp[0].n_cbs_invoked, 1);
    assert_eq!(b.rdp[0].blimit, DEFAULT_RCU_BLIMIT, "the recovery leg");
    assert_eq!(b.rdp[0].qlen_last_fqs_check, 2, "qlen legs inert");
    assert!(!b.gp.si_pending, "DONE drained: no re-raise");
    // E 2: the guard is FALSE (n_cbs 2 > qlen 2 + qhimark false).
    unsafe {
        call_rcu(
            &mut b.rdp[0],
            &mut *h2,
            Some(cb_log),
            false,
            true,
            &mut b.gp,
        );
    }
    assert_eq!(b.rdp[0].blimit, DEFAULT_RCU_BLIMIT);
    r_op(&mut b);
    assert!(take_invoked().is_empty(), "ready_cbs false: no batch");
    assert_eq!(b.rdp[0].n_cbs_invoked, 1);
    assert_eq!(b.rdp[0].cblist.n_cbs(), 2);
    assert_eq!(b.rdp[0].qlen_last_fqs_check, 2);
    assert!(!b.gp.si_pending);
}

// ---- G-4c: the tick and its raise sources (design §7) ----

/// One corpus `S <cpu> <user>` op: ONE FROZEN rcu_sched_clock_irq
/// tick on that cpu (the flavor hook's QS report, the frozen
/// rcu_pending raise decision, the stall witness, the tick count).
fn s_op(b: &mut Boot, cpu: usize, user: bool) {
    b.gp
        .rcu_sched_clock_irq(&mut b.rdp[cpu], user, &mut task::Task::new());
}

#[test]
fn tick_idle_boot_reports_qs_without_raise() {
    // gp-tick-quiet: at boot (no GP, no cbs, seq 0 == 0) the tick's
    // ONLY effect is the flavor hook's rcu_qs clearing the boot
    // norm bit plus the stall tick count. A raise-on-every-tick
    // impl or a no-QS-report impl diverges here.
    let mut b = boot();
    assert!(b.rdp[0].cpu_no_qs_norm); // the boot arm
    s_op(&mut b, 0, false);
    assert_eq!(b.rdp[0].ticks_this_gp, 1);
    assert!(!b.rdp[0].cpu_no_qs_norm, "rcu_qs cleared the boot bit");
    assert!(!b.gp.si_pending);
    assert!(b.rdp[1].cpu_no_qs_norm, "cpu1 untouched");
    s_op(&mut b, 0, false); // INERT repeat (norm already false)
    assert_eq!(b.rdp[0].ticks_this_gp, 2);
    assert!(!b.gp.si_pending);
    s_op(&mut b, 2, true); // the user flag is inert (NO_HZ_FULL off)
    assert!(!b.rdp[2].cpu_no_qs_norm);
    assert_eq!(b.rdp[0].ticks_this_gp, 2, "cpu2 ticks its own rdp");
    assert_eq!(b.rdp[2].ticks_this_gp, 1);
    assert!(!b.gp.si_pending);
    assert_eq!(b.gp.seams.dqs, 0);
    assert_eq!(b.gp.seams.stall_print, 0);
}

#[test]
fn tick_raise_legs_across_a_whole_gp() {
    // gp-tick-raise: the FIRST-RUN ground truth — gp_init notes
    // cpu0 (tick zeroing lives THERE), the mid-GP ticks are silent,
    // the post-C tick raises through LEG B alone, ticks keep
    // counting through the cleanup's COMPLETED note leg.
    let mut b = boot();
    let mut h0 = head();
    let p0 = &mut *h0 as *mut RcuHead;
    s_op(&mut b, 0, false); // boot tick: norm cleared, tick 1
    assert_eq!(b.rdp[0].ticks_this_gp, 1);
    assert!(!b.rdp[0].cpu_no_qs_norm);
    assert!(!b.gp.si_pending);
    b.rdp[0].qlen_last_fqs_check = -DEFAULT_RCU_QHIMARK;
    unsafe {
        call_rcu(&mut b.rdp[0], p0, Some(cb_log), false, true, &mut b.gp);
    }
    assert_eq!(b.rdp[0].cblist.get_seglen(RCU_WAIT_TAIL), 1); // MERGED
    s_op(&mut b, 0, false); // LEG D FALSE (NEXT_READY empty)
    assert_eq!(b.rdp[0].ticks_this_gp, 2);
    assert!(!b.gp.si_pending);
    r_op(&mut b); // consumes nothing
    assert!(!b.gp.si_pending);
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    assert_eq!(b.rdp[0].gp_seq, 1); // cpu0 NOTED inside gp_init
    assert_eq!(b.rdp[0].ticks_this_gp, 0, "the new-GP leg zeroes");
    s_op(&mut b, 0, false);
    assert_eq!(b.rdp[0].ticks_this_gp, 1);
    assert!(!b.gp.si_pending, "E equal at 1 == 1: the control");
    r_op(&mut b);
    s_op(&mut b, 0, false);
    assert_eq!(b.rdp[0].ticks_this_gp, 2);
    assert!(!b.gp.si_pending);
    for c in 1..NUM_CPUS {
        q(&mut b.gp, &mut b.rdp[c]);
        q(&mut b.gp, &mut b.rdp[c]);
    }
    assert!(bare_c(&mut b.gp, &mut b.rdp[0]));
    assert_eq!(b.rdp[0].gp_seq, 4, "the cleanup stamps cpu0");
    assert_eq!(b.rdp[0].ticks_this_gp, 2, "COMPLETED leg: NO zeroing");
    s_op(&mut b, 0, false);
    assert!(b.gp.si_pending, "LEG B: cb0 is DONE, E is equal");
    take_invoked();
    r_op(&mut b);
    assert_eq!(take_invoked(), vec![p0]);
    assert!(!b.gp.si_pending);
    assert_eq!(b.rdp[0].ticks_this_gp, 3);
    s_op(&mut b, 0, true);
    assert!(!b.gp.si_pending, "drained + equal: silent");
    assert_eq!(b.rdp[0].ticks_this_gp, 4);
    assert_eq!(b.gp.seams.dqs, 0);
    assert_eq!(b.gp.seams.stall_print, 0);
}

#[test]
fn tick_after_gp_raises_on_callbacks_alone() {
    // gp-tick-ready: cleanup noted cpu0 to 4, so at the tick LEG E
    // is EQUAL and the raise is LEGS B/C (an E-only impl diverges).
    let mut b = boot();
    let mut h0 = head();
    let p0 = &mut *h0 as *mut RcuHead;
    b.rdp[0].qlen_last_fqs_check = -DEFAULT_RCU_QHIMARK;
    unsafe {
        call_rcu(&mut b.rdp[0], p0, Some(cb_log), false, true, &mut b.gp);
    }
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    for c in 1..NUM_CPUS {
        q(&mut b.gp, &mut b.rdp[c]);
        q(&mut b.gp, &mut b.rdp[c]);
    }
    assert!(bare_c(&mut b.gp, &mut b.rdp[0]));
    assert_eq!(b.rdp[0].gp_seq, 4); // E EQUAL
    assert_eq!(b.rdp[0].cblist.get_seglen(RCU_DONE_TAIL), 1);
    s_op(&mut b, 0, false);
    assert!(b.gp.si_pending, "LEGS B/C alone");
    assert_eq!(b.rdp[0].ticks_this_gp, 1);
    take_invoked();
    r_op(&mut b);
    assert_eq!(take_invoked(), vec![p0]);
    assert!(!b.gp.si_pending);
    s_op(&mut b, 0, false);
    assert!(!b.gp.si_pending);
    assert_eq!(b.rdp[0].ticks_this_gp, 2);
}

#[test]
fn tick_raise_legs_a_and_e_per_cpu_with_consumes() {
    // gp-tick-qsmix: E-leg raises on a NOT-YET-NOTED cpu (the raw
    // rcu_seq_current comparison — NO state-bit mask: rcu.h
    // :145-148), the user flag changes nothing, LEG A fires ALONE
    // once the cpu's note armed it and the tick's rcu_qs cleared
    // norm, and the pairing (note then report through Q) survives a
    // tick between the two — the tick never touches rnp->qsmask.
    let mut b = boot();
    let mut h0 = head();
    request(&mut b, &mut h0);
    assert!(b.gp.gp_init(&mut b.rdp[0]));
    s_op(&mut b, 1, false);
    assert!(b.gp.si_pending, "LEG E raw: node 1 != rdp1 0");
    assert_eq!(b.rdp[1].ticks_this_gp, 1);
    assert!(!b.rdp[1].cpu_no_qs_norm);
    r_op(&mut b);
    assert!(!b.gp.si_pending);
    assert_eq!(b.rdp[1].gp_seq, 0, "cpu0-side ops never note cpu1");
    s_op(&mut b, 1, true);
    assert!(b.gp.si_pending, "user flag inert");
    r_op(&mut b);
    q(&mut b.gp, &mut b.rdp[1]); // note: arms from qsmask bit1
    assert_eq!(b.rdp[1].gp_seq, 1);
    assert!(b.rdp[1].cpu_no_qs_norm && b.rdp[1].core_needs_qs);
    s_op(&mut b, 1, false);
    assert!(b.gp.si_pending, "LEG A ALONE (E equal at 1 == 1)");
    assert!(!b.rdp[1].cpu_no_qs_norm);
    r_op(&mut b);
    assert!(b.rdp[1].core_needs_qs, "cpu0's rcu_core leaves cpu1 armed");
    q(&mut b.gp, &mut b.rdp[1]); // the pair reports
    assert_eq!(b.gp.node.qsmask, 0b1100);
    assert!(!b.rdp[1].core_needs_qs);
    s_op(&mut b, 1, false);
    assert!(!b.gp.si_pending, "post-report control");
    q(&mut b.gp, &mut b.rdp[2]);
    s_op(&mut b, 2, false);
    assert!(b.gp.si_pending, "LEG A on cpu2");
    r_op(&mut b);
    q(&mut b.gp, &mut b.rdp[2]); // STILL reports despite the tick
    assert_eq!(b.gp.node.qsmask, 0b1000);
    q(&mut b.gp, &mut b.rdp[3]);
    q(&mut b.gp, &mut b.rdp[3]);
    assert_eq!(b.gp.node.qsmask, 0);
    s_op(&mut b, 3, false);
    assert!(!b.gp.si_pending, "post-pair control");
    assert!(bare_c(&mut b.gp, &mut b.rdp[0]));
    s_op(&mut b, 0, false);
    assert!(b.gp.si_pending, "LEG B/C: cb0 DONE, E equal");
    r_op(&mut b);
    assert_eq!(b.rdp[0].n_cbs_invoked, 1);
    assert!(!b.gp.si_pending);
    assert_eq!(b.gp.seams.dqs, 0);
    assert_eq!(b.gp.seams.stall_print, 0);
}

#[test]
fn pending_leg_d_watches_callbacks_beyond_next_ready() {
    // The frozen rcu_pending's LEG D ("has RCU gone idle with this
    // CPU needing another GP?") fires on callbacks queued BEYOND
    // the NEXT_READY tail: restempty is `!*tails[seg]` (the pin's
    // tail deref, NOT a seglen scan). It is unreachable in the
    // corpus — __call_rcu_common's own accelerate drains NEXT
    // before any tick can see it (the d2 probe's O records) — so
    // this construction-level test pins the leg (dropping it fails
    // HERE) and the restempty semantics (NEXT_READY-full, NEXT-empty
    // must NOT raise).
    let mut b = boot();
    let mut h0 = head();
    let mut h1 = head();
    let mut h2 = head();
    let p0 = &mut *h0 as *mut RcuHead;
    let p1 = &mut *h1 as *mut RcuHead;
    let p2 = &mut *h2 as *mut RcuHead;
    // A GP that already ENDED at seq 4 (idle now), rdp0 noted at 4.
    b.gp.state.gp_seq = 4;
    b.gp.node.gp_seq = 4;
    b.rdp[0].gp_seq = 4;
    b.rdp[0].cpu_no_qs_norm = false;
    // boot() leaves the cblist un-init'd (the call_rcu early-boot
    // leg normally establishes it in place); this test bypasses
    // call_rcu, so run the pin's rcu_segcblist_init here.
    b.rdp[0].cblist.init();
    // Control 1: one cb, accelerated to WAIT@8 — its GP is NOT
    // over at state 4, so every leg is false (WAIT@4 would make
    // LEG C's poll TRUE — that GP completed at seq 4). The exp
    // stamp is NOT_TRACKED exactly as the corpus call path stamps
    // it.
    unsafe { b.rdp[0].cblist.enqueue(p0) };
    assert!(b.rdp[0].cblist.accelerate(&RcuGpSeq {
        norm: 8,
        exp: RCU_GET_STATE_NOT_TRACKED
    }));
    s_op(&mut b, 0, false);
    assert!(!b.gp.si_pending, "pending WAIT alone: no leg fires");
    // Accelerate a second cb with a LATER stamp into NEXT_READY
    // (the pin's oldest-segment scan): still NOTHING beyond the
    // NEXT_READY tail — an impl testing seglen[NEXT_READY] would
    // raise here.
    unsafe { b.rdp[0].cblist.enqueue(p1) };
    assert!(b.rdp[0].cblist.accelerate(&RcuGpSeq {
        norm: 12,
        exp: RCU_GET_STATE_NOT_TRACKED
    }));
    assert_eq!(b.rdp[0].cblist.get_seglen(RCU_NEXT_READY_TAIL), 1);
    s_op(&mut b, 0, false);
    assert!(!b.gp.si_pending, "NEXT_READY full, NEXT empty: no D");
    // A THIRD callback left UNACCELERATED (queued, GP idle): LEG D.
    unsafe { b.rdp[0].cblist.enqueue(p2) };
    s_op(&mut b, 0, false);
    assert!(b.gp.si_pending, "LEG D: GP idle && !restempty(NEXT_READY)");
    assert_eq!(b.rdp[0].ticks_this_gp, 3);
    r_op(&mut b); // dispatch consumes; no DONE segment -> no batch
    assert!(!b.gp.si_pending);
    assert_eq!(b.rdp[0].cblist.n_cbs(), 3);
    assert_eq!(b.rdp[0].n_cbs_invoked, 0);
}
