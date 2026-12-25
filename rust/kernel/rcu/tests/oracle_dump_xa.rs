// SPDX-License-Identifier: GPL-2.0-only
//! M-B.30 (G-4d(i)) — the Rust mirror of the C oracle's corpus-xa
//! replay (tools/oracle/rcu): the xarray-under-test drives the
//! grace-period machine END-TO-END (node frees are REAL call_rcu
//! enqueues; the G/Q/C/F/R/S/W verbs run the frozen machine legs over
//! them; the node cache LIFO and the xa_node-embedded heads are the
//! observation surface). Reads the generated corpus (paths via
//! FERRINUX_RCU_CORPUS / FERRINUX_RCU_DUMP), drives the xarray crate
//! globals (the C harness's g_xa/g_xa_pool/rcu_data/g_rcu_cpus/
//! rcu_state) through the identical op sequence, and emits the
//! identical O/T/K/E + P dump grammar (oracle_main.c's
//! xa_dump_state/dump_machine are the shared contract). run.sh diffs
//! the dumps (x8 repeats).
//!
//! Grammar (corpus-xa only): lowercase = xarray ops (B x s r l i m c
//! o f), uppercase = machine verbs (G Q C F R S W). The C harness's
//! active-object swap needs no copy model here (cpu 0's global slot
//! IS the acting object and canonical storage at once; the other
//! slots are the Q/S/F witnesses) — the same single-storage argument
//! as tests/oracle_dump.rs.
//!
//! The C harness's fail-loud seam checks (exit 3) mirror as
//! assert_seams_quiet at the end of every replay.

use core::sync::atomic::Ordering;
use rcu::gp;
use rcu::*;
use xarray::*;

const NUM_CPUS: usize = RCU_MODEL_CPUS; // the C harness geometry

/// The pool identity of an entry (node entry addr|2) OR a plain node
/// pointer (the parent field) — the C node_id's contract (the
/// xarray oracle_dump's mirror).
fn node_id(e: u64) -> Option<usize> {
    let p = if xa_is_node(e) { xa_to_node(e) } else { e };
    node_cache().id_of(p)
}

/// The shared entry-token encoding (oracle_main.c entry_tok):
/// "." null | "V<v>" value | "Z" zero | "R" retry | "S<off>" sibling |
/// "N<id>" node | "I<v>" other internal | "0x.." raw pointer.
fn entry_tok(e: u64) -> String {
    if e == 0 {
        ".".to_string()
    } else if xa_is_value(e) {
        format!("V{}", xa_to_value(e))
    } else if xa_is_zero(e) {
        "Z".to_string()
    } else if xa_is_retry(e) {
        "R".to_string()
    } else if xa_is_sibling(e) {
        format!("S{}", xa_to_sibling(e))
    } else if let Some(id) = node_id(e) {
        format!("N{id}")
    } else if xa_is_internal(e) {
        format!("I{}", xa_to_internal(e))
    } else {
        format!("0x{e:x}")
    }
}

struct Runner {
    /// The xarray-under-test (the C's `static struct xarray g_xa` —
    /// persists across scenarios until the `B` boot zeroes it).
    xa: XArray,
    /// context_tracking rcu-watching counters (the C's
    /// g_ct_watching static: ZERO before the first boot, 1 per boot
    /// — the D op is not in this grammar).
    ct: [i32; NUM_CPUS],
    /// fqs_loop's loop-local first_gp_fqs (the C's g_first_fqs
    /// static: false until the first successful gp_init).
    first_fqs: bool,
    out: String,
    op_i: i64,
    /// The enqueue-slice WARN_ON_ONCE sites' total (the C's
    /// __warned_once-driven half of g_warn_count — unreachable in
    /// this grammar, kept for the warn-lifecycle mirror; the GP
    /// sites live on the Machine).
    warn_total: i64,
}

