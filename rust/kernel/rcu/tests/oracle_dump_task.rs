// SPDX-License-Identifier: GPL-2.0-only
//! M-B.31 (the `task` row) + M-B.32 (the `grace` row's G-2/G-3) —
//! the Rust mirror of the C oracle's corpus-task replay
//! (tools/oracle/rcu): the per-task PREEMPT_RCU reader state and
//! the BLOCKED-READER machinery over the grace-period machine.
//! Reads the generated corpus (paths via FERRINUX_RCU_CORPUS /
//! FERRINUX_RCU_DUMP), drives the production entries (task::
//! rcu_read_lock/unlock → rcu::reader's frozen legs → the rcu::gp
//! blocked family — NO interpreter-side arithmetic) plus the shared
//! machine verbs (W E G Q S F C R, the tests/oracle_dump.rs models
//! — the `c` op's note_context_switch included), and emits the
//! identical R (with the M-B.32 blknode column) + P + K + V record
//! grammar. run.sh diffs the dumps (x8 repeats).
//!
//! M-B.32 moved this grammar onto the RCU CRATE GLOBALS (gp::
//! gp_state() + gp::rcu_data_cpus()): the `u` op's production chain
//! reaches rcu_read_unlock_special — whose pinned body reads the
//! rcu_state/this_cpu singletons PARAMETER-FREE — and the blkd_tasks
//! head self-links are captured at boot on the STATIC machine (the
//! corpus-xa grammar's same pattern; the address-stability contract
//! of gp.rs's RcuNode docs).
//!
//! Grammar (corpus-task): `B <n>` boots (GP boot model + the task
//! pool); v/u the frozen reader pair on current; j <id> the current
//! switch; d <id> <nesting> the frozen depth setter with the target
//! swapped into current; p <id> <word> the union-word env script;
//! c <id> <preempt> <cpu> the frozen rcu_note_context_switch with
//! the target swapped into current and cpu <cpu> acting (restore
//! after — oracle_main.c's `c` case); the shared machine verbs drive
//! the machine (E enqueues into cpu 0's cblist — the K record's
//! observation; R dispatches rcu_core — the V record's).
//!
//! The C harness's fail-loud seam checks (exit 3) mirror as
//! assert_seams_quiet at the end of every replay (the M-B.31-era
//! rcu::reader panic sentinel is retired — the special family is
//! live machinery now).

use rcu::gp;
use rcu::gp::RcuBlockedTask as _; // trait views on the pool tasks
use rcu::*;

const NUM_CPUS: usize = gp::RCU_MODEL_CPUS; // the C harness geometry

#[allow(clippy::fn_to_numeric_cast_any)]
fn fnid(f: Option<unsafe fn(*mut RcuHead)>) -> usize {
    f.map(|g| g as usize).unwrap_or(0)
}

/// The invoke trace (the C harness's g_iv/g_iv_fn — see
/// tests/oracle_dump.rs): the callback fns log (head, fnid) when
/// INVOKED; the V record drains the buffer once per op.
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

// The Box storage is the point: stable addresses the chain walk's
// id lookup relies on (the tests/oracle_dump.rs Pool).
#[allow(clippy::vec_box)]
struct Pool(Vec<Box<RcuHead>>);

impl Pool {
    fn new() -> Self {
        Pool(
            (0..POOL)
                .map(|_| {
                    Box::new(RcuHead {
                        next: core::ptr::null_mut(),
                        func: None,
                    })
                })
                .collect(),
        )
    }
    fn reset(&mut self) {
        for b in self.0.iter_mut() {
            b.next = core::ptr::null_mut();
            b.func = None;
        }
    }
    fn ptr(&mut self, id: usize) -> *mut RcuHead {
        Box::as_mut_ptr(&mut self.0[id])
    }
    fn id_of(&self, p: *mut RcuHead) -> usize {
        self.0
            .iter()
            .position(|b| core::ptr::eq(Box::as_ptr(b), p))
            .expect("foreign head in the chain")
    }
}

struct Runner {
    /// The context_tracking rcu-watching counters (the C's
    /// g_ct_watching: ZERO before the first boot, 1 per boot).
    ct: [i32; NUM_CPUS],
    /// fqs_loop's loop-local first_gp_fqs (the C's g_first_fqs):
    /// true from a successful gp_init until the first FQS round.
    first_fqs: bool,
    out: String,
    op_i: i64,
}

