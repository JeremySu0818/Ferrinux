// SPDX-License-Identifier: GPL-2.0-only
//! M-B.21c — the Rust mirror of the C oracle's corpus replay
//! (tools/oracle/rcu). Reads the generated concrete corpus (paths via
//! FERRINUX_RCU_CORPUS / FERRINUX_RCU_DUMP), drives the rust/kernel/rcu
//! mirror through the identical op sequence, and emits the identical
//! O/K dump grammar. run.sh diffs the two dumps (×8 repeats).
//!
//! The environment-model correspondences (the C harness's citations
//! in oracle_main.c): this_cpu_ptr ≡ the injected RcuData; the irq
//! state ≡ the per-op bool; the GP-poll state ≡ the A op's injected
//! GpPollState; the kick guard count ≡ the mirror's own evaluation of
//! the (identical) guard expression (the C's note_gp_changes stub
//! counts guard entries); the WARN count ≡ the per-site-ONCE U-op
//! model (consumed globally, reported per scenario — the C
//! WARN_ON_ONCE static lives across scenarios while its counter is
//! reset).

use core::ptr;
use rcu::*;

// The callback-identity model (the C dump's fnid column): same-binary
// function identity via address casts — the whole point of the check.
#[allow(clippy::fn_to_numeric_cast_any)]
fn fnid(f: Option<fn(*mut RcuHead)>) -> usize {
    f.map(|g| g as usize).unwrap_or(0)
}

fn cb_a(_h: *mut RcuHead) {}
fn cb_b(_h: *mut RcuHead) {}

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
        Box::as_ptr(&self.0[id]) as *mut RcuHead
    }
    /// The slot `k+1` whose address a tail slot could hold.
    fn next_slot(&self, k: usize) -> *mut *mut RcuHead {
        &raw const self.0[k].next as *mut *mut RcuHead
    }
}

struct Runner {
    rdp: RcuData,
    out: String,
    op_i: i64,
    kick: i64,
    warn_total: i64,
    /// Global per-site WARN_ON_ONCE flags (the C's static
    /// `__warned_once` lives across scenarios; g_warn_count resets
    /// per scenario). Sites: 0 = __call_rcu_common !func;
    /// 1 = disable !empty; 2 = disable n_cbs.
    warned_sites: u32,
}

impl Runner {
    fn new(out: &mut String) -> Self {
        Runner {
            rdp: RcuData::zeroed(),
            out: core::mem::take(out),
            op_i: 0,
            kick: 0,
            warn_total: 0,
            warned_sites: 0,
        }
    }

    fn fire_site(&mut self, site: u32) {
        let bit = 1u32 << site;
        if self.warned_sites & bit == 0 {
            self.warned_sites |= bit;
            self.warn_total += 1;
        }
    }

    fn bounds(&self, pool: &Pool, s: &SegCbList) -> [i64; 4] {
        let mut found = [-1i64; 4];
        for (f, t) in found.iter_mut().zip(s.tails.iter()) {
            if ptr::eq(*t, &raw const s.head) {
                *f = 0;
            }
        }
        let mut p = s.head;
        let mut k = 0;
        while !p.is_null() {
            // The pool id = address match (Box storage).
            let id = pool
                .0
                .iter()
                .position(|b| ptr::eq(Box::as_ptr(b), p))
                .expect("foreign head in the chain");
            let slot = pool.next_slot(id);
            for (f, t) in found.iter_mut().zip(s.tails.iter()) {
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
        let s = &self.rdp.cblist;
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
            self.kick,
            self.warn_total,
        ));
        self.out.push('K');
        let mut p = s.head;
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
                let fnid = if fnid(f) == fnid(Some(cb_a)) {
                    0
                } else if fnid(f) == fnid(Some(cb_b)) {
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

    fn run_op(&mut self, pool: &mut Pool, op: &str, toks: &[i64]) {
        let a = toks.first().copied().unwrap_or(0);
        let b = toks.get(1).copied().unwrap_or(0);
        let mut ret: i64 = -1;
        match op {
            "W" => self.rdp.qlen_last_fqs_check = a,
            "N" => self.rdp.cblist.init(),
            "X" => {
                // rcu_segcblist.c:257-263 WARN_ON_ONCE(!empty) +
                // WARN_ON_ONCE(n_cbs) — evaluated PRE-disable (the
                // diagnostics fire, the flag clear proceeds).
                if !self.rdp.cblist.is_empty() {
                    self.fire_site(1);
                }
                if self.rdp.cblist.n_cbs() != 0 {
                    self.fire_site(2);
                }
                self.rdp.cblist.disable();
            }
            "E" | "I" => {
                let irqs = op == "I";
                let f = if a & 1 == 1 { cb_b } else { cb_a };
                unsafe {
                    call_rcu(&mut self.rdp, pool.ptr(a as usize), Some(f), irqs);
                }
                // The C's note_gp_changes stub fires exactly on the
                // guard entry (post the irq/offline gates).
                if !irqs
                    && self.rdp.cblist.n_cbs()
                        > self.rdp.qlen_last_fqs_check
                            + DEFAULT_RCU_QHIMARK
                {
                    self.kick += 1;
                }
            }
            "U" => {
                unsafe {
                    call_rcu(
                        &mut self.rdp,
                        pool.ptr(a as usize),
                        None,
                        false,
                    );
                }
                // tree.c:3163 WARN_ON_ONCE(!func).
                self.fire_site(0);
            }
            "T" => {
                ret = unsafe {
                    self.rdp.cblist.entrain(pool.ptr(a as usize))
                } as i64;
            }
            "A" => {
                let gp = GpPollState {
                    root_gp_seq: a as u64,
                    expedited_sequence: b as u64,
                };
                self.rdp.cblist.advance(&gp);
            }
            "C" => {
                let gs = RcuGpSeq {
                    norm: a as u64,
                    exp: if toks.len() >= 2 {
                        b as u64
                    } else {
                        RCU_GET_STATE_NOT_TRACKED
                    },
                };
                ret = self.rdp.cblist.accelerate(&gs) as i64;
            }
            "M" => {
                let mut t = SegCbList::zeroed();
                t.init();
                t.merge(&mut self.rdp.cblist);
                self.rdp.cblist.merge(&mut t);
            }
            other => panic!("unknown op {other}"),
        }
        self.dump_state(pool, op, ret);
        self.op_i += 1;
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
            eprintln!("FERRINUX_RCU_CORPUS unset — skipping (run via \
                       tools/oracle/rcu/run.sh)");
            return;
        }
    };
    let dump_path = std::env::var("FERRINUX_RCU_DUMP")
        .expect("FERRINUX_RCU_DUMP");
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
            if line.starts_with("# scenario") {
                runner.rdp = RcuData::zeroed();
                pool.reset();
                runner.warn_total = 0;
                runner.kick = 0;
            }
            runner.op_i = 0;
            continue;
        }
        let mut it = line.split_whitespace();
        let op = it.next().unwrap().to_string();
        let toks: Vec<i64> = it.map(|t| t.parse().unwrap()).collect();
        runner.run_op(&mut pool, &op, &toks);
    }
    runner.finish(&mut out);
    std::fs::write(&dump_path, out).unwrap();
}
