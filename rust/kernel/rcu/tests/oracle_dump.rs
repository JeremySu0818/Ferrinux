// SPDX-License-Identifier: GPL-2.0-only
//! M-B.21c + M-B.26 — the Rust mirror of the C oracle's corpus
//! replay (tools/oracle/rcu). Reads the generated concrete corpus
//! (paths via FERRINUX_RCU_CORPUS / FERRINUX_RCU_DUMP), drives the
//! rust/kernel/rcu mirror (SegCbList + the grace-period Machine)
//! through the identical op sequence, and emits the identical O/K/V
//! (+ GP-scenario P, with the G-4b `sw blimit invk qlen` tail and
//! the G-4c `tick` column) dump grammar. run.sh diffs the two dumps
//! (×8 repeats).
//!
//! The environment-model correspondences (the C harness's citations
//! in oracle_main.c): this_cpu_ptr ≡ the SELECTED RcuData (the C's
//! active-object swap needs no copy model here — the ops pass the
//! acting CPU's index); the irq state ≡ the per-op bool; the kick
//! guard ≡ the machine's own evaluation of the (identical) guard
//! expression with its REAL body (the note column ≡ the machine's
//! note_gp_changes calls-in counter, the C harness's wrapper); the
//! WARN count ≡ the per-callsite-ONCE model — the enqueue-slice
//! sites (0-2) here, the GP sites (3+) on the machine, the flags
//! living across scenarios while the count resets (the C's static
//! lives, g_warn_count resets); the GP-kthread/SOFTIRQ/SCHEDULER
//! seam ≡ the corpus ops themselves (G = the frozen rcu_gp_init
//! under the design §4 cpu0-kthread model, Q = rcu_qs +
//! rcu_check_quiescent_state on the op's cpu, bare C = the frozen
//! fqs-loop exit gate + rcu_gp_cleanup, R = ONE RCU_SOFTIRQ dispatch
//! (clearing the raise bit) + the frozen rcu_core on cpu 0 — the
//! G-4b batch quantum, the raise bit, blimit recovery and the qlen
//! reset, observed via the V invoke record and the P tail), the
//! fail-loud seam counters
//! asserted zero at the end (the C's exit-3 checks).

use core::ptr;
use rcu::gp::{self, Machine};
use rcu::*;

const NUM_CPUS: usize = 4; // the harness geometry (design §1)

// The callback-identity model (the C dump's fnid column): same-binary
// function identity via address casts — the whole point of the check.
#[allow(clippy::fn_to_numeric_cast_any)]
fn fnid(f: Option<unsafe fn(*mut RcuHead)>) -> usize {
    f.map(|g| g as usize).unwrap_or(0)
}

/// The G-4b invoke trace (the C harness's `g_iv`/`g_iv_fn` globals —
/// the `trace_rcu_invoke_callback` position): the callback fns log
/// (head address, fnid) when INVOKED (rcu_do_batch zeroes `func`
/// before calling, so the entry survives nowhere else); the V record
/// drains the buffer once per op. Soundness: single-threaded oracle
/// process (one #[test], serialized ops) — the global-mutable log is
/// the harness model, not production state.
struct InvokedTrace(core::cell::UnsafeCell<Vec<(*mut RcuHead, usize)>>);
// SAFETY: the oracle test runs on one thread (the corpus driver is
// a single serialized loop; no reentrancy across the log push — the
// callback bodies only push).
unsafe impl Sync for InvokedTrace {}
static IV: InvokedTrace = InvokedTrace(core::cell::UnsafeCell::new(Vec::new()));

fn log_invoke(h: *mut RcuHead, fnid: usize) {
    // SAFETY: single-threaded (see InvokedTrace); no aliasing
    // borrow of the Vec spans the push.
    unsafe { (*IV.0.get()).push((h, fnid)) };
}

// Compare the exact stored pointers. Reifying the same function
// again can yield a different address (including under Miri).
static CB_A: unsafe fn(*mut RcuHead) = cb_a;
static CB_B: unsafe fn(*mut RcuHead) = cb_b;

