// SPDX-License-Identifier: GPL-2.0-only
//! The workers-row Rust side of the workqueue + deferred-vfree
//! differential: parses the SHARED scenario corpus
//! (tools/oracle/workqueue/scenarios.txt) and drives every scenario
//! through the PRODUCTION mirrors — the workqueue substrate
//! (`workqueue::WorkqueueState`, the W1 unit) and the deferred-vfree
//! consumer (`vmalloc::vfree::VfreeDeferredState`, the W2 unit) —
//! emitting the canonical state dump that the frozen-baseline C
//! oracle (tools/oracle/workqueue/oracle_main.c, compiling the
//! UNMODIFIED v7.3.9 fragments) must match byte-for-byte (run.sh
//! diffs them).
//!
//! Dump contract (identical emitter discipline on both sides; the
//! record grammar and the scenario grammar live in the oracle's
//! file header): after EVERY state-changing op the full model state
//! is emitted — the work_data words (D, decomposed with the
//! workqueue.h:26-108 layout and the pwq pointer symbolized to its
//! index), the pool worklists (Q, FIFO), the pwq accounting (P), the
//! pool/worker bookkeeping (S), the deferred-vfree chains (R, newest
//! first) and the release counters (B) — plus the op echoes (O).
//! Addresses never appear (works/areas/chain works symbolize; the
//! host ASLR/private values are excluded from the comparison).
//!
//! The scenario model (mirroring the oracle harness): the driver
//! never runs concurrently with a worker; a worker executes ONLY
//! during a `W` op (`worker_run`); a `F` flush drives the mirror's
//! completion rendezvous (pool order) until the barrier completes.
//! `S` builds a FRESH substrate + instance (the oracle resets its
//! boot model). Work funcs: `RE` re-queues work `NX` ONCE while
//! armed (the `R` op arms; process_one_work clears PENDING BEFORE
//! the call, workqueue.c:3338/:3360); all others are plain no-ops
//! (the dumps are state, never exec logs).

use std::env;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use llist::LlistNode;
use vmalloc::vfree::VfreeDeferredState;
use vmalloc::VfreeDeferred;
use workqueue::pool::{PoolWorkQueue, WORKER_IDLE};
use workqueue::{
    Work, WorkqueueState, WORK_OFFQ_DISABLE_SHIFT, WORK_OFFQ_FLAG_SHIFT, WORK_OFFQ_POOL_BITS,
    WORK_OFFQ_POOL_NONE, WORK_OFFQ_POOL_SHIFT, WORK_STRUCT_COLOR_BITS, WORK_STRUCT_COLOR_SHIFT,
    WORK_STRUCT_PWQ, WORK_STRUCT_PWQ_MASK,
};

const N: usize = 4; // nr_cpu_ids (the golden -smp 4 — both sides)
const A: usize = 64; // the modelled area-table capacity (MAX_AREAS)