impl Runner {
    /// The corpus-xa boot (op `B <cap>`, oracle_main.c's
    /// reset_scenario_xa): the GP boot model (reset_scenario_gp —
    /// Machine::reset_scenario + boot_gp + the tree.c:4343-4349 +
    /// 3195-3198 rdp fields) + the node-cache rebuild(cap) + a
    /// zeroed xarray. cblist.init runs IN PLACE on the final
    /// placement (the self-aliasing tails).
    fn boot(&mut self, cap: usize) {
        {
            let mut m = gp_state();
            m.reset_scenario();
            m.boot_gp(NUM_CPUS);
        }
        {
            let mut cpus = rcu_data_cpus();
            for (c, r) in cpus.iter_mut().enumerate() {
                *r = RcuData::zeroed();
                r.mynode_is_root = true;
                r.grpmask = 1u64 << c;
                r.beenonline = true;
                r.cpu_no_qs_norm = true;
                r.core_needs_qs = false;
                r.iw_gp_seq = r.gp_seq.wrapping_sub(1);
                r.blimit = DEFAULT_RCU_BLIMIT; /* tree.c:4327 */
                r.cblist.init();
            }
        }
        // SAFETY: serialized fresh scenario with no surviving node users.
        unsafe { node_cache().rebuild(cap) };
        self.xa = XArray::new();
        self.ct = [1; NUM_CPUS];
        self.first_fqs = true;
        self.warn_total = 0; // the C's g_warn_count in zero_machines
    }

    /// The DFS pre-order node dump (the C dump_node).
    unsafe fn dump_node(&mut self, node: u64) {
        let n = &*(node as *const XaNode);
        let id = node_id(node).expect("foreign node in the tree");
        self.out.push_str(&format!(
            " T {} {} {} {} {}",
            id, n.shift, n.count, n.nr_values, n.offset
        ));
        self.out.push(' ');
        let parent = n.parent.load(Ordering::Relaxed);
        self.out.push_str(&entry_tok(parent));
        self.out.push_str(&format!(
            " {:x} {:x} {:x}",
            n.tags[0][0], n.tags[1][0], n.tags[2][0]
        ));
        for i in 0..XA_CHUNK_SIZE {
            let e = xa_entry_at(node, i);
            self.out.push(' ');
            self.out.push_str(&entry_tok(e));
        }
        self.out.push('\n');
        for i in 0..XA_CHUNK_SIZE {
            let e = xa_entry_at(node, i);
            if xa_is_node(e) {
                self.dump_node(xa_to_node(e));
            }
        }
    }

    /// The corpus-xa per-op record (the C xa_dump_state): the O line
    /// (the xarray-harness shape + the sw raise bit + the rcu_state
    /// AND root-rnp gp_seq pair — the retired collapse made
    /// observable), T lines, the K chain (xa_node heads as n<id>),
    /// E. No V record: the only callbacks in this grammar are the
    /// frozen radix_tree_node_rcu_free, whose invocations the V trace
    /// cannot classify (observation moves to the cache counters, the
    /// id-reuse in T lines and the P n_cbs_invoked column).
    fn dump_state(&mut self, op: &str, ret: u64, ret_entry: bool) {
        let head = self.xa.xa_head.load(Ordering::Relaxed);
        self.out.push_str(&format!("O {} {} ret", self.op_i, op));
        if ret_entry {
            self.out.push(' ');
            self.out.push_str(&entry_tok(ret));
        } else {
            self.out.push_str(&format!(" {ret:x}"));
        }
        self.out.push_str(" head");
        self.out.push(' ');
        self.out.push_str(&entry_tok(head));
        let flags = self.xa.xa_flags.load(Ordering::Relaxed);
        let c_alloc;
        let c_free;
        let c_fail;
        let c_next;
        let c_nfree;
        {
            let cache = node_cache();
            c_alloc = cache.n_alloc;
            c_free = cache.n_free;
            c_fail = cache.n_fail;
            c_next = cache.fail_next;
            c_nfree = cache.free_count();
        }
        let cblen;
        let (gp1, gp2);
        {
            let rdp = rcu_data_this_cpu();
            cblen = rdp.cblist.n_cbs();
            gp1 = rdp.cblist.gp_seq[1].norm;
            gp2 = rdp.cblist.gp_seq[2].norm;
        }
        let gp = gp_state();
        let sw = gp.si_pending as i32;
        let gp_seq = gp.state.gp_seq;
        let rnp_seq = gp.node.gp_seq;
        let warn = self.warn_total + gp.warn_count;
        drop(gp);
        self.out.push_str(&format!(
            " flags {:x} c {} {} {} {} {} r {} {:x} {:x} w {} sw {} gp {} {}\n",
            flags,
            c_alloc,
            c_free,
            c_fail,
            c_next,
            c_nfree,
            cblen,
            gp1,
            gp2,
            warn,
            sw,
            gp_seq,
            rnp_seq,
        ));
        if xa_is_node(head) {
            unsafe { self.dump_node(xa_to_node(head)) };
        }
        // The K line (the C's head_identity walk): an xa_node-
        // embedded head prints n<id>; callback-pool heads (the plain
        // id form) cannot exist in this grammar (no E/I/U/T).
        self.out.push_str(" K");
        let mut p = rcu_data_this_cpu().cblist.head();
        if p.is_null() {
            self.out.push_str(" -");
        } else {
            while !p.is_null() {
                let addr = p as u64 - XA_NODE_RCU_HEAD_OFFSET as u64;
                let id = node_cache()
                    .id_of(addr)
                    .expect("foreign rcu_head in the chain");
                self.out.push_str(&format!(" n{id}"));
                p = unsafe { (*p).next };
            }
        }
        self.out.push('\n');
        self.out.push_str(" E\n");
    }