fn cb_a(h: *mut RcuHead) {
    log_invoke(h, 0);
}
fn cb_b(h: *mut RcuHead) {
    log_invoke(h, 1);
}

const POOL: usize = 512;

// The Box storage is the point: stable addresses the chain/tail
// address-matching (bounds, dump) relies on — Vec<RcuHead> would move.
#[allow(clippy::vec_box)]
struct Pool(Vec<Box<RcuHead>>);

impl Pool {
    fn new() -> Self {
        Pool(
            (0..POOL)
                .map(|_| {
                    Box::new(RcuHead {
                        next: ptr::null_mut(),
                        func: None,
                    })
                })
                .collect(),
        )
    }
    fn reset(&mut self) {
        for b in self.0.iter_mut() {
            b.next = ptr::null_mut();
            b.func = None;
        }
    }
    fn ptr(&mut self, id: usize) -> *mut RcuHead {
        Box::as_mut_ptr(&mut self.0[id])
    }
    /// The slot `k+1` whose address a tail slot could hold.
    fn next_slot(&self, k: usize) -> *mut *mut RcuHead {
        Box::as_ptr(&self.0[k]).cast_mut().cast() // repr(C), next at offset 0
    }
}

struct Runner {
    /// The four CPUs' rdp (the C's per-cpu array; the enqueue-slice
    /// corpus drives cpu 0's cblist — `lst()`).
    rdp: [RcuData; NUM_CPUS],
    /// The context_tracking rcu-watching counters (G-4a; the C
    /// harness's g_ct_watching env array — boot 1 =
    /// watching-kernel, scripted by the D op).
    ct: [i32; NUM_CPUS],
    /// fqs_loop's loop-local first_gp_fqs (the C's g_first_fqs):
    /// true from a successful gp_init until the first FQS round.
    first_fqs: bool,
    /// The grace-period machine (rcu_state + the single node + the
    /// seam counters + the GP warn sites).
    gp: Machine,
    out: String,
    op_i: i64,
    warn_total: i64,
    /// Global per-site WARN_ON_ONCE flags for the ENQUEUE-SLICE
    /// sites (the C's `__warned_once` statics live across scenarios;
    /// g_warn_count resets per scenario). Sites: 0 =
    /// __call_rcu_common !func; 1 = disable !empty; 2 = disable
    /// n_cbs. (The GP sites live on the Machine — same lifecycle via
    /// `Machine::reset_scenario`.)
    warned_sites: u32,
    /// The scenario is `# scenario-gp` (P records after every op).
    gp_scenario: bool,
    /// A legacy scenario fired the kick guard (the note counter grew
    /// — P records from then on).
    machine_touched: bool,
}

impl Runner {
    fn new(out: &mut String) -> Self {
        Runner {
            rdp: [
                RcuData::zeroed(),
                RcuData::zeroed(),
                RcuData::zeroed(),
                RcuData::zeroed(),
            ],
            ct: [1; NUM_CPUS],
            first_fqs: true,
            gp: Machine::new(),
            out: core::mem::take(out),
            op_i: 0,
            warn_total: 0,
            warned_sites: 0,
            gp_scenario: false,
            machine_touched: false,
        }
    }

    fn fire_site(&mut self, site: u32) {
        let bit = 1u32 << site;
        if self.warned_sites & bit == 0 {
            self.warned_sites |= bit;
            self.warn_total += 1;
        }
    }

    /// The total fired-site count (the C's single g_warn_count,
    /// summed across the two flag sets).
    fn warn_count(&self) -> i64 {
        self.warn_total + self.gp.warn_count
    }

    /// The legacy (enqueue-slice) scenario reset: the static-zero
    /// premise; mynode is the C harness's static constant wiring
    /// (zero_machines) on every rdp.
    fn reset_legacy(&mut self) {
        self.gp.reset_scenario();
        for r in self.rdp.iter_mut() {
            *r = RcuData::zeroed();
            r.mynode_is_root = true;
        }
        self.ct = [1; NUM_CPUS];
        self.first_fqs = true;
    }

