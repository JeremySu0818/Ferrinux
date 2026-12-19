// SPDX-License-Identifier: GPL-2.0-only
//! F.5 host cells: the PREL32 entry round-trip, the level walks, the
//! blacklist legs and the do_one_initcall imbalance legs, over
//! synthesized tables. The PREL32 fixtures deliberately use `static`
//! entry cells (not stack/heap arrays): the decode is
//! `cell_addr + word`, and a cell far from the text segment (stack or
//! heap) can push the `.long fn - .` displacement out of i32 range —
//! which the C encoding could not represent either.

use init::{
    do_initcall_level, do_initcalls, do_one_initcall, do_pre_smp_initcalls, initcall_from_entry,
    initcall_to_entry, parse_blacklist_entries, Blacklist, EngineReport, InitcallEntry,
    InitcallEnv, InitcallFn, EPERM, LEVEL_NAMES,
};
use std::cell::Cell;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<()> = Mutex::new(());

fn serialized() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- the callee fixtures -------------------------------------------------

fn ret_zero() -> i32 {
    0
}
fn ret_fourty_two() -> i32 {
    42
}

static EARLY_CALLS: AtomicUsize = AtomicUsize::new(0);
fn early_fn() -> i32 {
    EARLY_CALLS.fetch_add(1, Ordering::SeqCst);
    0
}

static LEVEL_LOG: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
fn l0() -> i32 {
    LEVEL_LOG.lock().unwrap().push("pure");
    0
}
fn l1() -> i32 {
    LEVEL_LOG.lock().unwrap().push("core");
    0
}
fn l2() -> i32 {
    LEVEL_LOG.lock().unwrap().push("postcore");
    0
}
fn l3() -> i32 {
    LEVEL_LOG.lock().unwrap().push("arch");
    0
}
fn l4() -> i32 {
    LEVEL_LOG.lock().unwrap().push("subsys");
    0
}
fn l5() -> i32 {
    LEVEL_LOG.lock().unwrap().push("fs");
    0
}
fn l6() -> i32 {
    LEVEL_LOG.lock().unwrap().push("device");
    0
}
fn l7() -> i32 {
    LEVEL_LOG.lock().unwrap().push("late");
    0
}

static BLACK_FN_CALLS: AtomicUsize = AtomicUsize::new(0);
fn black_fn() -> i32 {
    BLACK_FN_CALLS.fetch_add(1, Ordering::SeqCst);
    0
}

/// Cell storage: `static mut` so each cell address sits beside the
/// data segment (bounded distance to .text), exactly like a real
/// `.initcallN.init` table living with the kernel's data. Accessed
/// only through addr_of (no references) and the `serialized()` lock.
static mut CELLS: [InitcallEntry; 16] = [0; 16];

fn cell(idx: usize) -> *mut InitcallEntry {
    std::ptr::addr_of_mut!(CELLS)
        .cast::<InitcallEntry>()
        .wrapping_add(idx)
}

fn encode(idx: usize, f: InitcallFn) {
    let c = cell(idx);
    // SAFETY: exclusive test ownership (serialised by LOCK); the cell
    // is an aligned i32 inside the CELLS table.
    unsafe { *c = initcall_to_entry(c as *const InitcallEntry, f) };
}

fn table(from: usize, to: usize) -> &'static [InitcallEntry] {
    // SAFETY: serialised tests; CELLS[from..to] is filled by `encode`
    // before use and never mutated concurrently.
    unsafe { core::slice::from_raw_parts(cell(from) as *const InitcallEntry, to - from) }
}

fn no_name(_: InitcallFn) -> Option<&'static str> {
    None
}

// ---- cells ---------------------------------------------------------------

/// PREL32 round-trip: the `.long fn - .` word decodes back to the
/// callee; the two fixture words differ and neither is an absolute
/// address (the CELLS cells sit far from the fn text, so the signed
/// offsets exercise the wrapping-add leg of `offset_to_ptr`).
#[test]
fn prel32_roundtrip() {
    let _g = serialized();
    encode(0, ret_fourty_two);
    encode(1, ret_zero);
    // SAFETY: cells encoded from live fn pointers.
    let f1 = unsafe { initcall_from_entry(cell(0) as *const InitcallEntry) };
    let f2 = unsafe { initcall_from_entry(cell(1) as *const InitcallEntry) };
    assert_eq!(f1(), 42);
    assert_eq!(f2(), 0);
    // SAFETY: aligned i32 reads of the encoded cells.
    let w1 = unsafe { *cell(0) };
    let w2 = unsafe { *cell(1) };
    assert_ne!(w1, w2);
    assert_ne!(w1 as usize, ret_fourty_two as *const () as usize);
    assert_ne!(w2 as usize, ret_zero as *const () as usize);
}

