//! Host cells for the x86 common-interrupt entry (F.7c): the
//! `vector_irq[]` dispatch legs, `reevaluate_vector`, the
//! `!call_irq_handler` EOI leg, the `set_irq_regs` bracket and the
//! `irq_exit` softirq decision. All cells share the crate statics
//! (`HARDIRQ_DEPTH`, `IRQ_REGS`) and the EOI/print logs, so the
//! entry-touching legs run inside ONE `#[test]`.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

/// Serializes the cells: `HARDIRQ_DEPTH`/`IRQ_REGS` are crate
/// statics (the harness otherwise runs the cells on threads).
static SER: Mutex<()> = Mutex::new(());
fn ser() -> MutexGuard<'static, ()> {
    match SER.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

use irq_core::chip::FlowOutOfModel;
use irq_core::chip::IrqChip;
use irq_core::desc::IrqDesc;
use softirq::SoftIrqState;
use x86_irq::{
    common_interrupt, hardirq_depth, in_hardirq, irq_enter_ctx, irq_exit_ctx, Outcome, VectorTable,
    VECTOR_SHUTDOWN,
};

static CHIP: IrqChip<()> = IrqChip {
    name: b"tbl",
    irq_startup: None,
    irq_mask: None,
    irq_unmask: None,
    irq_ack: None,
    irq_eoi: None,
    has_irq_mask_ack: false,
};

static EOIS: AtomicUsize = AtomicUsize::new(0);
static PRINTS: AtomicUsize = AtomicUsize::new(0);
static LAST_PRINT: AtomicUsize = AtomicUsize::new(0); // cpu<<16 | vector
static REGS_SEEN: AtomicUsize = AtomicUsize::new(0);

fn flow_ok(_d: &mut IrqDesc<()>, _cpu: usize) -> Result<(), FlowOutOfModel> {
    // The handler runs INSIDE the set_irq_regs bracket (idtentry
    // contract): observe the current regs token.
    REGS_SEEN.store(x86_irq::get_irq_regs(), Ordering::SeqCst);
    Ok(())
}

fn flow_bad(_d: &mut IrqDesc<()>, _cpu: usize) -> Result<(), FlowOutOfModel> {
    Err(FlowOutOfModel::LockHeld)
}

/// The desc registry (payload analogue: the static desc table the
/// `vector_irq[]` slots index; a closure returning a reference to a
/// capture is impossible, so the registry is statics).
static mut DESCS: [Option<IrqDesc<()>>; 3] = [
    Some(IrqDesc::new(0, &CHIP)),
    Some(IrqDesc::new(1, &CHIP)),
    Some(IrqDesc::new(2, &CHIP)),
];

fn registry_miss(idx: i16) -> bool {
    idx < 0 || idx as usize >= 3
}

fn desc_of() -> impl FnMut(i16) -> Option<&'static mut IrqDesc<()>> {
    |idx: i16| {
        if registry_miss(idx) {
            None
        } else {
            // SAFETY: cells are serialized (`SER`) and the entry
            // consumes one desc at a time.
            unsafe { DESCS[idx as usize].as_mut() }
        }
    }
}