    /// The GP scenario's BOOT model (design rcu-grace-slice.md §5;
    /// the C harness's reset_scenario_gp): the node/state half via
    /// Machine::boot_gp + the tree.c:4343-4349 + 3195-3198 rdp half
    /// per online CPU. cblist.init runs on the FINAL placement
    /// (the tails self-alias — the crate's no-move-after-init
    /// contract).
    fn reset_boot(&mut self) {
        self.gp.reset_scenario();
        self.gp.boot_gp(NUM_CPUS);
        for (c, r) in self.rdp.iter_mut().enumerate() {
            *r = RcuData::zeroed();
            r.mynode_is_root = true;
            r.grpmask = 1u64 << c;
            r.beenonline = true;
            r.cpu_no_qs_norm = true;
            r.iw_gp_seq = r.gp_seq.wrapping_sub(1);
            r.blimit = DEFAULT_RCU_BLIMIT; /* tree.c:4327 (rcu_cpu_
                                            * starting) — G-4b
                                            * observable via the P
                                            * blimit column */
            r.cblist.init();
        }
        self.ct = [1; NUM_CPUS];
        self.first_fqs = true;
    }

    fn bounds(&self, pool: &Pool, s: &SegCbList) -> [i64; 4] {
        let mut found = [-1i64; 4];
        for (f, t) in found.iter_mut().zip(s.tails().iter()) {
            if ptr::eq(*t, s.head_slot()) {
                *f = 0;
            }
        }
        let mut p = s.head();
        let mut k = 0;
        while !p.is_null() {
            // The pool id = address match (Box storage).
            let id = pool
                .0
                .iter()
                .position(|b| ptr::eq(Box::as_ptr(b), p))
                .expect("foreign head in the chain");
            let slot = pool.next_slot(id);
            for (f, t) in found.iter_mut().zip(s.tails().iter()) {
                if *f < 0 && ptr::eq(*t, slot) {
                    *f = (id + 1) as i64;
                }
            }
            p = unsafe { (*p).next };
            k += 1;
            assert!(k <= POOL, "chain cycle");
        }
        found
    }

    fn dump_state(&mut self, pool: &Pool, op: &str, ret: i64) {
        let s = &self.rdp[0].cblist;
        let b = self.bounds(pool, s);
        self.out.push_str(&format!(
            "O {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}\n",
            self.op_i,
            op.as_bytes()[0] as char,
            s.n_cbs(),
            s.get_seglen(0),
            s.get_seglen(1),
            s.get_seglen(2),
            s.get_seglen(3),
            if s.is_enabled() { 1 } else { 0 },
            b[0],
            b[1],
            b[2],
            b[3],
            s.gp_seq[1].norm,
            s.gp_seq[2].norm,
            ret,
            self.gp.note_calls,
            self.warn_count(),
        ));
        self.out.push('K');
        let mut p = s.head();
        if p.is_null() {
            self.out.push_str(" -");
        } else {
            while !p.is_null() {
                let id = pool
                    .0
                    .iter()
                    .position(|bb| ptr::eq(Box::as_ptr(bb), p))
                    .expect("foreign head in the chain");
                let f = unsafe { (*p).func };
                let fnid = if fnid(f) == fnid(Some(CB_A)) {
                    0
                } else if fnid(f) == fnid(Some(CB_B)) {
                    1
                } else {
                    2
                };
                self.out.push_str(&format!(" {id}:{fnid}"));
                p = unsafe { (*p).next };
            }
        }
        self.out.push('\n');
        // The G-4b invoke record (the trace_rcu_invoke_callback
        // position): the callbacks INVOKED since the last op, in
        // invocation order ("-" = none) — drained per op (the C's
        // g_iv_n reset in dump_state).
        self.out.push('V');
        // SAFETY: single-threaded oracle process (InvokedTrace).
        let iv = unsafe { &mut *IV.0.get() };
        if iv.is_empty() {
            self.out.push_str(" -");
        } else {
            for (p, f) in iv.drain(..) {
                let id = pool
                    .0
                    .iter()
                    .position(|b| ptr::eq(Box::as_ptr(b), p))
                    .expect("invoked head outside the pool");
                self.out.push_str(&format!(" {id}:{f}"));
            }
        }
        self.out.push('\n');
    }

