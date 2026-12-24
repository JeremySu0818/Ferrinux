// SPDX-License-Identifier: GPL-2.0-only
//! M-B.22e Rust side of the va-alloc differential: interprets the
//! SHARED op corpus (tools/oracle/va-alloc/gen_corpus.py) through the
//! `VmapAlloc` model (the frozen C choreography of vmalloc.c:947-2568
//! — the allocation path + the lazy/purge/decay slice) and emits the
//! canonical per-op state dump the C oracle
//! (tools/oracle/va-alloc/oracle_main.c) must match byte-for-byte
//! (run.sh diffs them, x8 determinism on both sides).
//!
//! The op language, the lifecycle VALIDITY GUARDS (an op acts only
//! when the target object's container matches the precondition — the
//! skip decision is computed from the identical container walk on
//! both sides), the result formats and the dump line formats are the
//! shared contract (tools/oracle/va-alloc/README.md).

use rbtree::{RbTree, NODE_NONE};
use std::env;
use std::fs;
use vmalloc::va_heap;
use vmalloc::vmap_alloc::{VmapAlloc, GFP_KERNEL, GFP_NOWAIT, GFP_RECLAIM_MASK};

const CAP: usize = 64;
const NN: usize = 4;
const NC: usize = 4;
const START: u64 = 0x10000000;
const END: u64 = 0x20000000;
const LAST_SENTINEL: u64 = 1048575;
const CLEAR_SENTINEL: u64 = 1048574;

type M = VmapAlloc<CAP, NN, NC>;

// -- the container walks (the guards' and the dump's ground truth) --

/// Preorder (root, left, right) — the C dump's `tree_walk` order.
fn preorder(tree: &RbTree<CAP>, out: &mut Vec<u32>) {
    fn rec(tree: &RbTree<CAP>, n: u32, out: &mut Vec<u32>) {
        if n == NODE_NONE {
            return;
        }
        out.push(n);
        rec(tree, tree.child(n, true), out);
        rec(tree, tree.child(n, false), out);
    }
    rec(tree, tree.root(), out);
}

fn head_walk(m: &M, href: u32, out: &mut Vec<u32>) {
    va_heap::list_walk(&m.areas[..], &m.heads, href, &mut |id| out.push(id));
}

fn in_free_stack(m: &M, id: usize) -> bool {
    m.cache.free[..m.cache.free_len as usize].contains(&(id as u32))
}

/// The C `obj_state`: 6 UNALLOC, 7 SLOTTED, 0 FREE, 1 BUSY, 2 LAZY,
/// 3 PURGE, 4 POOL, 5 ORPHAN (the same walk ORDER — the first hit
/// wins where a hand leg may double-member).
fn obj_state(m: &M, id: i64) -> i32 {
    if id < 0 || id as usize >= m.cache.used as usize {
        return 6;
    }
    if in_free_stack(m, id as usize) {
        return 6;
    }
    for k in 0..NC {
        if m.ne_fit_preload[k] == Some(id as u32) {
            return 7;
        }
    }
    let mut v = Vec::new();
    m.walk_free_tree(&mut |id2| v.push(id2));
    if v.contains(&(id as u32)) {
        return 0;
    }
    for n in 0..m.nr_vmap_nodes as usize {
        let mut v = Vec::new();
        m.walk_busy_tree(n, &mut |id2| v.push(id2));
        if v.contains(&(id as u32)) {
            return 1;
        }
    }
    for n in 0..m.nr_vmap_nodes as usize {
        let mut v = Vec::new();
        m.walk_lazy_tree(n, &mut |id2| v.push(id2));
        if v.contains(&(id as u32)) {
            return 2;
        }
    }
    for n in 0..m.nr_vmap_nodes as usize {
        let mut v = Vec::new();
        m.walk_purge_list(n, &mut |id2| v.push(id2));
        if v.contains(&(id as u32)) {
            return 3;
        }
        for s in 0..vmalloc::MAX_VA_SIZE_PAGES {
            let mut v = Vec::new();
            m.walk_pool(n, s, &mut |id2| v.push(id2));
            if v.contains(&(id as u32)) {
                return 4;
            }
        }
    }
    5
}

// -- the dump (the C `dump_state` mirror, line-for-line) --

