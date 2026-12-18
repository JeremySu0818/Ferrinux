// SPDX-License-Identifier: GPL-2.0-or-later
//! M-B.17b inc 2d — the qspinlock SLOWPATH oracle differential: the
//! Rust mirror of the C oracle harness (tools/oracle/spinlock/).
//!
//! This test interprets the SHARED scenario corpus
//! (tools/oracle/spinlock/scenarios.txt) against the `spinlock` crate
//! with the SAME determinism model as the C harness: a driver (this
//! thread — never takes the lock) staging worker threads (virtual cpus
//! with their own qnodes slot + SlowpathContext) via lock-word
//! rendezvous (W/WC), dumping the SAME record grammar (S/W/WC/E/N/C/T).
//! run.sh byte-diffs the two dumps (3 repeats each — a determinism
//! proof for BOTH sides). The oracle compares permitted outcomes +
//! invariants + the FORCED state transitions — never scheduler traces
//! (design concurrency-slice.md §6).
//!
//! The per-cpu model mirrors the C harness exactly: the qnodes are a
//! flat [VCPU][_Q_MAX_NODES] array of 16-byte qnodes (stride 64),
//! delta = 0, unit_off[cpu] = cpu * 64 — the C's
//! `per_cpu_ptr = template + pcpu_unit_offsets[cpu]` arithmetic (the
//! SlowpathContext encodes the same formula). Node `next` pointers
//! are dumped as the LOGICAL (cpu, idx) the address denotes (the
//! address-space-independent encoding).
//!
//! Grammar authority: tools/oracle/spinlock/oracle_main.c's main (the
//! corpus header carries the record inventory).

use spinlock::{QNode, QSpinlock, SlowpathContext, _Q_MAX_NODES};
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::Instant;

const HARNESS_VCPU: usize = 8;

fn parse_hex(t: &str) -> u32 {
    let t = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(t);
    u32::from_str_radix(t, 16).unwrap_or_else(|e| panic!("hex {t:?}: {e}"))
}

fn wait_until(what: String, f: impl Fn() -> bool) {
    let start = Instant::now();
    while !f() {
        if start.elapsed().as_secs() > 10 {
            panic!("rendezvous timeout: {what}");
        }
        std::hint::spin_loop();
    }
}