    /// The GP-machine state record (design rcu-grace-slice.md §6) —
    /// byte-identical field order to oracle_main.c's dump_machine.
    fn dump_machine(&mut self) {
        let st = &self.gp.state;
        let n = &self.gp.node;
        self.out.push_str(&format!(
            "P {} {} {} {} {} {} {} {} {} {} {} {}",
            st.gp_seq,
            n.gp_seq,
            n.gp_seq_needed,
            n.qsmask,
            n.qsmaskinit,
            n.qsmaskinitnext,
            n.gp_tasks.is_some() as i32,
            st.gp_flags,
            st.gp_state,
            st.gp_seq_polled,
            st.expedited_sequence,
            st.gp_wake_seq,
        ));
        for (i, r) in self.rdp.iter().enumerate() {
            // union rcu_noqs.s = the norm byte | (exp byte << 8);
            // exp is pinned 0 (no expedited GP at this phase).
            let noqs = r.cpu_no_qs_norm as i32;
            self.out.push_str(&format!(
                " {} {} {} {} {} {}",
                r.gp_seq,
                r.gp_seq_needed,
                r.core_needs_qs as i32,
                noqs,
                r.watching_snap,
                self.ct[i],
            ));
        }
        self.out.push_str(&format!(
            " {} {} {} {} {} {} {} {}\n",
            st.n_force_qs,
            self.gp.seams.poll_new,
            self.warn_count(),
            // G-4b tail (cpu 0 — the acting/softirq cpu): the
            // RCU_SOFTIRQ raise bit, the batch limit, the invoked
            // total, the fqs-check backlog.
            self.gp.si_pending as i32,
            self.rdp[0].blimit,
            self.rdp[0].n_cbs_invoked,
            self.rdp[0].qlen_last_fqs_check,
            // G-4c: cpu0's stall tick counter (zeroed per note leg).
            self.rdp[0].ticks_this_gp,
        ));
    }

