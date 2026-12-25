// SPDX-License-Identifier: GPL-2.0-only
//! M-B.31 (the `task` row) — the Rust mirror of the C oracle's
//! corpus-task replay (tools/oracle/rcu): the per-task PREEMPT_RCU
//! reader state over the grace-period machine's rest witness. Reads
//! the generated corpus (paths via FERRINUX_RCU_CORPUS /
//! FERRINUX_RCU_DUMP), drives the task crate's production entries
//! (task::rcu_read_lock/unlock -> rcu::reader's frozen legs over
//! the global pool + current slot — NO interpreter-side
//! arithmetic) and emits the identical R roster + P machine dump
//! (oracle_main.c's dump_tasks/dump_machine are the shared
//! contract). run.sh diffs the dumps (x8 repeats).
//!
//! Grammar (corpus-task only): `B <n>` boots (GP boot model + the
//! task pool); v/u the frozen reader pair on current; j <id> the
//! current switch; d <id> <nesting> the frozen depth setter with
//! the target swapped into current; p <id> <word> the union-word
//! env script.
//!
//! The C harness's fail-loud seam checks (exit 3) mirror as the
//! rcu::reader panic sentinel (rcu_read_unlock_special — reached
//! at the CALL, earlier and louder than the C's end-of-run exit)
//! plus assert_seams_quiet for the machine seams at the end of
//! every replay.

use rcu::gp::Machine;
use rcu::reader;
use rcu::*;

const NUM_CPUS: usize = 4; // the C harness geometry

struct Runner {
    /// The grace-period machine (the C's rcu_state + the root
    /// node — rest-witness storage only: no machine verb runs in
    /// this grammar).
    gp: Machine,
    /// The four CPUs' rdp (the C's g_rcu_cpus[]; boot-set and
    /// never moved — the P tail's columns).
    rdp: [RcuData; NUM_CPUS],
    /// context_tracking rcu-watching counters (the C's
    /// g_ct_watching: ZERO before the first boot, 1 per boot).
    ct: [i32; NUM_CPUS],
    out: String,
    op_i: i64,
}

impl Runner {
    /// The corpus-task boot (op `B <n>`, oracle_main.c's
    /// reset_scenario_task): the GP boot model (reset_scenario_gp)
    /// together with the task-pool half in the task crate.
    /// cblist.init runs IN PLACE on the final placement (the
    /// self-aliasing tails — the rdp live in this Runner for its
    /// whole life).
    fn boot(&mut self, n: i64) {
        assert!((1..=4).contains(&n), "B task count out of range");
        self.gp.reset_scenario();
        self.gp.boot_gp(NUM_CPUS);
        for (c, r) in self.rdp.iter_mut().enumerate() {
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
        task::boot_task_pool(n as usize);
    }

    /// The per-op roster record (the C dump_tasks): roster order,
    /// id, nesting, the union's .s word (0x%08x) and its four u8
    /// views, and the acting-task flag.
    fn dump_tasks(&mut self) {
        for i in 0..task::nr_tasks() {
            let t = task::task_mut(i);
            let word = t.special_s();
            let bits = t.special_bits();
            self.out.push_str(&format!(
                "R {} {} 0x{:08x} {} {} {} {} {}\n",
                i,
                t.rcu_read_lock_nesting,
                word,
                bits.blocked,
                bits.need_qs,
                bits.exp_hint,
                bits.need_mb,
                if task::cur_id() == i { 1 } else { 0 },
            ));
        }
    }

    /// The GP-machine state record — byte-identical field order to
    /// oracle_main.c's dump_machine (the tests/oracle_dump.rs
    /// mirror; the task grammar's rest witness — reader ops never
    /// move these fields, design prediction P5).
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
            n.gp_tasks as i32,
            st.gp_flags,
            st.gp_state,
            st.gp_seq_polled,
            st.expedited_sequence,
            st.gp_wake_seq,
        ));
        for (i, r) in self.rdp.iter().enumerate() {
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
            // The task grammar fires NO warn site (the reader
            // pair's warns are compile-out); the GP sites live on
            // the Machine (reset per boot).
            self.gp.warn_count,
            self.gp.si_pending as i32,
            self.rdp[0].blimit,
            self.rdp[0].n_cbs_invoked,
            self.rdp[0].qlen_last_fqs_check,
            self.rdp[0].ticks_this_gp,
        ));
    }

    /// The out-of-range checks mirror the C op guards (j/d/p test
    /// against the BOOT SIZE, not the pool).
    fn check_task(&self, id: i64, op: &str) -> usize {
        assert!(
            id >= 0 && (id as usize) < task::nr_tasks(),
            "{op} task out of range"
        );
        id as usize
    }

    fn run_op(&mut self, op: &str, toks: &[i64]) {
        let a = toks.first().copied().unwrap_or(0);
        let bb = toks.get(1).copied().unwrap_or(0);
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
                reader::rcu_preempt_depth_set(task::task_mut(id), bb as i32);
            }
            "p" => {
                let id = self.check_task(a, "p");
                task::task_mut(id).special_set(bb as u32);
            }
            other => panic!("corpus-task: unknown op {other}"),
        }
        self.dump_tasks();
        self.dump_machine();
        self.op_i += 1;
    }

    /// The C harness's exit-3 fail-loud machine checks (the
    /// tests/oracle_dump.rs mirror — the task grammar fires none;
    /// rcu_read_unlock_special is the rcu::reader panic sentinel
    /// instead of a counter).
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
        assert_eq!(s.boost, 0, "rcu_initiate_boost fired");
        assert_eq!(
            self.gp.state.gp_wake_seq, 0,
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

    let mut out = String::new();
    // The C statics' zero initial state (g_task_pool is bss; the
    // pool's pre-boot state is unreachable — the roster is empty
    // until the first `B` — and the task crate's statics already
    // carry Task::new() per slot with nr_tasks = 0).
    let mut runner = Runner {
        gp: Machine::new(),
        rdp: [
            RcuData::zeroed(),
            RcuData::zeroed(),
            RcuData::zeroed(),
            RcuData::zeroed(),
        ],
        ct: [0; NUM_CPUS],
        out: core::mem::take(&mut out),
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
                }
            } else if line.starts_with("# scenario") {
                panic!("corpus-task interpreter: non-task scenario marker");
            }
            continue;
        }
        let mut it = line.split_whitespace();
        let op = it.next().unwrap().to_string();
        let toks: Vec<i64> = it.map(|t| t.parse().unwrap()).collect();
        runner.run_op(&op, &toks);
    }
    runner.assert_seams_quiet();
    out = runner.out;
    std::fs::write(&dump_path, out).unwrap();
}
