// SPDX-License-Identifier: GPL-2.0-only
//! M-B.21d — the Rust mirror of the C oracle's corpus replay
//! (tools/oracle/xarray). Reads the generated concrete corpus (paths
//! via FERRINUX_XARRAY_CORPUS / FERRINUX_XARRAY_DUMP), drives the
//! rust/lib/xarray mirror through the identical op sequence, and emits
//! the identical dump grammar (oracle_main.c's emitter is the shared
//! contract: O line + DFS node lines + K line + E line). run.sh diffs
//! the two dumps (×8 repeats).
//!
//! The environment-model correspondences (the C harness's citations):
//! the static node pool ≡ g_xa_pool (XaNodeCache, ids stable); the
//! this_cpu rcu_data ≡ the XA_RCU_DATA global (rcu crate's RcuData —
//! the shared 21c model); the scripted GP clock ≡ the harness's
//! g_gp_seq (xa_gp_step is the C gp_step's mirror). The C harness's
//! WARN counter has no reachable site in this op grammar (no advanced
//! entries are ever stored) — the Rust side carries the constant 0
//! and any C-side warn fires show up as a diff.

use std::sync::atomic::Ordering;
use xarray::*;

/// The pool identity of an entry (node entry addr|2) OR a plain node
/// pointer (the parent field) — the C node_id's contract.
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
    xa: XArray,
    gp_seq: u64,
    out: String,
    op_i: i64,
}

impl Runner {
    /// The DFS pre-order node dump (the C dump_node): the T line
    /// (id shift count nr_values offset <parent-tok> <tag0> <tag1>
    /// <tag2> + 64 slot tokens), then children in slot order.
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
            n.tags[0][0],
            n.tags[1][0],
            n.tags[2][0]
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

    /// The C dump_state emitter (the shared grammar, byte-identical).
    fn dump_state(&mut self, op: &str, ret: u64, ret_entry: bool) {
        let head = self.xa.xa_head.load(Ordering::Relaxed);
        self.out
            .push_str(&format!("O {} {} ret", self.op_i, op));
        if ret_entry {
            self.out.push(' ');
            self.out.push_str(&entry_tok(ret));
        } else {
            self.out.push_str(&format!(" {ret:x}"));
        }
        self.out.push_str(" head");
        self.out.push(' ');
        self.out.push_str(&entry_tok(head));
        let cache = node_cache();
        let cblen;
        let (gp1, gp2);
        {
            let rdp = rcu_data_this_cpu();
            cblen = rdp.cblist.n_cbs();
            gp1 = rdp.cblist.gp_seq[1].norm;
            gp2 = rdp.cblist.gp_seq[2].norm;
        }
        self.out.push_str(&format!(
            " flags {:x} c {} {} {} {} {} r {} {:x} {:x} {:x} w {}\n",
            self.xa.xa_flags.load(Ordering::Relaxed),
            cache.n_alloc,
            cache.n_free,
            cache.n_fail,
            cache.fail_next,
            cache.free_count(),
            cblen,
            self.gp_seq,
            gp1,
            gp2,
            0, // the C g_warn_count — no reachable WARN site in this grammar
        ));
        if xa_is_node(head) {
            unsafe { self.dump_node(xa_to_node(head)) };
        }
        // The K line: the pending-callback chain as node ids (the C
        // container_of via offsetof(struct xa_node, rcu_head)).
        self.out.push_str(" K");
        let mut p = rcu_data_this_cpu().cblist.head;
        if p.is_null() {
            self.out.push_str(" -");
        } else {
            while !p.is_null() {
                let addr = p as u64 - XA_NODE_RCU_HEAD_OFFSET as u64;
                let id = node_cache()
                    .id_of(addr)
                    .expect("foreign rcu_head in the chain");
                self.out.push_str(&format!(" {id}"));
                p = unsafe { (*p).next };
            }
        }
        self.out.push('\n');
        self.out.push_str(" E\n");
    }

    fn run_op(&mut self, op: &str, toks: &[i64]) {
        let a = toks.first().copied().unwrap_or(0) as u64;
        let b = toks.get(1).copied().unwrap_or(0);
        let c = toks.get(2).copied().unwrap_or(0) as u64;
        let mut ret: u64 = (-1i64) as u64;
        let mut ret_entry = false;
        match op {
            "N" => {
                xa_env_reset(a as usize);
                self.xa = XArray::new();
                self.gp_seq = 0;
            }
            "X" => self
                .xa
                .xa_flags
                .store(a as u32, Ordering::Relaxed),
            "S" => {
                let entry = if b == -1 { 0 } else { xa_mk_value(b as u64) };
                ret = unsafe { xa_store(&self.xa, a, entry, GFP_KERNEL) };
                ret_entry = true;
            }
            "R" => {
                ret = unsafe { xa_erase(&self.xa, a) };
                ret_entry = true;
            }
            "L" => {
                ret = unsafe { xa_load(&self.xa, a) };
                ret_entry = true;
            }
            "O" => {
                let mut xas = XaState::new_order(&self.xa, a, b as u32);
                ret = unsafe { xas.store(xa_mk_value(c)) };
                ret_entry = true;
            }
            "C" => {
                let mut xas = XaState::new(&self.xa, a);
                xas.xa_sibs = b as u8;
                unsafe { xas.create_range() };
                ret = xas.error() as u64;
            }
            "F" => node_cache().fail_next = a as i32,
            "G" => ret = unsafe { xa_gp_step(&mut self.gp_seq) },
            "I" => {
                let entry = if b == -1 { 0 } else { xa_mk_value(b as u64) };
                // The C ret is the sign-extended int (the %llx /
                // {:x} identity).
                ret = unsafe { xa_insert(&self.xa, a, entry, GFP_KERNEL) }
                    as i64 as u64;
            }
            "M" => {
                let old = if b == -1 { 0 } else { xa_mk_value(b as u64) };
                let entry = if toks.get(2).copied().unwrap_or(0) == -1 {
                    0
                } else {
                    xa_mk_value(c)
                };
                ret = unsafe {
                    xa_cmpxchg(&self.xa, a, old, entry, GFP_KERNEL)
                };
                ret_entry = true;
            }
            other => panic!("unknown op {other}"),
        }
        self.dump_state(op, ret, ret_entry);
        self.op_i += 1;
    }
}

#[test]
fn scenario_corpus_differential_dump() {
    let corpus_path = match std::env::var("FERRINUX_XARRAY_CORPUS") {
        Ok(p) => p,
        Err(_) => {
            eprintln!("FERRINUX_XARRAY_CORPUS unset — skipping (run via \
                       tools/oracle/xarray/run.sh)");
            return;
        }
    };
    let dump_path = std::env::var("FERRINUX_XARRAY_DUMP")
        .expect("FERRINUX_XARRAY_DUMP");
    let corpus = std::fs::read_to_string(&corpus_path).unwrap();

    let mut out = String::new();
    let mut runner = Runner {
        xa: XArray::new(),
        gp_seq: 0,
        out: std::mem::take(&mut out),
        op_i: 0,
    };
    for line in corpus.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            // The C main: comment lines print verbatim, op_i resets;
            // NO implicit env reset (the explicit N op is the reset).
            runner.out.push_str(line);
            runner.out.push('\n');
            runner.op_i = 0;
            continue;
        }
        let mut it = line.split_whitespace();
        let op = it.next().unwrap().to_string();
        let toks: Vec<i64> = it.map(|t| t.parse().unwrap()).collect();
        runner.run_op(&op, &toks);
    }
    out = runner.out;
    std::fs::write(&dump_path, out).unwrap();
}