    fn run_op(&mut self, pool: &mut Pool, op: &str, toks: &[i64]) {
        let a = toks.first().copied().unwrap_or(0);
        let b = toks.get(1).copied().unwrap_or(0);
        let prev_note = self.gp.note_calls;
        let mut ret: i64 = -1;
        match op {
            "W" => self.rdp[0].qlen_last_fqs_check = a,
            "N" => self.rdp[0].cblist.init(),
            "X" => {
                // rcu_segcblist.c:257-263 WARN_ON_ONCE(!empty) +
                // WARN_ON_ONCE(n_cbs) — evaluated PRE-disable (the
                // diagnostics fire, the flag clear proceeds).
                if !self.rdp[0].cblist.is_empty() {
                    self.fire_site(1);
                }
                if self.rdp[0].cblist.n_cbs() != 0 {
                    self.fire_site(2);
                }
                self.rdp[0].cblist.disable();
            }
            "E" | "I" => {
                let irqs = op == "I";
                let f = if a & 1 == 1 { CB_B } else { CB_A };
                unsafe {
                    call_rcu(
                        &mut self.rdp[0],
                        pool.ptr(a as usize),
                        Some(f),
                        irqs,
                        self.ct[0] & gp::CT_RCU_WATCHING != 0,
                        &mut self.gp,
                    );
                }
            }
            "U" => {
                unsafe {
                    call_rcu(
                        &mut self.rdp[0],
                        pool.ptr(a as usize),
                        None,
                        false,
                        self.ct[0] & gp::CT_RCU_WATCHING != 0,
                        &mut self.gp,
                    );
                }
                // tree.c:3163 WARN_ON_ONCE(!func).
                self.fire_site(0);
            }
            "T" => {
                ret = unsafe { self.rdp[0].cblist.entrain(pool.ptr(a as usize)) } as i64;
            }
            "A" => {
                self.gp.node.gp_seq = a as u64;
                self.gp.state.expedited_sequence = b as u64;
                let poll = GpPollState {
                    root_gp_seq: self.gp.node.gp_seq,
                    expedited_sequence: self.gp.state.expedited_sequence,
                };
                self.rdp[0].cblist.advance(&poll);
            }
            "C" => {
                if !toks.is_empty() {
                    // nf >= 2 (the C harness counts the op token in
                    // sscanf's return): the enqueue-slice accelerate.
                    let gs = RcuGpSeq {
                        norm: a as u64,
                        exp: if toks.len() >= 2 {
                            b as u64
                        } else {
                            RCU_GET_STATE_NOT_TRACKED
                        },
                    };
                    ret = self.rdp[0].cblist.accelerate(&gs) as i64;
                } else {
                    // The fqs-loop EXIT gate (the C harness's bare-C
                    // branch, oracle_main.c): the frozen
                    // rcu_gp_fqs_check_wake + the completion clauses
                    // -> rcu_gp_cleanup.
                    let mut gfp = self.gp.state.gp_flags;
                    if self.gp.gp_in_progress()
                        && self.gp.gp_fqs_check_wake(&mut gfp)
                        && self.gp.node.qsmask == 0
                        && !self.gp.preempt_blocked_readers_cgp()
                    {
                        self.gp.gp_cleanup(&mut self.rdp[0]);
                        ret = 1;
                    } else {
                        ret = 0;
                    }
                }
            }
            "M" => {
                let mut t = SegCbList::zeroed();
                t.init();
                // SAFETY: initialized stationary lists, heads owned by the live pool.
                unsafe {
                    t.merge(&mut self.rdp[0].cblist);
                }
                // SAFETY: initialized stationary lists, heads owned by the live pool.
                unsafe {
                    self.rdp[0].cblist.merge(&mut t);
                }
            }
            "G" => {
                ret = self.gp.gp_init(&mut self.rdp[0]) as i64;
                if ret != 0 {
                    self.first_fqs = true; /* fqs_loop entry */
                }
            }
            "F" => {
                // one fqs_loop wake + FROZEN rcu_gp_fqs/force_qs_rnp
                // round (G-4a); the scan addresses all four rdp
                // canonical copies, so no activation switch (as G/C).
                assert!(self.gp.gp_in_progress(), "F without a GP");
                self.gp.state.gp_state = gp::RCU_GP_DOING_FQS;
                self.gp.gp_fqs(self.first_fqs, &mut self.rdp, &self.ct);
                self.first_fqs = false;
            }
            "S" => {
                // ONE scheduler tick on cpu a (G-4c; `S`, NOT `T` —
                // T is the legacy entrain op above): the frozen
                // rcu_sched_clock_irq with user flag b — the flavor
                // hook's QS report for that cpu, rcu_pending's
                // RAISE decision (sets sw; the R op's dispatch
                // consumes), the inert stall witness.
                let cpu = a as usize;
                assert!(cpu < NUM_CPUS, "T cpu out of range");
                let user = b != 0;
                // The legacy grammar never boots the task pool and
                // never touches the special family: the current
                // task (the C harness's constant zeroed
                // g_task_pool[0]) is inert here — M-B.32's flavor
                // hook reads only its (zero) nesting.
                self.gp
                    .rcu_sched_clock_irq(&mut self.rdp[cpu], user, &mut *task::task_mut(0));
            }
            "D" => {
                let cpu = a as usize;
                assert!(cpu < NUM_CPUS, "D cpu out of range");
                self.ct[cpu] = b as i32;
            }
            "R" => {
                // ONE RCU_SOFTIRQ dispatch + service on cpu 0
                // (G-4b): the dispatch consumes the raise bit, then
                // the frozen rcu_core runs for the acting (cpu 0)
                // rdp — the canonical copy (no activation switch,
                // as G/F/C).
                self.gp.si_pending = false;
                self.gp.rcu_core(&mut self.rdp[0], &mut *task::task_mut(0));
            }
            "Q" => {
                let cpu = a as usize;
                assert!(cpu < NUM_CPUS, "Q cpu out of range");
                // The tick + core quiescence leg (design §4): the
                // frozen rcu_qs + rcu_check_quiescent_state pair on
                // the OP'S cpu.
                self.gp.rcu_qs(&mut self.rdp[cpu]);
                self.gp.check_quiescent_state(&mut self.rdp[cpu]);
            }
            other => panic!("unknown op {other}"),
        }
        if self.gp.note_calls > prev_note {
            self.machine_touched = true;
        }
        self.dump_state(pool, op, ret);
        if self.gp_scenario || self.machine_touched {
            self.dump_machine();
        }
        self.op_i += 1;
    }