fn dump(m: &M, out: &mut String) {
    let mut mark = [0u8; CAP];
    let mut mnode = [-1i32; CAP];
    let mut mpool = [-1i32; CAP];

    // FT lines (free-tree preorder) + FL.
    let mut pre = Vec::new();
    preorder(&m.free_tree, &mut pre);
    for id in pre {
        mark[id as usize] = 1;
        let a = &m.areas[id as usize];
        out.push_str(&format!(
            "FT {} 0x{:x} 0x{:x} {}\n",
            id,
            a.va_start,
            a.va_end,
            m.get_subtree_max_size(id)
        ));
    }
    let mut v = Vec::new();
    head_walk(m, M::free_head(), &mut v);
    out.push_str("FL");
    for id in v {
        out.push_str(&format!(" {id}"));
    }
    out.push('\n');

    // Per node: BT preorder, LB, (lazy mark), LT, PL.
    for n in 0..m.nr_vmap_nodes as usize {
        let mut pre = Vec::new();
        preorder(&m.busy[n], &mut pre);
        for id in pre {
            mark[id as usize] = 2;
            mnode[id as usize] = n as i32;
            mpool[id as usize] = -1;
            let a = &m.areas[id as usize];
            out.push_str(&format!(
                "BT {} {} 0x{:x} 0x{:x}\n",
                id, n, a.va_start, a.va_end
            ));
        }
        let mut v = Vec::new();
        head_walk(m, M::busy_head(n), &mut v);
        out.push_str("LB");
        for id in v {
            out.push_str(&format!(" {id}"));
        }
        out.push('\n');
        let mut lt = Vec::new();
        preorder(&m.lazy[n], &mut lt);
        for id in lt {
            mark[id as usize] = 3;
            mnode[id as usize] = n as i32;
        }
        let mut v = Vec::new();
        head_walk(m, M::lazy_head(n), &mut v);
        out.push_str("LT");
        for id in v {
            out.push_str(&format!(" {id}"));
        }
        out.push('\n');
        let mut v = Vec::new();
        head_walk(m, M::purge_head(n), &mut v);
        for id in &v {
            mark[*id as usize] = 4;
            mnode[*id as usize] = n as i32;
        }
        out.push_str("PL");
        for id in v {
            out.push_str(&format!(" {id}"));
        }
        out.push('\n');
    }

    // The pools: mark + LP lines (non-empty by len OR walk).
    for n in 0..m.nr_vmap_nodes as usize {
        for s in 0..vmalloc::MAX_VA_SIZE_PAGES {
            let mut v = Vec::new();
            head_walk(m, M::pool_head(n, s), &mut v);
            for id in &v {
                mark[*id as usize] = 5;
                mnode[*id as usize] = n as i32;
                mpool[*id as usize] = s as i32;
            }
            let len = m.pool_len[n][s];
            if len > 0 || !v.is_empty() {
                out.push_str(&format!("LP {n} {s} {len}"));
                for id in v {
                    out.push_str(&format!(" {id}"));
                }
                out.push('\n');
            }
        }
    }

    // V lines: allocated (not in the free stack) ids ascending.
    for id in 0..CAP {
        if id >= m.cache.used as usize || in_free_stack(m, id) {
            continue;
        }
        let a = &m.areas[id];
        let st = match mark[id] {
            1 => "FREE".to_string(),
            2 => format!("BUSY{}", mnode[id]),
            3 => format!("LAZY{}", mnode[id]),
            4 => format!("PURGE{}", mnode[id]),
            5 => format!("POOL{}.{}", mnode[id], mpool[id]),
            _ => "ORPHAN".to_string(),
        };
        out.push_str(&format!(
            "V {id} {st} 0x{:x} 0x{:x} 0x{:x}\n",
            a.va_start, a.va_end, a.flags
        ));
    }

    // CS/CA/NE/GN/ON/WM/SC/NP/SK.
    out.push_str(&format!("CS {}", m.cache.free_len));
    for k in 0..m.cache.free_len as usize {
        out.push_str(&format!(" {}", m.cache.free[k]));
    }
    out.push('\n');
    out.push_str(&format!(
        "CA {} {} {} {} {} {}\n",
        m.cache.used,
        m.cache.free_len,
        m.cache.n_alloc,
        m.cache.n_free,
        m.cache.n_fail,
        m.cache.fail_knob
    ));
    out.push_str("NE");
    for k in 0..NC {
        match m.ne_fit_preload[k] {
            Some(id) => out.push_str(&format!(" {id}")),
            None => out.push_str(" -1"),
        }
    }
    out.push('\n');
    out.push_str(&format!(
        "GN {} {} {} {}\n",
        m.vmap_lazy_nr,
        m.nr_vmap_nodes,
        m.vmap_zone_size,
        if m.vmap_initialized { 1 } else { 0 }
    ));
    out.push_str(&format!("ON {}\n", m.online_mask));
    out.push_str(&format!(
        "WM {} {} {} {} {} {} 0\n",
        m.warn_overlap,
        m.warn_unlink_empty,
        // The C warn_once sites: the counter is keyed on the FIRST
        // fire per reset (the kernel's once-suppression), not the
        // total occurrences.
        if m.warn_encode.fired { 1 } else { 0 },
        if m.warn_decode.fired { 1 } else { 0 },
        if m.warn_pool_sanity.fired { 1 } else { 0 },
        if m.warn_lazy_busy.fired { 1 } else { 0 }
    ));
    out.push_str(&format!(
        "SC {} {} {} {} {} {} {} {}\n",
        m.reclaim_seam_count,
        m.notifier_count,
        m.notifier_freed,
        m.cond_resched_count,
        m.pr_warn_count,
        m.tlb_flush_count,
        if m.drain_pending { 1 } else { 0 },
        m.drain_schedule_count
    ));
    out.push_str("NP");
    for n in 0..m.nr_vmap_nodes as usize {
        out.push_str(&format!(" {}", m.nr_purged[n]));
    }
    out.push_str("\nSK");
    for n in 0..m.nr_vmap_nodes as usize {
        out.push_str(&format!(" {}", if m.skip_populate[n] { 1 } else { 0 }));
    }
    out.push('\n');
}