#[test]
fn entry_dispatch_legs() {
    let _s = ser();
    // The timer fixture gets the edge-flow stand-in; slot 1 keeps
    // `handle_bad_irq` (None); slot 2 reports lock contention.
    unsafe {
        DESCS[0].as_mut().unwrap().handle = Some(flow_ok);
        DESCS[2].as_mut().unwrap().handle = Some(flow_bad);
    }
    let mut table = VectorTable::new();
    table.install(0x30, 0);

    let mut softirq = SoftIrqState::new();
    let mut desc_of = desc_of();
    let eoi = &mut || {
        EOIS.fetch_add(1, Ordering::SeqCst);
    };
    let print = &mut |cpu: usize, vector: u32| {
        PRINTS.fetch_add(1, Ordering::SeqCst);
        LAST_PRINT.store((cpu << 16) | vector as usize, Ordering::SeqCst);
    };

    // ---- (a) installed vector → Handled, EOI NOT added at the
    // entry level (the edge flow's ack owns it), regs bracket.
    EOIS.store(0, Ordering::SeqCst);
    PRINTS.store(0, Ordering::SeqCst);
    let old = x86_irq::set_irq_regs(0xAA00);
    let out = common_interrupt(
        &mut table,
        0x30,
        0xBEEF,
        0,
        &mut desc_of,
        eoi,
        print,
        &softirq,
    );
    assert_eq!(out, Outcome::Handled);
    assert_eq!(EOIS.load(Ordering::SeqCst), 0, "handled irq: no entry EOI");
    assert_eq!(PRINTS.load(Ordering::SeqCst), 0);
    assert_eq!(
        REGS_SEEN.load(Ordering::SeqCst),
        0xBEEF,
        "the handler observed the entry's pt_regs token"
    );
    assert_eq!(
        x86_irq::get_irq_regs(),
        0xAA00,
        "regs restored (old = {old})"
    );
    assert_eq!(hardirq_depth(), 0, "enter/exit nested back to 0");
    assert!(!in_hardirq());

    // ---- (b) VECTOR_UNUSED → the ratelimited print leg + the
    // `!call_irq_handler` entry EOI.
    out_unused(&mut table, 0x40, &mut desc_of, eoi, print, &softirq);

    // ---- (c) VECTOR_SHUTDOWN → reevaluate to UNUSED, silent,
    // still EOI'd (upstream returns NULL → `!call_irq_handler`).
    let out = common_interrupt(&mut table, 0x41, 0, 0, &mut desc_of, eoi, print, &softirq);
    assert_eq!(out, Outcome::ShutdownCleared { vector: 0x41 });
    assert_eq!(
        table.get(0x41),
        x86_irq::VECTOR_UNUSED,
        "reevaluate_vector replaces SHUTDOWN with UNUSED"
    );

    // ---- (d) `handle_bad_irq` (None flow) → loud OutOfModel.
    table.install(0x50, 1);
    let out = common_interrupt(&mut table, 0x50, 0, 0, &mut desc_of, eoi, print, &softirq);
    assert_eq!(
        out,
        Outcome::OutOfModel {
            reason: b"handle-bad-irq",
            detail: 0x50
        }
    );

    // ---- (e) a flow handler reporting the lock leg → OutOfModel
    // (never a silent Handled).
    table.install(0x51, 2);
    let out = common_interrupt(&mut table, 0x51, 0, 0, &mut desc_of, eoi, print, &softirq);
    assert_eq!(
        out,
        Outcome::OutOfModel {
            reason: b"flow-handler-leg",
            detail: 0x51
        }
    );

    // ---- (f) registry index without a desc → loud OutOfModel.
    table.install(0x52, 99);
    let out = common_interrupt(&mut table, 0x52, 0, 0, &mut desc_of, eoi, print, &softirq);
    assert_eq!(
        out,
        Outcome::OutOfModel {
            reason: b"vector-desc-registry-miss",
            detail: 0x52
        }
    );

    // ---- (g) softirq-pending at exit on a HANDLED irq is the loud
    // invoke_softirq boundary; a NoHandler outcome keeps its own
    // (the mask itself is genuine state).
    softirq.raise_irqoff(softirq::vec_nr::TIMER);
    let out = common_interrupt(&mut table, 0x30, 0, 0, &mut desc_of, eoi, print, &softirq);
    assert_eq!(
        out,
        Outcome::OutOfModel {
            reason: b"softirq-pending-at-irq-exit",
            detail: 2
        },
        "pending TIMER at irq_exit must be reported, not run silently"
    );
    let out = common_interrupt(&mut table, 0x42, 0, 0, &mut desc_of, eoi, print, &softirq);
    assert_eq!(out, Outcome::NoHandler { vector: 0x42 });
    softirq.clear_bit(softirq::vec_nr::TIMER);

    assert_eq!(hardirq_depth(), 0, "every leg paired enter/exit");
}

/// Leg (b): VECTOR_UNUSED print + EOI (split out for readability).
fn out_unused<'r>(
    table: &mut VectorTable,
    vector: u32,
    desc_of: &mut impl FnMut(i16) -> Option<&'r mut IrqDesc<()>>,
    eoi: &mut dyn FnMut(),
    print: &mut dyn FnMut(usize, u32),
    softirq: &SoftIrqState,
) {
    let before = EOIS.load(Ordering::SeqCst);
    let out = common_interrupt(table, vector, 0, 3, desc_of, eoi, print, softirq);
    assert_eq!(out, Outcome::NoHandler { vector });
    assert_eq!(EOIS.load(Ordering::SeqCst), before + 1, "entry EOI ran");
    assert_eq!(
        PRINTS.load(Ordering::SeqCst),
        1,
        "pr_emerg_ratelimited leg ran"
    );
    assert_eq!(
        LAST_PRINT.load(Ordering::SeqCst),
        (3 << 16) | vector as usize
    );
    // `out_unused` also primes leg (c): mark 0x41 SHUTDOWN.
    table.slots[0x41] = VECTOR_SHUTDOWN;
}

/// The raw `irq_enter`/`irq_exit` pairing outside the full entry:
/// the depth counter and the exact `!in_interrupt() &&
/// local_softirq_pending()` leg.
#[test]
fn enter_exit_pairing() {
    let _s = ser();
    // (shares HARDIRQ_DEPTH with the entry cell — the harness may
    // run them concurrently, so only assert deltas, and depth==0
    // observations are bracketed inside this function's own calls)
    let base = hardirq_depth();
    irq_enter_ctx();
    assert_eq!(hardirq_depth(), base + 1);
    assert!(in_hardirq());
    // Nested: pending softirqs are NOT acted on mid-depth.
    let sq = SoftIrqState::new();
    let mut sq_p = SoftIrqState::new();
    sq_p.raise_irqoff(softirq::vec_nr::RCU);
    irq_enter_ctx();
    assert_eq!(
        irq_exit_ctx(&sq_p),
        x86_irq::IrqExitLeg::Nothing,
        "still in_hardirq at the nested exit: the decision leg is gated"
    );
    let out = irq_exit_ctx(&sq_p);
    assert_eq!(
        out,
        x86_irq::IrqExitLeg::SoftirqsPending(1 << softirq::vec_nr::RCU),
        "outermost exit with pending must report the mask"
    );
    assert_eq!(hardirq_depth(), base, "the cell left the depth as found");
    let _ = sq;
}