/// Level-order pin: `do_initcalls` runs pure..late exactly once each,
/// `parse_params` fires per level with the pinned names — and the
/// EARLY section (a separate slice, cell 10) is NOT touched.
#[test]
fn level_order_and_names() {
    let _g = serialized();
    LEVEL_LOG.lock().unwrap().clear();
    EARLY_CALLS.store(0, Ordering::SeqCst);
    let fixes: [(usize, InitcallFn); 8] = [
        (2, l0),
        (3, l1),
        (4, l2),
        (5, l3),
        (6, l4),
        (7, l5),
        (8, l6),
        (9, l7),
    ];
    for (idx, f) in fixes {
        encode(idx, f);
    }
    encode(10, early_fn);
    let levels: [&[InitcallEntry]; 8] = [
        table(2, 3),
        table(3, 4),
        table(4, 5),
        table(5, 6),
        table(6, 7),
        table(7, 8),
        table(8, 9),
        table(9, 10),
    ];
    let bl = Blacklist::EMPTY;
    let nn = no_name;
    let ion = || true;
    let lie = || {};
    let pc = || 0;
    let pcs = |_| {};
    let env = InitcallEnv {
        blacklist: bl,
        name_of: &nn,
        irqs_enabled: &ion,
        local_irq_enable: &lie,
        preempt_count: &pc,
        preempt_count_set: &pcs,
    };
    let param_log = Mutex::new(Vec::<&'static str>::new());
    let rep = do_initcalls(
        &levels,
        &env,
        &|n| param_log.lock().unwrap().push(n),
        &|_| {},
    );
    assert_eq!(*LEVEL_LOG.lock().unwrap(), LEVEL_NAMES.to_vec());
    assert_eq!(*param_log.lock().unwrap(), LEVEL_NAMES.to_vec());
    assert_eq!(
        rep,
        EngineReport {
            calls: 8,
            blacklisted: 0,
            failed: 0,
            preempt_imbalance: 0,
            irq_imbalance: 0,
        }
    );
    assert_eq!(EARLY_CALLS.load(Ordering::SeqCst), 0); // early != level 0
}

/// `do_pre_smp_initcalls` walks the EARLY section only (:1476-1483);
/// the empty early section is a pure no-op.
#[test]
fn pre_smp_walks_early_only() {
    let _g = serialized();
    EARLY_CALLS.store(0, Ordering::SeqCst);
    encode(10, early_fn);
    let bl = Blacklist::EMPTY;
    let nn = no_name;
    let ion = || true;
    let lie = || {};
    let pc = || 0;
    let pcs = |_| {};
    let env = InitcallEnv {
        blacklist: bl,
        name_of: &nn,
        irqs_enabled: &ion,
        local_irq_enable: &lie,
        preempt_count: &pc,
        preempt_count_set: &pcs,
    };
    let rep = do_pre_smp_initcalls(table(10, 11), &env, &|_| {});
    assert_eq!(EARLY_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(rep.calls, 1);
    let rep = do_pre_smp_initcalls(table(11, 11), &env, &|_| {});
    assert_eq!(rep.calls, 0);
}

/// Blacklist hit: -EPERM, callee never entered, name resolved; the
/// aggregate counts it as `blacklisted`, never as a call or failure.
#[test]
fn blacklist_eperm() {
    let _g = serialized();
    BLACK_FN_CALLS.store(0, Ordering::SeqCst);
    encode(0, black_fn);
    let entries = ["black_fn"];
    let bl = Blacklist::new(&entries);
    let name_of = |f: InitcallFn| {
        if f as *const () == black_fn as *const () {
            Some("black_fn")
        } else {
            None
        }
    };
    let ion = || true;
    let lie = || {};
    let pc = || 0;
    let pcs = |_| {};
    let env = InitcallEnv {
        blacklist: bl,
        name_of: &name_of,
        irqs_enabled: &ion,
        local_irq_enable: &lie,
        preempt_count: &pc,
        preempt_count_set: &pcs,
    };
    let rep = unsafe { do_one_initcall(table(0, 1).as_ptr(), &env) };
    assert_eq!(rep.ret, -EPERM);
    assert!(rep.blacklisted);
    assert_eq!(rep.name, Some("black_fn"));
    assert_eq!(BLACK_FN_CALLS.load(Ordering::SeqCst), 0);
    let mut agg = EngineReport::default();
    agg.absorb(&rep);
    assert_eq!(agg.blacklisted, 1);
    assert_eq!(agg.calls, 0);
    assert_eq!(agg.failed, 0); // -EPERM must NOT count as a failed call
}

/// The list_empty fast path: with an empty blacklist the engine never
/// consults the name lookup at all (:1267-1268 before :1271).
#[test]
fn blacklist_fast_path_skips_symbolization() {
    let _g = serialized();
    encode(1, ret_zero);
    let calls = AtomicUsize::new(0);
    let name_of = |_: InitcallFn| {
        calls.fetch_add(1, Ordering::SeqCst);
        None
    };
    let ion = || true;
    let lie = || {};
    let pc = || 0;
    let pcs = |_| {};
    let env = InitcallEnv {
        blacklist: Blacklist::EMPTY,
        name_of: &name_of,
        irqs_enabled: &ion,
        local_irq_enable: &lie,
        preempt_count: &pc,
        preempt_count_set: &pcs,
    };
    let rep = unsafe { do_one_initcall(table(1, 2).as_ptr(), &env) };
    assert_eq!(rep.ret, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

thread_local! { static IRQ_FLAG: Cell<bool> = const { Cell::new(true) }; }

fn drops_irqs() -> i32 {
    IRQ_FLAG.with(|f| f.set(false));
    0
}

/// The IF-imbalance leg: callee returns with interrupts disabled →
/// the engine re-enables (the live `local_irq_enable()` stand-in),
/// reports the imbalance, resolves the WARN's %pS operand, and the
/// walk surfaces the warned report to `on_warn`.
#[test]
fn irq_imbalance_leg() {
    let _g = serialized();
    encode(2, drops_irqs);
    IRQ_FLAG.with(|f| f.set(true));
    let name_of = |f: InitcallFn| {
        if f as *const () == drops_irqs as *const () {
            Some("drops_irqs")
        } else {
            None
        }
    };
    let ion = || IRQ_FLAG.with(|f| f.get());
    let lie = || IRQ_FLAG.with(|f| f.set(true));
    let pc = || 0;
    let pcs = |_| {};
    let env = InitcallEnv {
        blacklist: Blacklist::EMPTY,
        name_of: &name_of,
        irqs_enabled: &ion,
        local_irq_enable: &lie,
        preempt_count: &pc,
        preempt_count_set: &pcs,
    };
    let rep = unsafe { do_one_initcall(table(2, 3).as_ptr(), &env) };
    assert!(!rep.blacklisted);
    assert!(rep.irq_imbalance);
    assert!(!rep.preempt_imbalance);
    assert!(rep.warned());
    assert_eq!(rep.msgbuf().1, "disabled interrupts ");
    assert_eq!(rep.msgbuf().0, "");
    assert_eq!(rep.name, Some("drops_irqs"));
    // The live state actually got restored:
    assert!(IRQ_FLAG.with(|f| f.get()));
    IRQ_FLAG.with(|f| f.set(true));
    // A warned report is surfaced to on_warn by the level walk:
    let warned = AtomicUsize::new(0);
    let mut rep2 = EngineReport::default();
    do_initcall_level(
        5,
        table(2, 3),
        &env,
        &|n| assert_eq!(n, "fs"),
        &|r| {
            assert!(r.warned());
            warned.fetch_add(1, Ordering::SeqCst);
        },
        &mut rep2,
    );
    assert_eq!(warned.load(Ordering::SeqCst), 1);
    assert_eq!(rep2.irq_imbalance, 1);
    IRQ_FLAG.with(|f| f.set(true));
}

static PC: AtomicI32 = AtomicI32::new(0);
thread_local! { static IRQ2: Cell<bool> = const { Cell::new(true) }; }

fn imbalances_both() -> i32 {
    PC.store(7, Ordering::SeqCst); // bogus preempt_count left behind
    IRQ2.with(|f| f.set(false));
    0
}

/// The preempt leg + msgbuf byte order (`sprintf` first, then the
/// `strlcat`'d IRQ part) and the `preempt_count_set` restore.
#[test]
fn preempt_and_irq_msgbuf_order() {
    let _g = serialized();
    encode(3, imbalances_both);
    PC.store(0, Ordering::SeqCst);
    IRQ2.with(|f| f.set(true));
    let restores = AtomicUsize::new(0);
    let name_of = |_: InitcallFn| Some("imbalances_both");
    let ion = || IRQ2.with(|f| f.get());
    let lie = || IRQ2.with(|f| f.set(true));
    let pc = || PC.load(Ordering::SeqCst);
    let pcs = |v: i32| {
        PC.store(v, Ordering::SeqCst);
        restores.fetch_add(1, Ordering::SeqCst);
    };
    let env = InitcallEnv {
        blacklist: Blacklist::EMPTY,
        name_of: &name_of,
        irqs_enabled: &ion,
        local_irq_enable: &lie,
        preempt_count: &pc,
        preempt_count_set: &pcs,
    };
    let rep = unsafe { do_one_initcall(table(3, 4).as_ptr(), &env) };
    assert!(rep.preempt_imbalance);
    assert!(rep.irq_imbalance);
    assert_eq!(rep.msgbuf().0, "preemption imbalance ");
    assert_eq!(rep.msgbuf().1, "disabled interrupts ");
    // C: sprintf then strlcat — "preemption imbalance disabled interrupts "
    let (a, b) = rep.msgbuf();
    assert_eq!(
        format!("{a}{b}"),
        "preemption imbalance disabled interrupts "
    );
    // Restored: preempt_count back to the entry snapshot, IRQs back on.
    assert_eq!(PC.load(Ordering::SeqCst), 0);
    assert_eq!(restores.load(Ordering::SeqCst), 1);
    assert!(IRQ2.with(|f| f.get()));
}

/// A nonzero callee return counts as `failed` yet prints nothing
/// (C ignores ret in the level walk, :1437-1438) and never trips WARN.
#[test]
fn nonzero_ret_is_silent() {
    let _g = serialized();
    encode(4, ret_fourty_two);
    let nn = no_name;
    let ion = || true;
    let lie = || {};
    let pc = || 0;
    let pcs = |_| {};
    let env = InitcallEnv {
        blacklist: Blacklist::EMPTY,
        name_of: &nn,
        irqs_enabled: &ion,
        local_irq_enable: &lie,
        preempt_count: &pc,
        preempt_count_set: &pcs,
    };
    let rep = unsafe { do_one_initcall(table(4, 5).as_ptr(), &env) };
    assert_eq!(rep.ret, 42);
    assert!(!rep.warned());
    assert_eq!(rep.name, None); // WARN %pS not consulted
}

/// The `initcall_blacklist=` comma split (:1245-1256): empty tokens
/// ARE kept (`if (str_entry)` is a non-NULL test); the count reports
/// capacity overflow (the caller treats it out-of-model, never a
/// silent drop).
#[test]
fn blacklist_comma_split() {
    let _g = serialized();
    let mut out = [""; 8];
    assert_eq!(parse_blacklist_entries("", &mut out), 1);
    assert_eq!(out[0], "");
    let mut out = [""; 8];
    assert_eq!(parse_blacklist_entries("a,", &mut out), 2);
    assert_eq!(&out[..2], &["a", ""][..]);
    let mut out = [""; 8];
    assert_eq!(parse_blacklist_entries("a,,b", &mut out), 3);
    assert_eq!(&out[..3], &["a", "", "b"][..]);
    let mut small = [""; 2];
    assert_eq!(parse_blacklist_entries("a,b,c,d", &mut small), 4);
    assert_eq!(&small, &["a", "b"]);
    let bl = Blacklist::new(&small);
    assert!(bl.contains("a") && bl.contains("b") && !bl.contains("c"));
}

/// `do_initcall_level` runs parse_params BEFORE the table walk
/// (:1430-1438 order).
#[test]
fn level_parses_params_before_walk() {
    let _g = serialized();
    LEVEL_LOG.lock().unwrap().clear();
    encode(5, l5);
    let order = Mutex::new(Vec::<&'static str>::new());
    let nn = no_name;
    let ion = || true;
    let lie = || {};
    let pc = || 0;
    let pcs = |_| {};
    let env = InitcallEnv {
        blacklist: Blacklist::EMPTY,
        name_of: &nn,
        irqs_enabled: &ion,
        local_irq_enable: &lie,
        preempt_count: &pc,
        preempt_count_set: &pcs,
    };
    let mut rep = EngineReport::default();
    do_initcall_level(
        5,
        table(5, 6),
        &env,
        &|n| order.lock().unwrap().push(n),
        &|_| {},
        &mut rep,
    );
    assert_eq!(*order.lock().unwrap(), vec!["fs"]);
    assert_eq!(*LEVEL_LOG.lock().unwrap(), vec!["fs"]);
    assert_eq!(rep.calls, 1);
}