/// The tests drive the process-global trampoline handles, so they run
/// serialized (the workqueue tests' discipline).
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn lock() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The handles the stored funcs resolve (the per-cpu statics stand
/// in: the func pointer cannot carry references).
static WQ: AtomicPtr<WorkqueueState<N>> = AtomicPtr::new(core::ptr::null_mut());
static VF: AtomicPtr<VfreeDeferredState<N, A>> = AtomicPtr::new(core::ptr::null_mut());
static NX: AtomicPtr<Work> = AtomicPtr::new(core::ptr::null_mut());
static RE_ARMED: AtomicBool = AtomicBool::new(false);

/// The `INIT_WORK(&p->wq, delayed_vfree_work)` operand
/// (vmalloc.c:5551): the dispatch trampoline (the W2 discipline).
extern "C" fn delayed_vfree_work(w: *mut Work) {
    // SAFETY: the single-threaded test discipline; the leaked Boxes
    // are live for the whole run.
    let vf = unsafe { &*VF.load(Ordering::SeqCst) };
    unsafe { vf.delayed_vfree_work(w) };
}

/// The plain exec echo (stderr-free: the dumps are state only).
extern "C" fn exec_plain(_w: *mut Work) {}

/// The RE func: re-queues `NX` ONCE while armed (the oracle's
/// harness_requeue_armed model; the pin allows a re-queue from
/// inside the execution).
extern "C" fn exec_requeue(_w: *mut Work) {
    if RE_ARMED.swap(false, Ordering::SeqCst) {
        let nx = NX.load(Ordering::SeqCst);
        assert!(!nx.is_null(), "RE executed armed before NX was declared");
        let st = WQ.load(Ordering::SeqCst);
        // SAFETY: the pool_tests discipline — the raw handle is the
        // substrate itself; the model holds no live borrow across
        // the func call (process_one_work cleared PENDING already).
        let ret = unsafe { (*st).queue_work(nx) }.expect("in-exec queue_work");
        REQUEUE_RET.store(ret as u64, Ordering::SeqCst);
    }
}
static REQUEUE_RET: AtomicU64 = AtomicU64::new(u64::MAX);

/// One scenario run over the fresh substrate + instance.
struct Scenario {
    st: &'static WorkqueueState<N>,
    vf: &'static VfreeDeferredState<N, A>,
    /// (symbol, pinned work address) in declaration order.
    works: Vec<(String, *mut Work)>,
    /// (symbol, buffer address) in declaration order (areas and raw
    /// buffers share the symbol space; the oracle's area_sym order).
    addrs: Vec<(String, u64)>,
}

impl Scenario {
    /// Fresh boot (the oracle's harness_reset + boot_workqueues):
    /// new substrate (init_pinned) + new vbq_init'd instance.
    fn fresh() -> Self {
        let owner = Box::leak(Box::new(Box::pin(WorkqueueState::<N>::new_system_percpu())));
        owner.as_ref().init_pinned();
        let st = owner.as_ref().get_ref();
        let vf = Box::leak(Box::new(VfreeDeferredState::<N, A>::new()));
        vf.vbq_init(delayed_vfree_work as *const () as u64);
        WQ.store(st as *const _ as *mut WorkqueueState<N>, Ordering::SeqCst);
        VF.store(
            vf as *const _ as *mut VfreeDeferredState<N, A>,
            Ordering::SeqCst,
        );
        NX.store(core::ptr::null_mut(), Ordering::SeqCst);
        RE_ARMED.store(false, Ordering::SeqCst);
        Self {
            st,
            vf,
            works: Vec::new(),
            addrs: Vec::new(),
        }
    }

    /// The oracle's resolve_work: a declared symbol or vq<cpu>.
    fn work_ptr(&mut self, name: &str) -> *mut Work {
        if let Some(c) = name.strip_prefix("vq") {
            let c: usize = c.parse().expect("vq index");
            assert!(c < N, "vq index out of range");
            return core::ptr::from_ref(&self.vf.percpu[c].wq).cast_mut();
        }
        self.works
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("unknown work {name}"))
            .1
    }

    fn declare_work(&mut self, name: &str) {
        let w = Box::leak(Box::new(Work::new()));
        let func = if name == "RE" {
            exec_requeue as *const () as u64
        } else {
            exec_plain as *const () as u64
        };
        w.init_work(func);
        if name == "NX" {
            NX.store(w as *mut Work, Ordering::SeqCst);
        }
        self.works.push((name.to_string(), w as *mut Work));
    }

    /// `A`: a live area (leaked buffer + the table registration).
    fn declare_area(&mut self, name: &str, nr_pages: u64) {
        let buf: &'static mut [u64; 8] = Box::leak(Box::new([0u64; 8]));
        let addr = buf.as_mut_ptr() as u64;
        self.vf.add_area(addr, nr_pages);
        self.addrs.push((name.to_string(), addr));
    }

    /// `N`: a named buffer NOT in the release table.
    fn declare_raw(&mut self, name: &str) {
        let buf: &'static mut [u64; 8] = Box::leak(Box::new([0u64; 8]));
        let addr = buf.as_mut_ptr() as u64;
        self.addrs.push((name.to_string(), addr));
    }

    fn addr_of(&self, name: &str) -> u64 {
        self.addrs
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("unknown area {name}"))
            .1
    }

    /// The oracle's work_sym.
    fn work_sym(&self, addr: u64) -> String {
        for (n, p) in &self.works {
            if *p as u64 == addr {
                return n.clone();
            }
        }
        let base = &self.vf.percpu[0].wq as *const Work as u64;
        let stride = core::mem::size_of::<VfreeDeferred>() as u64;
        if addr >= base && (addr - base).is_multiple_of(stride) {
            let c = (addr - base) / stride;
            if c < N as u64 {
                return format!("vq{c}");
            }
        }
        format!("0x{addr:x}")
    }

    /// The oracle's area_sym.
    fn area_sym(&self, addr: u64) -> String {
        for (n, a) in &self.addrs {
            if *a == addr {
                return n.clone();
            }
        }
        format!("0x{addr:x}")
    }

    /// The oracle's dump_state (record shapes in the oracle header).
    fn dump_state(&self, out: &mut String) {
        use std::fmt::Write;
        // D: every declared work, declaration order.
        for (name, p) in &self.works {
            let d = unsafe { (**p).data.load(Ordering::Relaxed) };
            let lo4 = d & 0xF;
            if d & WORK_STRUCT_PWQ != 0 {
                let addr = d & WORK_STRUCT_PWQ_MASK;
                let color = (d >> WORK_STRUCT_COLOR_SHIFT) & ((1 << WORK_STRUCT_COLOR_BITS) - 1);
                let base = self.st.view().pwqs.as_ptr() as u64;
                let stride = core::mem::size_of::<PoolWorkQueue>() as u64;
                assert_eq!((addr - base) % stride, 0, "a pwq word alignment");
                let idx = (addr - base) / stride;
                assert!(idx < N as u64, "a pwq index in range");
                writeln!(out, "D {name} {lo4:x} Q {color} pwq{idx}").unwrap();
            } else {
                let id = (d >> WORK_OFFQ_POOL_SHIFT) & ((1 << WORK_OFFQ_POOL_BITS) - 1);
                let bh = (d >> WORK_OFFQ_FLAG_SHIFT) & 1;
                let dis = (d >> WORK_OFFQ_DISABLE_SHIFT) & 1;
                if id == WORK_OFFQ_POOL_NONE {
                    writeln!(out, "D {name} {lo4:x} O b{bh} d{dis} none").unwrap();
                } else {
                    writeln!(out, "D {name} {lo4:x} O b{bh} d{dis} id{id}").unwrap();
                }
            }
        }
        // Q: pool worklists, FIFO.
        for p in 0..N {
            let mut line = format!("Q {p}");
            self.st.foreach_worklist(p, &mut |a| {
                line.push(' ');
                line.push_str(&self.work_sym(a));
            });
            out.push_str(&line);
            out.push('\n');
        }
        // P: the pwq accounting.
        for p in 0..N {
            let pwq = &self.st.view().pwqs[p];
            writeln!(
                out,
                "P {p} {} {} {} {} {}",
                pwq.nr_in_flight[0], pwq.nr_active, pwq.refcnt, pwq.work_color, pwq.flush_color
            )
            .unwrap();
        }
        // S: pool/worker bookkeeping (the model's single worker).
        for p in 0..N {
            let pool = &self.st.view().pools[p];
            let w = &self.st.view().workers[p];
            writeln!(
                out,
                "S {p} {} {} {} {:x}",
                pool.nr_idle,
                pool.nr_running,
                if w.flags & WORKER_IDLE != 0 { 1 } else { 0 },
                w.flags
            )
            .unwrap();
        }
        // R: the deferred chains, newest first (read-only walk).
        for c in 0..N {
            let mut line = format!("R {c}");
            let mut n = self.vf.percpu[c].list.first.load(Ordering::SeqCst);
            let mut steps = 0;
            while n != 0 {
                steps += 1;
                assert!(steps <= 64, "the chain walk (a cycle — corpus contract)");
                line.push(' ');
                line.push_str(&self.area_sym(n));
                n = unsafe { &*(n as *const LlistNode) }
                    .next
                    .load(Ordering::SeqCst);
            }
            out.push_str(&line);
            out.push('\n');
        }
        // B: the release accounting.
        writeln!(
            out,
            "B {} {} {}",
            self.vf.freed_areas.get(),
            self.vf.freed_pages.get(),
            self.vf.nonexistent_warn.get()
        )
        .unwrap();
    }
}