    /// The C harness's exit-3 fail-loud checks (run.sh inherits the
    /// nonzero exit). G-4b: `invoke_core` retired (the raise bit is
    /// OBSERVABLE now, not a seam); `dqs`/`kthread`/`show_stalls`
    /// joined.
    fn assert_seams_quiet(&self) {
        let s = &self.gp.seams;
        assert_eq!(s.poll_new, 0, "start_poll_synchronize_rcu fired");
        assert_eq!(s.kthread, 0, "invoke_rcu_core_kthread fired");
        assert_eq!(s.dqs, 0, "the deferred-QS legs fired");
        assert_eq!(s.show_stalls, 0, "show_rcu_gp_kthreads fired");
        assert_eq!(s.stall_print, 0, "a stall printer fired");
        assert_eq!(s.dump_blkd, 0, "dump_blkd_tasks fired");
        assert_eq!(s.resched, 0, "resched_cpu fired");
        assert_eq!(s.irq_work, 0, "irq_work_queue_on fired");
        // M-B.32 retired the `boost` check: the frozen !RCU_BOOST
        // initiate_boost stub (unlock-only) is the live body.
        assert_eq!(
            self.gp.state.gp_wake_seq, 0,
            "gp_wake_seq moved (no kthread exists to wake)"
        );
    }

    fn finish(self, out: &mut String) {
        *out = self.out;
    }
}

#[test]
fn scenario_corpus_differential_dump() {
    let corpus_path = match std::env::var("FERRINUX_RCU_CORPUS") {
        Ok(p) => p,
        Err(_) => {
            eprintln!(
                "FERRINUX_RCU_CORPUS unset — skipping (run via \
                       tools/oracle/rcu/run.sh)"
            );
            return;
        }
    };
    let dump_path = std::env::var("FERRINUX_RCU_DUMP").expect("FERRINUX_RCU_DUMP");
    let corpus = std::fs::read_to_string(&corpus_path).unwrap();

    let mut pool = Pool::new();
    let mut out = String::new();
    let mut runner = Runner::new(&mut out);
    for line in corpus.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            runner.out.push_str(line);
            runner.out.push('\n');
            // G-4b grammar hardening (mirror of the C main's
            // `sscanf("%127s %c") == 1` probe in oracle_main.c): a
            // marker is EXACTLY "# scenario NAME" /
            // "# scenario-gp NAME" — a single token after the
            // keyword. A wrapped comment merely STARTING
            // "# scenario" echoes only: the old loose prefix test
            // silently legacy-reset the quantum scenario (a
            // wrapped word ("scenario),") blew away its GP boot,
            // blimit and every record baseline).
            let mut marker_gp: Option<bool> = None;
            for (kw, gp) in [("# scenario-gp ", true), ("# scenario ", false)] {
                if let Some(rest) = line.strip_prefix(kw) {
                    if rest.split_whitespace().count() == 1 {
                        marker_gp = Some(gp);
                    }
                    break;
                }
            }
            if let Some(gp) = marker_gp {
                runner.gp_scenario = gp;
                if gp {
                    runner.reset_boot();
                } else {
                    runner.reset_legacy();
                }
                runner.machine_touched = false;
                pool.reset();
                // G-4b: the invoke-trace buffer resets per scenario
                // (the C's g_iv_n in zero_machines).
                unsafe { (*IV.0.get()).clear() };
                runner.warn_total = 0;
                runner.op_i = 0;
            }
            continue;
        }
        let mut it = line.split_whitespace();
        let op = it.next().unwrap().to_string();
        let toks: Vec<i64> = it.map(|t| t.parse().unwrap()).collect();
        runner.run_op(&mut pool, &op, &toks);
    }
    runner.assert_seams_quiet();
    runner.finish(&mut out);
    std::fs::write(&dump_path, out).unwrap();
}