impl Runner {
    /// The per-op roster record (the C dump_tasks): roster order,
    /// id, nesting, the union's .s word (0x%08x) and its four u8
    /// views, the acting-task flag, and the M-B.32 blocked-node
    /// column (`n<slot>` / `-` — the slot the gp.rs contract models
    /// the rcu_blocked_node pointer by; the C prints the node[1]
    /// geometry's single slot as n0).
    fn dump_tasks(&mut self) {
        for i in 0..task::nr_tasks() {
            let t = task::task_mut(i);
            let word = t.special_s();
            let bits = t.special_bits();
            let blknode = match t.blocked_node() {
                None => "-".to_string(),
                Some(slot) => format!("n{slot}"),
            };
            self.out.push_str(&format!(
                "R {} {} 0x{:08x} {} {} {} {} {} {}\n",
                i,
                t.rcu_read_lock_nesting,
                word,
                bits.blocked,
                bits.need_qs,
                bits.exp_hint,
                bits.need_mb,
                if task::cur_id() == i { 1 } else { 0 },
                blknode,
            ));
        }
    }

    /// The GP-machine state record — byte-identical field order to
    /// oracle_main.c's dump_machine (the tests/oracle_dump.rs
    /// mirror; the gp_tasks column prints `!= NULL` — LIVE since
    /// M-B.32).
    fn dump_machine(&mut self) {
        let m = gp::gp_state();
        let st = &m.state;
        let n = &m.node;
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
        for (i, r) in gp::rcu_data_cpus().iter().enumerate() {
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
        let r0 = &gp::rcu_data_cpus()[0];
        self.out.push_str(&format!(
            " {} {} {} {} {} {} {} {}\n",
            m.state.n_force_qs,
            m.seams.poll_new,
            // The task grammar fires NO enqueue-slice warn site (the
            // U op is absent); the GP sites live on the Machine
            // (reset per boot).
            m.warn_count,
            m.si_pending as i32,
            r0.blimit,
            r0.n_cbs_invoked,
            r0.qlen_last_fqs_check,
            r0.ticks_this_gp,
        ));
    }

    /// The K record (the cpu0 cblist chain, legacy pool-id format —
    /// the M-B.32 blocked-reader-spanning-enqueue observation, the C
    /// dump_cblist_chain's mirror).
    fn dump_cblist_chain(&mut self, pool: &Pool) {
        self.out.push('K');
        let mut p = gp::rcu_data_this_cpu().cblist.head();
        if p.is_null() {
            self.out.push_str(" -");
        } else {
            while !p.is_null() {
                let id = pool.id_of(p);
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
    }

    /// The V record (the R op's invocations — the C dump_state's
    /// block, drained per op).
    fn dump_invoked(&mut self, pool: &Pool) {
        self.out.push('V');
        // SAFETY: single-threaded oracle process (InvokedTrace).
        let iv = unsafe { &mut *IV.0.get() };
        if iv.is_empty() {
            self.out.push_str(" -");
        } else {
            for (p, f) in iv.drain(..) {
                let id = pool.id_of(p);
                self.out.push_str(&format!(" {id}:{f}"));
            }
        }
        self.out.push('\n');
    }

    /// The corpus-task boot (op `B <n>`, oracle_main.c's
    /// reset_scenario_task): the GP boot model (reset_scenario_gp —
    /// which RE-INITIALIZES the blkd_tasks head IN PLACE on the
    /// static machine, the zero_machines legs) together with the
    /// task-pool half in the task crate. cblist.init runs IN PLACE
    /// on the final (static) placement — the self-aliasing tails.
    fn boot(&mut self, n: i64) {
        assert!(
            (1..=task::NUM_TASKS as i64).contains(&n),
            "B task count out of range"
        );
        gp::gp_state().reset_scenario();
        gp::gp_state().boot_gp(NUM_CPUS);
        for (c, r) in gp::rcu_data_cpus().iter_mut().enumerate() {
            *r = RcuData::zeroed();
            r.mynode_is_root = true;
            r.grpmask = 1u64 << c;
            r.beenonline = true;
            r.cpu_no_qs_norm = true;
            r.iw_gp_seq = r.gp_seq.wrapping_sub(1);
            r.blimit = DEFAULT_RCU_BLIMIT; /* tree.c:4327 */
            r.cblist.init();
        }
        self.ct = [1; NUM_CPUS];
        self.first_fqs = true;
        task::boot_task_pool(n as usize);
    }

    /// The out-of-range checks mirror the C op guards (j/d/p/c test
    /// against the BOOT SIZE, not the pool; `c` also bounds cpu).
    fn check_task(&self, id: i64, op: &str) -> usize {
        assert!(
            id >= 0 && (id as usize) < task::nr_tasks(),
            "{op} task out of range"
        );
        id as usize
    }

    fn check_cpu(&self, cpu: i64, op: &str) -> usize {
        assert!(
            cpu >= 0 && (cpu as usize) < NUM_CPUS,
            "{op} cpu out of range"
        );
        cpu as usize
    }

    fn run_op(&mut self, pool: &mut Pool, op: &str, toks: &[i64]) {
        let a = toks.first().copied().unwrap_or(0);
        let bb = toks.get(1).copied().unwrap_or(0);
        let c = toks.get(2).copied().unwrap_or(0);
        // No `ret` model: the task grammar's records (R P K V) print
        // no op result (the C sets its `ret` but the task dump
        // branch never reads it).
        match op {
            "B" => self.boot(a),
            "v" => task::rcu_read_lock(),
            "u" => task::rcu_read_unlock(),
            "j" => {
                let id = self.check_task(a, "j");
                task::set_current(id);
            }
            "d" => {
                // The frozen rcu_preempt_depth_set over the TARGET
                // (the C swaps current in, runs the setter, and
                // restores — the pinned function only ever touches
                // current; here the contract parameter IS the
                // target, the same operation).
                let id = self.check_task(a, "d");
                reader::rcu_preempt_depth_set(&mut *task::task_mut(id), bb as i32);
            }
            "p" => {
                let id = self.check_task(a, "p");
                task::task_mut(id).special_set(bb as u32);
            }
            "c" => {
                // rcu_note_context_switch(bb != 0) for task a
                // acting on cpu c (M-B.32): the C swaps current in,
                // activates cpu c, runs the FROZEN note, syncs back
                // and restores current (oracle_main.c's `c` case —
                // the cpu travels with the op because the post-op
                // sync re-activates cpu 0).
                let id = self.check_task(a, "c");
                let cpu = self.check_cpu(c, "c");
                let save = task::cur_id();
                task::set_current(id);
                let rdp = &mut gp::rcu_data_cpus()[cpu];
                gp::gp_state().note_context_switch(&mut *task::task_mut(id), rdp, bb != 0);
                task::set_current(save);
            }
            // ---- machine verbs (the tests/oracle_dump.rs models
            // over the rcu-crate globals, docs/design/
            // rcu-reader-block.md §2) ----
            "W" => gp::rcu_data_this_cpu().qlen_last_fqs_check = a,
            "E" => {
                let f = if a & 1 == 1 { CB_B } else { CB_A };
                unsafe {
                    call_rcu(
                        &mut gp::rcu_data_this_cpu(),
                        pool.ptr(a as usize),
                        Some(f),
                        false,
                        self.ct[0] & gp::CT_RCU_WATCHING != 0,
                        &mut gp::gp_state(),
                    );
                }
            }
            "G" => {
                if gp::gp_state().gp_init(&mut gp::rcu_data_this_cpu()) {
                    self.first_fqs = true; /* fqs_loop entry */
                }
            }
            "Q" => {
                let cpu = self.check_cpu(a, "Q");
                // The tick + core quiescence leg (design §4): the
                // frozen rcu_qs + rcu_check_quiescent_state pair on
                // the OP'S cpu.
                let mut cpus = gp::rcu_data_cpus();
                gp::gp_state().rcu_qs(&mut cpus[cpu]);
                gp::gp_state().check_quiescent_state(&mut cpus[cpu]);
            }
            "C" => {
                // The fqs-loop EXIT gate (the C harness's bare-C
                // branch, active cpu 0) — with the LIVE blocked-
                // readers clause (prediction P7: GP1 stays gated).
                let mut gfp = gp::gp_state().state.gp_flags;
                let machine = gp::gp_state();
                let go = machine.gp_in_progress()
                    && machine.gp_fqs_check_wake(&mut gfp)
                    && machine.node.qsmask == 0
                    && !machine.preempt_blocked_readers_cgp();
                drop(machine);
                if go {
                    gp::gp_state().gp_cleanup(&mut gp::rcu_data_this_cpu());
                }
            }
            "F" => {
                // one fqs_loop wake + FROZEN rcu_gp_fqs/force_qs_rnp
                // round (the spans-gp scenario's boost-leg walk:
                // the frozen !RCU_BOOST initiate_boost stub, the
                // `boost` seam retired — M-B.32).
                assert!(gp::gp_state().gp_in_progress(), "F without a GP");
                gp::gp_state().state.gp_state = gp::RCU_GP_DOING_FQS;
                gp::gp_state().gp_fqs(self.first_fqs, &mut *gp::rcu_data_cpus(), &self.ct);
                self.first_fqs = false;
            }
            "S" => {
                // ONE scheduler tick on cpu a (G-4c): the frozen
                // rcu_sched_clock_irq with user flag b (the current
                // task participates via the LIVE flavor hook).
                let cpu = self.check_cpu(a, "S");
                let user = bb != 0;
                let mut cpus = gp::rcu_data_cpus();
                gp::gp_state().rcu_sched_clock_irq(&mut cpus[cpu], user, &mut *task::current());
            }
            "R" => {
                // ONE RCU_SOFTIRQ dispatch + service on cpu 0
                // (G-4b): the dispatch consumes the raise bit, then
                // the frozen rcu_core runs for the acting (cpu 0)
                // rdp — the live PREEMPT_COUNT deferred-QS leg over
                // the current task included (M-B.32).
                gp::gp_state().si_pending = false;
                gp::gp_state().rcu_core(&mut gp::rcu_data_this_cpu(), &mut *task::current());
            }
            other => panic!("corpus-task: unknown op {other}"),
        }
        self.dump_tasks();
        self.dump_machine();
        self.dump_cblist_chain(pool);
        self.dump_invoked(pool);
        self.op_i += 1;
    }

    /// The C harness's exit-3 fail-loud machine checks (the
    /// tests/oracle_dump.rs mirror). M-B.32 retired the `boost`
    /// check (the frozen !RCU_BOOST stub is the live body) and the
    /// rcu::reader panic sentinel (the special family is live).
    fn assert_seams_quiet(&self) {
        let machine = gp::gp_state();
        let s = &machine.seams;
        assert_eq!(s.poll_new, 0, "start_poll_synchronize_rcu fired");
        assert_eq!(s.kthread, 0, "invoke_rcu_core_kthread fired");
        assert_eq!(s.dqs, 0, "the set_need_resched_current legs fired");
        assert_eq!(s.show_stalls, 0, "show_rcu_gp_kthreads fired");
        assert_eq!(s.stall_print, 0, "a stall printer fired");
        assert_eq!(s.dump_blkd, 0, "dump_blkd_tasks fired");
        assert_eq!(s.resched, 0, "resched_cpu fired");
        assert_eq!(s.irq_work, 0, "irq_work_queue_on fired");
        assert_eq!(
            machine.state.gp_wake_seq, 0,
            "gp_wake_seq moved (no kthread exists to wake)"
        );
    }
}

#[test]
fn scenario_corpus_task_differential_dump() {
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
    // The C statics' zero initial state (g_task_pool is bss; the
    // pool's pre-boot state is unreachable — the roster is empty
    // until the first `B` — and the task crate's statics already
    // carry Task::new() per slot with nr_tasks = 0; the machine and
    // rdp globals are the rcu crate's statics in their zeroed state
    // — the C's pre-zero_machines state the first `B` resets).
    let mut runner = Runner {
        ct: [0; NUM_CPUS],
        first_fqs: true,
        out,
        op_i: 0,
    };
    for line in corpus.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            runner.out.push_str(line);
            runner.out.push('\n');
            // The C main's marker probe (sscanf == 1): EXACTLY
            // "# scenario-task NAME" (one token). The marker only
            // ARMS the grammar — the boot is the `B <n>` op (the
            // corpus-xa precedent). A wrapped comment merely
            // STARTING "# scenario" echoes (the G-4b hardening).
            if let Some(rest) = line.strip_prefix("# scenario-task ") {
                if rest.split_whitespace().count() == 1 {
                    runner.op_i = 0;
                    // The C's g_iv_n reset rides zero_machines (the
                    // B op); a marker with NO boot can only precede
                    // one in this grammar — clearing here is the
                    // same ordering.
                    unsafe { (*IV.0.get()).clear() };
                    pool.reset();
                }
            } else if line.starts_with("# scenario") {
                panic!("corpus-task interpreter: non-task scenario marker");
            }
            continue;
        }
        let mut it = line.split_whitespace();
        let op = it.next().unwrap().to_string();
        let toks: Vec<i64> = it.map(|t| t.parse().unwrap()).collect();
        runner.run_op(&mut pool, &op, &toks);
    }
    runner.assert_seams_quiet();
    out = runner.out;
    std::fs::write(&dump_path, out).unwrap();
}