#[test]
fn scenario_corpus_differential_dump() {
    let _g = lock();
    let path = match env::var("FERRINUX_WORKQUEUE_SCENARIOS") {
        Ok(p) => p,
        Err(_) => concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../tools/oracle/workqueue/scenarios.txt"
        )
        .to_string(),
    };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));

    let mut dump = String::new();
    let mut sc = Scenario::fresh();
    let mut n_scenarios = 0;

    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut it = line.split_whitespace();
        let op = it.next().unwrap();
        let toks: Vec<&str> = it.collect();
        let arg1 = || -> &str {
            toks.first()
                .copied()
                .unwrap_or_else(|| panic!("missing arg: {line}"))
        };
        match op {
            "S" => {
                sc = Scenario::fresh();
                n_scenarios += 1;
            }
            "M" => sc.declare_work(arg1()),
            "A" => {
                let name = arg1();
                let pages: u64 = toks
                    .get(1)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| panic!("missing pages: {line}"));
                sc.declare_area(name, pages);
                use std::fmt::Write;
                writeln!(dump, "O A {name} {pages} 1").unwrap();
                sc.dump_state(&mut dump);
            }
            "N" => {
                let name = arg1();
                sc.declare_raw(name);
                use std::fmt::Write;
                writeln!(dump, "O N {name} 1").unwrap();
                sc.dump_state(&mut dump);
            }
            "X" => {
                let cpu: usize = arg1().parse().expect("cpu");
                sc.st.set_current_cpu(cpu);
                use std::fmt::Write;
                writeln!(dump, "O X {cpu} -").unwrap();
                sc.dump_state(&mut dump);
            }
            "Q" => {
                let name = arg1();
                let w = sc.work_ptr(name);
                let r = unsafe { sc.st.queue_work(w) }.expect("queue_work");
                use std::fmt::Write;
                writeln!(dump, "O Q {name} {}", r as u32).unwrap();
                sc.dump_state(&mut dump);
            }
            "V" => {
                let name = arg1();
                let addr = sc.addr_of(name);
                let first_add = {
                    use std::fmt::Write;
                    let added = unsafe { sc.vf.vfree_atomic(sc.st, addr) }.expect("vfree_atomic");
                    writeln!(dump, "O V {name} {}", added as u32).unwrap();
                    added
                };
                let _ = first_add;
                sc.dump_state(&mut dump);
            }
            "W" => {
                let cpu: usize = arg1().parse().expect("cpu");
                let r = sc.st.worker_run(cpu).expect("worker_run");
                use std::fmt::Write;
                writeln!(dump, "O W {cpu} {r}").unwrap();
                sc.dump_state(&mut dump);
            }
            "C" => {
                let name = arg1();
                let w = sc.work_ptr(name);
                let r = unsafe { sc.st.cancel_work_sync(w) }.expect("cancel_work_sync");
                use std::fmt::Write;
                writeln!(dump, "O C {name} {}", r as u32).unwrap();
                sc.dump_state(&mut dump);
            }
            "F" => {
                let name = arg1();
                let w = sc.work_ptr(name);
                let r = unsafe { sc.st.flush_work(w) }.expect("flush_work");
                use std::fmt::Write;
                writeln!(dump, "O F {name} {}", r as u32).unwrap();
                sc.dump_state(&mut dump);
            }
            "D" => {
                let name = arg1();
                let w = sc.work_ptr(name);
                let r = unsafe { sc.st.disable_work(w) }.expect("disable_work");
                use std::fmt::Write;
                writeln!(dump, "O D {name} {}", r as u32).unwrap();
                sc.dump_state(&mut dump);
            }
            "E" => {
                let name = arg1();
                let w = sc.work_ptr(name);
                let r = unsafe { sc.st.enable_work(w) }.expect("enable_work");
                use std::fmt::Write;
                writeln!(dump, "O E {name} {}", r as u32).unwrap();
                sc.dump_state(&mut dump);
            }
            "R" => {
                RE_ARMED.store(true, Ordering::SeqCst);
                use std::fmt::Write;
                writeln!(dump, "O R 1").unwrap();
                sc.dump_state(&mut dump);
            }
            other => panic!("unknown op {other}: {line}"),
        }
    }
    assert!(n_scenarios >= 10, "the corpus must carry the families");

    if let Ok(p) = env::var("FERRINUX_WORKQUEUE_DUMP") {
        std::fs::write(&p, &dump).unwrap_or_else(|e| panic!("write {p}: {e}"));
        eprintln!("wrote {} dump bytes to {p}", dump.len());
    }
}