    /// The GP-machine state record — byte-identical field order to
    /// oracle_main.c's dump_machine (the tests/oracle_dump.rs mirror,
    /// cpu 0 read from the shared xarray-crate slot).
    fn dump_machine(&mut self) {
        let gp = gp_state();
        let cpus = rcu_data_cpus();
        let st = &gp.state;
        let n = &gp.node;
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
        for (i, r) in cpus.iter().enumerate() {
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
            gp.seams.poll_new,
            self.warn_total + gp.warn_count,
            // G-4b tail (cpu 0 — the acting/softirq cpu).
            gp.si_pending as i32,
            cpus[0].blimit,
            cpus[0].n_cbs_invoked,
            cpus[0].qlen_last_fqs_check,
            cpus[0].ticks_this_gp,
        ));
    }

    fn run_op(&mut self, op: &str, toks: &[i64]) {
        let a = toks.first().copied().unwrap_or(0);
        let bb = toks.get(1).copied().unwrap_or(0);
        let c = toks.get(2).copied().unwrap_or(0);
        let mut ret: u64 = (-1i64) as u64;
        let mut ret_entry = false;
        match op {
            // ---- xarray-under-test ops (lowercase) ----
            "B" => self.boot(a as usize),
            "x" => self.xa.xa_flags.store(a as u32, Ordering::Relaxed),
            "s" => {
                let entry = if bb == -1 { 0 } else { xa_mk_value(bb as u64) };
                ret = unsafe { xa_store(&self.xa, a as u64, entry, GFP_KERNEL) };
                ret_entry = true;
            }
            "r" => {
                ret = unsafe { xa_erase(&self.xa, a as u64) };
                ret_entry = true;
            }
            "l" => {
                ret = unsafe { xa_load(&self.xa, a as u64) };
                ret_entry = true;
            }
            "i" => {
                let entry = if bb == -1 { 0 } else { xa_mk_value(bb as u64) };
                ret = unsafe { xa_insert(&self.xa, a as u64, entry, GFP_KERNEL) } as i64 as u64;
            }
            "m" => {
                let old = if bb == -1 { 0 } else { xa_mk_value(bb as u64) };
                let entry = if c == -1 { 0 } else { xa_mk_value(c as u64) };
                ret = unsafe { xa_cmpxchg(&self.xa, a as u64, old, entry, GFP_KERNEL) };
                ret_entry = true;
            }
            "c" => {
                let mut xas = XaState::new(&self.xa, a as u64);
                xas.xa_sibs = bb as u8;
                unsafe { xas.create_range() };
                ret = xas.error() as i64 as u64;
            }
            "o" => {
                let mut xas = XaState::new_order(&self.xa, a as u64, bb as u32);
                ret = unsafe { xas.store(xa_mk_value(c as u64)) };
                ret_entry = true;
            }
            "f" => node_cache().fail_next = a as i32,
            // ---- machine verbs (uppercase, the tests/oracle_dump.rs
            // models over the xarray-crate globals) ----
            "W" => rcu_data_this_cpu().qlen_last_fqs_check = a,
            "G" => {
                ret = gp_state().gp_init(&mut rcu_data_this_cpu()) as u64;
                if ret != 0 {
                    self.first_fqs = true; /* fqs_loop entry */
                }
            }
            "Q" => {
                let cpu = a as usize;
                assert!(cpu < NUM_CPUS, "Q cpu out of range");
                let rdp = &mut rcu_data_cpus()[cpu];
                gp_state().rcu_qs(rdp);
                gp_state().check_quiescent_state(rdp);
            }
            "C" => {
                // the fqs-loop EXIT gate -> rcu_gp_cleanup (the C
                // harness's bare-C branch, active cpu 0).
                let mut gfp = gp_state().state.gp_flags;
                let machine = gp_state();
                let go = machine.gp_in_progress()
                    && machine.gp_fqs_check_wake(&mut gfp)
                    && machine.node.qsmask == 0
                    && !machine.preempt_blocked_readers_cgp();
                drop(machine);
                if go {
                    gp_state().gp_cleanup(&mut rcu_data_this_cpu());
                    ret = 1;
                } else {
                    ret = 0;
                }
            }
            "F" => {
                assert!(gp_state().gp_in_progress(), "F without a GP");
                gp_state().state.gp_state = gp::RCU_GP_DOING_FQS;
                gp_state().gp_fqs(self.first_fqs, &mut *rcu_data_cpus(), &self.ct);
                self.first_fqs = false;
            }
            "S" => {
                let cpu = a as usize;
                assert!(cpu < NUM_CPUS, "S cpu out of range");
                let user = bb != 0;
                let mut cpus = rcu_data_cpus();
                // The corpus-xa grammar never boots the task pool;
                // the C harness's constant zeroed current (its
                // flavor-hook nesting 0) — inert, M-B.32.
                gp_state().rcu_sched_clock_irq(&mut cpus[cpu], user, &mut *task::task_mut(0));
            }
            "R" => {
                // ONE RCU_SOFTIRQ dispatch + the frozen rcu_core on
                // cpu 0 (the acting/canonical global slot).
                gp_state().si_pending = false;
                gp_state().rcu_core(&mut rcu_data_this_cpu(), &mut *task::task_mut(0));
            }
            other => panic!("corpus-xa: unknown op {other}"),
        }
        self.dump_state(op, ret, ret_entry);
        self.dump_machine();
        self.op_i += 1;
    }

    /// The C harness's exit-3 fail-loud checks (run.sh inherits the
    /// nonzero exit) — the tests/oracle_dump.rs mirror.
    fn assert_seams_quiet(&self) {
        let gp = gp_state();
        let s = &gp.seams;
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
            gp.state.gp_wake_seq, 0,
            "gp_wake_seq moved (no kthread exists to wake)"
        );
    }
}

#[test]
fn scenario_corpus_xa_differential_dump() {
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
    // The C statics' zero initial state (g_xa/g_ct_watching/
    // g_first_fqs are process statics — the `B` boot is the only
    // reset in this grammar).
    let mut runner = Runner {
        xa: XArray::new(),
        ct: [0; NUM_CPUS],
        first_fqs: false,
        out: std::mem::take(&mut out),
        op_i: 0,
        warn_total: 0,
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
            // "# scenario-xa NAME" (one token). The marker only
            // ARMS the grammar — the boot is the `B` op (the pool cap
            // is per-scenario). A wrapped comment merely STARTING
            // "# scenario" echoes (the G-4b hardening).
            if let Some(rest) = line.strip_prefix("# scenario-xa ") {
                if rest.split_whitespace().count() == 1 {
                    runner.op_i = 0;
                }
            } else if line.starts_with("# scenario") {
                panic!("corpus-xa interpreter: legacy scenario marker");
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