#[test]
fn scenario_corpus_differential_dump() {
    let corpus = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../tools/oracle/spinlock/scenarios.txt"
    );
    let text = std::fs::read_to_string(corpus).expect("read corpus");

    let mut dump = String::new();
    let mut n_scenarios = 0;

    let mut iter = text.lines().peekable();
    while let Some(line) = iter.next() {
        let line = line.split('#').next().unwrap();
        let mut tok = line.split_whitespace();
        let Some(head) = tok.next() else { continue };
        assert_eq!(head, "S", "each scenario must start with S");
        let name = tok.next().expect("S name");
        let nodes_on: i32 = tok.next().expect("S nodes").parse().unwrap();
        let events_on: i32 = tok.next().expect("S events").parse().unwrap();
        n_scenarios += 1;
        dump.push_str(&format!("S {name}\n"));

        // Fresh per-scenario state (the C harness's reset).
        let lock = QSpinlock::new();
        let nodes: Vec<QNode> =
            (0..HARNESS_VCPU * _Q_MAX_NODES).map(|_| QNode::new()).collect();
        let unit_off: Vec<u64> =
            (0..HARNESS_VCPU).map(|c| (c * 64) as u64).collect();
        let cs: Vec<AtomicUsize> =
            (0..HARNESS_VCPU).map(|_| AtomicUsize::new(0)).collect();
        let flag: Vec<AtomicU32> =
            (0..HARNESS_VCPU).map(|_| AtomicU32::new(0)).collect();
        let in_cs = AtomicI32::new(0);
        let max_cs = AtomicI32::new(0);
        let log: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        let mut maxcpu: i32 = -1;

        thread::scope(|s| {
            let mut handles: Vec<thread::ScopedJoinHandle<'_, ()>> = Vec::new();

            for line in iter.by_ref() {
                let line = line.split('#').next().unwrap();
                let mut tok = line.split_whitespace();
                let Some(op) = tok.next() else { continue };
                let mut next_int = || -> i64 {
                    tok.next()
                        .unwrap_or_else(|| panic!("missing operand for {op}"))
                        .parse()
                        .unwrap_or_else(|e| panic!("{op} operand: {e}"))
                };
                match op {
                    "P" => {
                        lock.set_val(parse_hex(
                            tok.next().unwrap_or_else(|| panic!("P hex")),
                        ));
                    }
                    "O" => {
                        lock.or_val(parse_hex(
                            tok.next().unwrap_or_else(|| panic!("O hex")),
                        ));
                    }
                    "X" => {
                        lock.andnot_val(parse_hex(
                            tok.next().unwrap_or_else(|| panic!("X hex")),
                        ));
                    }
                    "Z" => {
                        let cpu = next_int() as usize;
                        let cnt = next_int() as i32;
                        nodes[cpu * _Q_MAX_NODES]
                            .mcs
                            .count
                            .store(cnt, Ordering::Relaxed);
                    }
                    "W" => {
                        let v =
                            parse_hex(tok.next().unwrap_or_else(|| panic!("W hex")));
                        wait_until(format!("W 0x{v:x}"), || lock.read() == v);
                        dump.push_str(&format!("W 0x{v:x}\n"));
                    }
                    "WC" => {
                        let cpu = next_int() as usize;
                        let cnt = next_int() as i32;
                        wait_until(format!("WC {cpu} {cnt}"), || {
                            nodes[cpu * _Q_MAX_NODES]
                                .mcs
                                .count
                                .load(Ordering::Relaxed)
                                == cnt
                        });
                        dump.push_str(&format!("WC {cpu} {cnt}\n"));
                    }
                    "F" => {
                        let cpu = next_int() as usize;
                        flag[cpu].store(1, Ordering::Release);
                    }
                    "A" | "D" | "B" | "L" => {
                        let cpu = next_int() as usize;
                        let (val, iters): (u32, usize) = match op {
                            "B" => (
                                parse_hex(
                                    tok.next()
                                        .unwrap_or_else(|| panic!("B hex")),
                                ),
                                0,
                            ),
                            "L" => (0, next_int() as usize),
                            _ => (0, 0),
                        };
                        // COPY the op code (the `line` local dies with
                        // the iteration — the worker must not borrow it).
                        let opc = op.as_bytes()[0] as char;
                        // Shared references for the worker (the scope
                        // outlives every handle — joined at J).
                        let lock = &lock;
                        let nodes = &nodes;
                        let unit_off = &unit_off;
                        let cs = &cs;
                        let flag = &flag;
                        let log = &log;
                        let in_cs = &in_cs;
                        let max_cs = &max_cs;
                        let h = s.spawn(move || {
                            let ctx = SlowpathContext {
                                qnodes: nodes.as_ptr(),
                                delta: 0,
                                unit_off: &unit_off[..],
                                current_cpu: cpu as u32,
                            };
                            let cs_body = || {
                                cs[cpu].fetch_add(1, Ordering::Relaxed);
                                log.lock().unwrap().push(cpu as u32);
                                let cur =
                                    in_cs.fetch_add(1, Ordering::Relaxed) + 1;
                                let mut mx = max_cs.load(Ordering::Relaxed);
                                while cur > mx {
                                    match max_cs.compare_exchange_weak(
                                        mx,
                                        cur,
                                        Ordering::Relaxed,
                                        Ordering::Relaxed,
                                    ) {
                                        Ok(_) => break,
                                        Err(m) => mx = m,
                                    }
                                }
                                in_cs.fetch_sub(1, Ordering::Relaxed);
                            };
                            match opc {
                                'A' => {
                                    lock.queued_spin_lock(&ctx);
                                    cs_body();
                                    while flag[cpu]
                                        .load(Ordering::Acquire)
                                        == 0
                                    {
                                        std::hint::spin_loop();
                                    }
                                    lock.queued_spin_unlock();
                                }
                                'D' => {
                                    lock.queued_spin_lock(&ctx);
                                    cs_body();
                                    lock.queued_spin_unlock();
                                }
                                'B' => {
                                    lock.queued_spin_lock_slowpath(val, &ctx);
                                    cs_body();
                                    lock.queued_spin_unlock();
                                }
                                _ => {
                                    for _ in 0..iters {
                                        lock.queued_spin_lock(&ctx);
                                        cs_body();
                                        lock.queued_spin_unlock();
                                    }
                                }
                            }
                        });
                        handles.push(h);
                        if cpu as i32 > maxcpu {
                            maxcpu = cpu as i32;
                        }
                    }
                    "J" => {
                        for h in handles.drain(..) {
                            h.join().expect("worker panicked");
                        }
                        break;
                    }
                    other => panic!("unknown record {other:?}"),
                }
            }
        });

        // ---- the post-state dump (identical grammar to the C harness) ----
        if events_on == 1 {
            for cpu in log.lock().unwrap().iter() {
                dump.push_str(&format!("E {cpu}\n"));
            }
        }
        if nodes_on == 1 {
            let base = nodes.as_ptr() as u64;
            for c in 0..=maxcpu as usize {
                for i in 0.._Q_MAX_NODES {
                    let n = &nodes[c * _Q_MAX_NODES + i].mcs;
                    let next = n.next.load(Ordering::Relaxed);
                    let (ncpu, nidx) = if next == 0 {
                        (-1, -1)
                    } else {
                        let off = next - base;
                        ((off / 64) as i32, ((off % 64) / 16) as i32)
                    };
                    dump.push_str(&format!(
                        "N {} {} {} {} {} {}\n",
                        c,
                        i,
                        n.count.load(Ordering::Relaxed),
                        ncpu,
                        nidx,
                        n.locked.load(Ordering::Relaxed),
                    ));
                }
            }
        }
        let mut total: usize = 0;
        for (c, slot) in cs[..=maxcpu as usize].iter().enumerate() {
            let v = slot.load(Ordering::Relaxed);
            total += v;
            dump.push_str(&format!("C {c} {v}\n"));
        }
        dump.push_str(&format!(
            "T {} {} 0x{:x}\n",
            total,
            max_cs.load(Ordering::Relaxed),
            lock.read(),
        ));
    }

    // Standalone sanity (the corpus carries 10 scenarios; the
    // invariants below hold regardless of the differential leg).
    assert_eq!(n_scenarios, 10, "the corpus scenario count");
    assert!(dump.contains("W 0x101\nE 0\nE 1\n"), "the p2 handover");
    assert!(dump.contains("W 0xc0101\nW 0x80001\nE 0\nE 2\nE 1\n"), "the pud undo+handoff FIFO");
    assert!(dump.contains("W 0x80101\nW 0xc0101\nE 0\nE 1\nE 2\n"), "the q3 queue FIFO");
    assert!(dump.contains("T 4000 1 0x0\n"), "the s2 stress invariants (maxcs == 1)");
    assert!(dump.contains("T 2000 1 0x0\n"), "the s4 stress invariants (maxcs == 1)");
    assert!(dump.contains("T 3 1 0x0\n"), "the staged totals");

    if let Ok(p) = std::env::var("FERRINUX_SPINLOCK_DUMP") {
        std::fs::write(&p, &dump)
            .unwrap_or_else(|e| panic!("write {p}: {e}"));
        eprintln!("wrote {} dump bytes to {p}", dump.len());
    }
}