/// strtoull base-0 (the C corpus parse).
fn parse_u64(s: &str) -> u64 {
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).unwrap_or(u64::MAX)
    } else {
        s.parse::<u64>().unwrap_or(0)
    }
}

fn id_of(v: u64) -> i64 {
    // The C `(int)v[...]` wrap on the explicit-id ops.
    ((v & 0xFFFF_FFFF) as i32) as i64
}

struct Runner {
    m: M,
    last: i64,
}

impl Runner {
    fn new() -> Self {
        Self {
            m: M::new(START, END),
            last: -1,
        }
    }

    fn run_op(&mut self, op: char, v: &[u64; 8], out: &mut String) {
        let mut res = String::new();
        macro_rules! ok {
            () => {
                res.push_str("= ok\n")
            };
        }
        macro_rules! skip {
            () => {
                res.push_str("= skip\n")
            };
        }
        macro_rules! dash {
            () => {
                res.push_str("= -\n")
            };
        }
        let m = &mut self.m;
        let last = &mut self.last;
        match op {
            'I' => {
                m.vmap_initialized = v[0] != 0;
                ok!();
            }
            'L' => {
                assert!(v[0] >= 1 && v[0] <= NN as u64, "the node clamp");
                m.set_node_layer(v[0] as u32, v[1]);
                ok!();
            }
            'O' => {
                m.online_mask = v[0];
                ok!();
            }
            'S' => {
                // cache_alloc (the knob leg) + reset_area (zalloc+
                // memset+stores) + insert_vmap_area_augment.
                match m.alloc_va(v[0], v[1]) {
                    None => res.push_str("= ERR 12\n"),
                    Some(id) => {
                        va_heap::insert_vmap_area_augment(
                            &mut m.heap_free(),
                            id,
                            NODE_NONE,
                            M::free_head(),
                        );
                        *last = id as i64;
                        res.push_str(&format!("= {id}\n"));
                    }
                }
            }
            'A' => {
                match m.alloc_vmap_area(v[0] as usize, v[1], v[2], v[3], v[4], v[5] as u32, v[6]) {
                    Ok(id) => {
                        *last = id as i64;
                        res.push_str(&format!("= OK {id}\n"));
                    }
                    Err(e) => res.push_str(&format!("= ERR {e}\n")),
                }
            }
            'W' | 'w' => {
                let id = if op == 'w' { *last } else { id_of(v[0]) };
                if id < 0 {
                    dash!();
                } else if obj_state(m, id) != 1 {
                    skip!();
                } else {
                    m.free_vmap_area(id as u32);
                    ok!();
                }
            }
            'Z' | 'z' => {
                let id = if op == 'z' { *last } else { id_of(v[0]) };
                if id < 0 {
                    dash!();
                } else if obj_state(m, id) != 5 || m.areas[id as usize].list_next != id as u32 {
                    skip!();
                } else {
                    m.free_vmap_area_noflush(id as u32);
                    ok!();
                }
            }
            'u' => {
                let id = *last;
                if id < 0 {
                    dash!();
                } else if obj_state(m, id) != 1 {
                    skip!();
                } else {
                    match m.find_unlink_vmap_area(m.areas[id as usize].va_start) {
                        Some(hit) => {
                            *last = hit as i64;
                            ok!();
                        }
                        None => dash!(),
                    }
                }
            }
            'C' => match m.alloc_raw() {
                None => res.push_str("= ERR 12\n"),
                Some(id) => {
                    // memset + INIT_LIST_HEAD(&va->list): the reset
                    // (the C arena zero) + the self-link pair so both
                    // sides' list-empty views agree.
                    va_heap::reset_area(&mut m.areas[..], &mut m.store, id, 0, 0);
                    m.areas[id as usize].list_next = id;
                    m.areas[id as usize].list_prev = id;
                    *last = id as i64;
                    res.push_str(&format!("= {id}\n"));
                }
            },
            'U' => match m.find_unlink_vmap_area(v[0]) {
                Some(id) => res.push_str(&format!("= {id}\n")),
                None => dash!(),
            },
            'F' => match m.find_vmap_area(v[0]) {
                Some(id) => res.push_str(&format!("= {id}\n")),
                None => dash!(),
            },
            'T' => match m.__alloc_vmap_area(v[0] as usize, v[1], v[2], v[3], v[4]) {
                Ok(addr) => res.push_str(&format!("= OK 0x{addr:x}\n")),
                Err(e) => res.push_str(&format!("= ERR {e}\n")),
            },
            'E' => {
                let r = m.__purge_vmap_area_lazy(u64::MAX, 0, v[0] != 0);
                res.push_str(&format!("= {}\n", if r { 1 } else { 0 }));
            }
            'D' => {
                m.drain_pending = false;
                m.drain_vmap_area_work();
                ok!();
            }
            'M' => {
                m.decay_va_pool_node(v[0] as usize, v[1] != 0);
                ok!();
            }
            'X' => {
                m.purge_vmap_node(v[0] as usize);
                ok!();
            }
            'Y' => {
                m.preload_this_cpu_lock(v[0] as usize, GFP_KERNEL);
                ok!();
            }
            'B' => {
                let id = if v[1] == LAST_SENTINEL {
                    *last
                } else {
                    id_of(v[1])
                };
                if id < 0 {
                    dash!();
                } else if obj_state(m, id) != 5 {
                    skip!();
                } else {
                    let r = m.node_pool_add_va(v[0] as usize, id as u32);
                    res.push_str(&format!("= {}\n", if r { 1 } else { 0 }));
                }
            }
            'H' => match m.node_pool_del_va(v[0] as usize, v[1], v[2], v[3], v[4]) {
                Some(id) => {
                    *last = id as i64;
                    res.push_str(&format!("= {id}\n"));
                }
                None => dash!(),
            },
            'R' => {
                // oracle_init(): a fully fresh model (new() defaults
                // match: NN nodes, VMAP_ZONE_SIZE, online 0xff,
                // uninit, zeroed counters) + last = -1.
                *m = M::new(START, END);
                *last = -1;
                ok!();
            }
            'K' => {
                m.cache.fail_knob = v[0] as u32;
                ok!();
            }
            'J' => {
                if v[1] == CLEAR_SENTINEL {
                    m.ne_fit_preload[v[0] as usize] = None;
                    ok!();
                } else {
                    let id = if v[1] == LAST_SENTINEL {
                        *last
                    } else {
                        id_of(v[1])
                    };
                    if id < 0 || obj_state(m, id) != 5 {
                        skip!();
                    } else {
                        m.ne_fit_preload[v[0] as usize] = Some(id as u32);
                        ok!();
                    }
                }
            }
            'P' => {
                m.notifier_freed = v[0] as i64;
                ok!();
            }
            'G' => res.push_str(&format!("= {}\n", m.encode_vn_id(v[0] as u32))),
            'N' => res.push_str(&format!("= {}\n", m.decode_vn_id(v[0] as u32))),
            other => panic!("unknown op {other}"),
        }
        out.push_str(&res);
    }
}

#[test]
fn va_alloc_corpus_differential() {
    let corpus = match env::var("FERRINUX_VA2_CORPUS") {
        Ok(p) => p,
        Err(_) => {
            eprintln!("SKIP: FERRINUX_VA2_CORPUS unset (run tools/oracle/va-alloc/run.sh)");
            return;
        }
    };
    let dump_path = env::var("FERRINUX_VA2_DUMP").expect("FERRINUX_VA2_DUMP");
    let text = fs::read_to_string(&corpus).expect("corpus");

    let mut out = String::new();
    out.push_str(&format!("HDR {CAP} 0x{START:x} 0x{END:x}\n"));
    out.push_str(&format!(
        "GFP {GFP_KERNEL} {GFP_NOWAIT} {GFP_RECLAIM_MASK}\n"
    ));

    let mut r = Runner::new();
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        out.push_str(&format!("# {line}\n"));
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.is_empty() {
            continue;
        }
        let mut v = [0u64; 8];
        for (i, t) in toks[1..].iter().enumerate().take(8) {
            v[i] = parse_u64(t);
        }
        r.run_op(toks[0].as_bytes()[0] as char, &v, &mut out);
        dump(&r.m, &mut out);
    }
    fs::write(&dump_path, out).expect("dump write");
}
