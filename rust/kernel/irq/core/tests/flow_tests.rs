//! Host cells for the F.7c generic IRQ layer: the `handle_edge_irq`
//! flow ordering, the activate/deactivate domain-core ordering,
//! `check_irq_resend`'s state machine, `irq_startup`/
//! `setup_irq_first_action` and the action-chain loop. All cells
//! share the global op log, so they serialize on `SER` (the harness
//! runs `#[test]`s on separate threads).
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use irq_core::chip::IrqChip;
use irq_core::chip::{
    check_irq_resend, handle_edge_irq, handle_fasteoi_irq, handle_level_irq, FlowOutOfModel, EBUSY,
    EINVAL, RESEND_QUEUE_OUT_OF_MODEL,
};
use irq_core::desc::{IrqAction, IrqDesc, IrqRet};
use irq_core::istate;
use irq_core::manage::{irq_domain_activate, irq_domain_deactivate, setup_irq_first_action};
use irq_core::{irqd, IRQ_RESEND, IRQ_START_COND};

/// The unit-testing chip data (`irq_data::chip_data`).
struct TData;

/// The ordered op log shared by the chip callbacks and the action
/// handlers — one log lets a cell pin the INTERLEAVING of chip ops
/// and handler runs, which two per-source logs could not.
static LOG: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
/// Serializes the cells (shared statics).
static SER: Mutex<()> = Mutex::new(());
/// Counts action runs that need a distinct source order.
static HANDLERS: AtomicUsize = AtomicUsize::new(0);

fn ser() -> MutexGuard<'static, ()> {
    match SER.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

fn log(op: &'static str) {
    match LOG.lock() {
        Ok(mut v) => v.push(op),
        Err(p) => p.into_inner().push(op),
    }
}

fn drain() -> Vec<&'static str> {
    match LOG.lock() {
        Ok(mut v) => std::mem::take(&mut *v),
        Err(p) => std::mem::take(&mut *p.into_inner()),
    }
}

// ---- chip fixtures ----------------------------------------------------

/// A chip WITH the era callbacks (the later `ioapic_chip` shape).
/// The callbacks take the desc (upstream's `fn(struct irq_data *)`
/// carries the whole context — irq number AND chip data).
fn op_startup(_d: &mut IrqDesc<TData>) -> u32 {
    log("startup");
    0
}
fn op_mask(_d: &mut IrqDesc<TData>) {
    log("mask");
}
fn op_unmask(_d: &mut IrqDesc<TData>) {
    log("unmask");
}
fn op_ack(_d: &mut IrqDesc<TData>) {
    log("ack");
}
fn op_eoi(_d: &mut IrqDesc<TData>) {
    log("eoi");
}
fn act_parent(_d: &mut TData) -> bool {
    log("parent_act");
    true
}
fn act_self(_d: &mut TData) -> bool {
    log("self_act");
    true
}
fn act_self_fail(_d: &mut TData) -> bool {
    log("self_act_fail");
    false
}
fn act_parent_fail(_d: &mut TData) -> bool {
    log("parent_act_fail");
    false
}
fn deact_self(_d: &mut TData) {
    log("self_deact");
}
fn deact_parent(_d: &mut TData) {
    log("parent_deact");
}

/// The full-callback chip (post-`mp_map_pin_to_irq` era).
static CHIP: IrqChip<TData> = IrqChip {
    name: b"IO-APIC",
    irq_startup: Some(op_startup),
    irq_mask: Some(op_mask),
    irq_unmask: Some(op_unmask),
    irq_ack: Some(op_ack),
    irq_eoi: None,
    has_irq_mask_ack: false,
};

/// The `ioapic_chip` shape WITH `.irq_eoi` (upstream
/// `ioapic_ack_level`, io_apic.c:1858) for the `handle_fasteoi_irq`
/// cells.
static EOI_CHIP: IrqChip<TData> = IrqChip {
    name: b"IO-APIC",
    irq_startup: Some(op_startup),
    irq_mask: Some(op_mask),
    irq_unmask: Some(op_unmask),
    irq_ack: Some(op_ack),
    irq_eoi: Some(op_eoi),
    has_irq_mask_ack: false,
};

/// The `i8259A_chip` shape (i8259.c: name "XT-PIC", `.irq_mask`/
/// `.irq_disable` = `disable_8259A_irq`, `.irq_unmask` =
/// `enable_8259A_irq`, NO `.irq_startup`/`.irq_ack`/`.irq_eoi`, and
/// the `.irq_mask_ack` PRESENCE marker — the combined
/// `mask_and_ack_8259A` callback is not expressible, see
/// [`IrqChip::has_irq_mask_ack`]).
static XT_PIC: IrqChip<TData> = IrqChip {
    name: b"XT-PIC",
    irq_startup: None,
    irq_mask: Some(op_mask),
    irq_unmask: Some(op_unmask),
    irq_ack: None,
    irq_eoi: None,
    has_irq_mask_ack: true,
};

/// The `no_irq_chip` shape (dummychip.c:39-47): `.irq_startup =
/// noop_ret`, `.irq_ack = ack_bad` (modeled as the logging ack),
/// no mask/unmask.
static NO_IRQ: IrqChip<TData> = IrqChip {
    name: b"none",
    irq_startup: Some(op_startup),
    irq_mask: None,
    irq_unmask: None,
    irq_ack: Some(op_ack),
    irq_eoi: None,
    has_irq_mask_ack: false,
};

fn h_log(_irq: u32, _dev: usize) -> IrqRet {
    log("handler");
    HANDLERS.fetch_add(1, Ordering::SeqCst);
    IrqRet::Handled
}

fn h_none(_irq: u32, _dev: usize) -> IrqRet {
    IrqRet::None_
}

fn h_wakeup(_irq: u32, _dev: usize) -> IrqRet {
    IrqRet::Wakeup
}

fn fresh_action() -> &'static mut IrqAction {
    Box::leak(Box::new(IrqAction {
        handler: h_log,
        name: b"timer",
        flags: 0x15A00, // IRQF_NOBALANCING|IRQF_IRQPOLL|IRQF_TIMER
        irq: 0,
        dev_id: 0,
        next: None,
    }))
}

/// The post-`setup_default_timer_irq` era shape: started, depth 0,
/// activated, edge flow installed.
fn era_desc(chip: &'static IrqChip<TData>) -> IrqDesc<TData> {
    let mut d = IrqDesc::new(0, chip);
    d.depth = 0;
    d.state = irqd::ACTIVATED | irqd::NO_BALANCING | irqd::IRQ_STARTED;
    d.handle = Some(handle_edge_irq::<TData>);
    d
}

// ---- cells ------------------------------------------------------------

/// `handle_edge_irq` (chip.c:605-646) golden path: `ack` runs
/// BEFORE the action (the LAPIC EOI-at-entry contract,
/// vector.c:1014-1025), `IRQD_INPROGRESS` is transient, the kstat
/// and unhandled counters land.
#[test]
fn edge_flow_entry_order() {
    let _s = ser();
    drain();
    HANDLERS.store(0, Ordering::SeqCst);
    let mut d = era_desc(&CHIP);
    d.chip_data = Some(TData);
    d.action = Some(fresh_action());

    assert_eq!(handle_edge_irq::<TData>(&mut d, 0), Ok(()));
    assert_eq!(
        drain(),
        vec!["ack", "handler"],
        "chip ack must precede the handler run"
    );
    assert_eq!(HANDLERS.load(Ordering::SeqCst), 1);
    assert_eq!(d.kstat_sum(), 1, "kstat_incr_irqs_this_cpu ran");
    assert_eq!(d.state & irqd::IRQ_INPROGRESS, 0, "transient flag cleared");
    assert_eq!(d.irqs_unhandled, 0, "a HANDLED return is not unhandled");
    assert!(!d.lock_held, "the desc lock is released on return");
    assert_eq!(d.istate & istate::PENDING, 0);
}

/// The `!action` legs: `irq_can_handle_actions` sets `IRQS_PENDING`
/// (chip.c:548-557), the inner then masks-acks without running any
/// handler (chip.c:605-625).
#[test]
fn edge_no_action_masks_and_acks() {
    let _s = ser();
    drain();
    let mut d = era_desc(&CHIP);
    d.chip_data = Some(TData);
    d.action = None;

    assert_eq!(handle_edge_irq::<TData>(&mut d, 0), Ok(()));
    assert_eq!(drain(), vec!["mask", "ack"]);
    assert!(d.irq_masked(), "irqd_irq_masked after mask_irq");
    assert_ne!(d.istate & istate::PENDING, 0, "IRQS_PENDING recorded");
    assert!(!d.lock_held);
}

/// The PENDING re-enable leg (chip.c:627-635): a pending second
/// edge on a MASKED, enabled irq gets `unmask_irq` before the
/// handler re-run.
#[test]
fn edge_pending_reenable_unmasks() {
    let _s = ser();
    drain();
    HANDLERS.store(0, Ordering::SeqCst);
    let mut d = era_desc(&CHIP);
    d.chip_data = Some(TData);
    d.action = Some(fresh_action());
    // A second edge arrived while masked (hardware `PENDING` +
    // `irqd_irq_masked`, e.g. the pending loop's earlier mask).
    d.istate |= istate::PENDING;
    d.state |= irqd::IRQ_MASKED;

    assert_eq!(handle_edge_irq::<TData>(&mut d, 0), Ok(()));
    assert_eq!(
        drain(),
        vec!["ack", "unmask", "handler"],
        "unmask runs before the handler re-run (chip.c:627-637)"
    );
    assert!(!d.irq_masked(), "unmask_irq cleared the state");
    assert_eq!(
        d.istate & istate::PENDING,
        0,
        "handle_irq_event consumed it"
    );
}

/// The loud legs: `irq_can_handle_pm`'s INPROGRESS reentry
/// ([`FlowOutOfModel::PmPath`]) and desc-lock contention
/// ([`FlowOutOfModel::LockHeld`]) — never silent passes.
#[test]
fn edge_loud_legs() {
    let _s = ser();
    drain();
    let mut d = era_desc(&CHIP);
    d.chip_data = Some(TData);
    d.action = Some(fresh_action());
    d.state |= irqd::IRQ_INPROGRESS;
    assert_eq!(handle_edge_irq(&mut d, 0), Err(FlowOutOfModel::PmPath));
    assert!(drain().is_empty(), "no ops ran past the pm check");

    let mut d2 = era_desc(&CHIP);
    d2.chip_data = Some(TData);
    d2.action = Some(fresh_action());
    d2.lock_held = true;
    assert_eq!(handle_edge_irq(&mut d2, 0), Err(FlowOutOfModel::LockHeld));
    assert!(drain().is_empty());
    assert!(
        d2.lock_held,
        "a contention return leaves the held lock alone"
    );
}

/// `check_irq_resend` (resend.c:122-150) state machine — the leg
/// the golden boot depends on is the fresh `!PENDING` early
/// return `0` (no state change), and the `PENDING`-set leg is the
/// loud sw-queue boundary WITHOUT the `IRQS_REPLAY` completion bit.
#[test]
fn check_irq_resend_legs() {
    let _s = ser();
    drain();

    // Fresh (the `__setup_irq` boot leg): 0, nothing touched.
    let mut d = era_desc(&CHIP);
    assert_eq!(check_irq_resend(&mut d, false), 0);
    assert_eq!(d.istate & (istate::PENDING | istate::REPLAY), 0);

    // Level type: PENDING cleared, -EINVAL.
    let mut d = era_desc(&CHIP);
    d.state |= irqd::LEVEL;
    d.istate |= istate::PENDING;
    assert_eq!(check_irq_resend(&mut d, false), -EINVAL);
    assert_eq!(d.istate & istate::PENDING, 0);

    // REPLAY already in flight: -EBUSY, PENDING untouched.
    let mut d = era_desc(&CHIP);
    d.istate |= istate::PENDING | istate::REPLAY;
    assert_eq!(check_irq_resend(&mut d, false), -EBUSY);
    assert_ne!(d.istate & istate::PENDING, 0);

    // Edge with PENDING: bit cleared, then the unported sw-queue
    // actuation boundary; REPLAY NOT set (err != 0 upstream).
    let mut d = era_desc(&CHIP);
    d.istate |= istate::PENDING;
    assert_eq!(check_irq_resend(&mut d, false), RESEND_QUEUE_OUT_OF_MODEL);
    assert_eq!(d.istate & istate::PENDING, 0);
    assert_eq!(d.istate & istate::REPLAY, 0, "err != 0 never sets REPLAY");

    // inject=true (irq_inject_interrupt era): the PENDING check is
    // bypassed even with no pending bit.
    let mut d = era_desc(&CHIP);
    assert_eq!(check_irq_resend(&mut d, true), RESEND_QUEUE_OUT_OF_MODEL);
}

/// `irq_startup` (chip.c:274-306) on the `no_irq_chip` era shape:
/// `depth = 0`, the chip startup runs, `IRQD_IRQ_DISABLED`/
/// `IRQD_IRQ_MASKED` clear, `IRQD_IRQ_STARTED` sets, and the
/// `IRQ_RESEND` leg early-returns 0 (fresh action). The
/// already-started repeat takes the `irq_enable` leg instead.
#[test]
fn startup_and_resend_legs() {
    let _s = ser();
    drain();

    let mut d = era_desc(&NO_IRQ);
    d.state = irqd::ACTIVATED; // pre-startup: activated, not started
    d.depth = 1;
    d.state |= irqd::IRQ_DISABLED | irqd::IRQ_MASKED;
    // Chip callbacks receive the DESC (upstream's `fn(struct irq_data
    // *)` carries the whole context), so the logged `startup` leg
    // RUNS even for a desc with NULL `chip_data` (irqdesc.c:128) —
    // the callback itself decides what it needs (the era-2 signature
    // correction; the STATE transitions below are what this block
    // pins).
    let (warn, ret) = irq_startup_call(&mut d);
    assert!(!warn, "activated before startup: no WARN_ON_ONCE");
    assert_eq!(ret, 0, "noop_ret / startup_ioapic-unported: 0");
    assert_eq!(d.depth, 0, "depth reset");
    assert_eq!(d.state & (irqd::IRQ_DISABLED | irqd::IRQ_MASKED), 0);
    assert_ne!(d.state & irqd::IRQ_STARTED, 0);
    assert_eq!(drain(), vec!["startup"]);

    // The chip-data shape: the callback runs (order pin).
    let mut d = era_desc(&NO_IRQ);
    d.state = irqd::ACTIVATED;
    d.chip_data = Some(TData);
    let (_w, _r) = irq_startup_call(&mut d);
    assert_eq!(drain(), vec!["startup"]);

    // Already started → the `irq_enable` leg: unmask of a masked,
    // enabled line, no chip startup.
    let mut d = era_desc(&NO_IRQ);
    d.state |= irqd::IRQ_MASKED;
    d.chip_data = Some(TData);
    irq_startup_call(&mut d);
    // NO_IRQ has no `.irq_unmask` (upstream `.irq_enable = noop`
    // has no slot; `ioapic_chip` gets it later) — the masked state
    // stays, matching the "callback absent" upstream shape.
    assert!(drain().is_empty());
    assert!(d.irq_masked(), "a chip without .irq_unmask keeps masked");
}

/// Thin wrapper for `irq_startup` with the era constants (keeps the
/// call sites honest about the exact upstream arguments).
fn irq_startup_call(d: &mut IrqDesc<TData>) -> (bool, u32) {
    irq_core::chip::irq_startup(d, IRQ_RESEND, IRQ_START_COND)
}

/// The `kernel/irq/irqdomain.c` activate/deactivate core:
/// parent-first activation, the op-failure abort (activated NOT
/// set), the activated gate on re-entry, and the self-first
/// deactivation with the gate.
#[test]
fn domain_activate_deactivate_order() {
    let _s = ser();
    drain();

    let mut d = era_desc(&CHIP);
    d.state = 0; // pre-activation
    d.chip_data = Some(TData);
    assert!(irq_domain_activate(
        &mut d,
        Some(act_parent),
        Some(act_self)
    ));
    assert_eq!(drain(), vec!["parent_act", "self_act"]);
    assert_ne!(d.state & irqd::ACTIVATED, 0);

    // Second activate: the gate skips the ops (irqdomain.c:2007).
    assert!(irq_domain_activate(
        &mut d,
        Some(act_parent),
        Some(act_self)
    ));
    assert!(drain().is_empty(), "already-activated runs no ops");

    // Deactivate: OWN op first, parent after (irqdomain.c:1963-1976),
    // ACTIVATED cleared.
    irq_domain_deactivate(&mut d, Some(deact_self), Some(deact_parent));
    assert_eq!(drain(), vec!["self_deact", "parent_deact"]);
    assert_eq!(d.state & irqd::ACTIVATED, 0);

    // Re-deactivate: the activated gate skips (irqdomain.c:2023).
    irq_domain_deactivate(&mut d, Some(deact_self), Some(deact_parent));
    assert!(drain().is_empty());

    // Op failure aborts: parent fails → ACTIVATED never set and the
    // self op never ran (never a partial success).
    assert!(!irq_domain_activate(
        &mut d,
        Some(act_parent_fail),
        Some(act_self)
    ));
    assert_eq!(drain(), vec!["parent_act_fail"]);
    assert_eq!(d.state & irqd::ACTIVATED, 0);

    // Self fails with a good parent: still not activated.
    assert!(!irq_domain_activate(
        &mut d,
        Some(act_parent),
        Some(act_self_fail)
    ));
    assert_eq!(drain(), vec!["parent_act", "self_act_fail"]);
    assert_eq!(d.state & irqd::ACTIVATED, 0);

    // The unmapped-hierarchy shape (no ops, e.g. the vector-era
    // `irq_activate` before `mp_map_pin_to_irq`): ACTIVATED set,
    // no ops.
    assert!(irq_domain_activate(&mut d, None, None));
    assert!(drain().is_empty());
    assert_ne!(d.state & irqd::ACTIVATED, 0);
}

/// The `__setup_irq` fresh-action section (manage.c:1720-1788) as
/// `setup_default_timer_irq` consumes it: the activate leg, the
/// istate/IRQD clears, `IRQF_NOBALANCING → IRQD_NO_BALANCING` and
/// the auto-startup.
#[test]
fn setup_irq_first_action_shape() {
    let _s = ser();
    drain();

    let mut d = era_desc(&NO_IRQ);
    // Pre-state: unactivated, disabled (early_irq_init), dirty
    // istate bits a fresh request must clear.
    d.state = irqd::IRQ_DISABLED | irqd::IRQ_INPROGRESS;
    d.istate = istate::AUTODETECT | istate::SPURIOUS_DISABLED | istate::ONESHOT | istate::WAITING;
    d.action = Some(fresh_action());

    let (warn, _ret) = setup_irq_first_action(&mut d, 0x15A00, |desc| {
        irq_domain_activate::<TData>(desc, None, None)
    });
    assert!(!warn, "activated by the same section before startup");
    assert_eq!(d.state & irqd::ACTIVATED, irqd::ACTIVATED);
    assert_eq!(d.state & irqd::IRQ_INPROGRESS, 0);
    assert_eq!(d.state & irqd::NO_BALANCING, irqd::NO_BALANCING);
    assert_eq!(d.state & irqd::IRQ_STARTED, irqd::IRQ_STARTED);
    assert_eq!(d.depth, 0);
    assert_eq!(d.istate, 0, "AUTODETECT|SPURIOUS|ONESHOT|WAITING cleared");
    // chip_data is None in this era → the startup callback is the
    // upstream noop_ret (no ops); the fresh PENDING-free resend
    // returned 0 without touching istate (asserted via istate==0).
    drain();

    // The flags generalization (F.11c): a fresh action requesting
    // with IRQF_SHARED ONLY (the i8042 port-request shape) must NOT
    // gain IRQD_NO_BALANCING, and must auto-start like any fresh
    // legacy irq.
    let mut d2 = era_desc(&NO_IRQ);
    d2.depth = 1;
    d2.state = irqd::IRQ_DISABLED | irqd::IRQ_MASKED;
    d2.handle = None;
    d2.action = Some(fresh_action());
    let (warn2, _ret2) = setup_irq_first_action(&mut d2, irq_core::irqf::SHARED, |desc| {
        irq_domain_activate::<TData>(desc, None, None)
    });
    assert!(!warn2);
    assert_eq!(d2.state & irqd::ACTIVATED, irqd::ACTIVATED);
    assert_eq!(
        d2.state & irqd::NO_BALANCING,
        0,
        "SHARED must not set NO_BALANCING"
    );
    assert_eq!(d2.state & irqd::IRQ_STARTED, irqd::IRQ_STARTED);
    assert_eq!(d2.depth, 0);
    drain();
}

/// `handle_irq_event` (handle.c:199-213) +
/// `__handle_irq_event_percpu`: the chain walk, the `IRQ_WAKEUP`
/// normalization, the `irqreturn_t` OR and the `irqs_unhandled`
/// counter.
#[test]
fn handle_irq_event_chain_legs() {
    let _s = ser();
    drain();

    // Chain none→handled: the OR accumulates HANDLED; no unhandled
    // bump.
    let a2 = Box::leak(Box::new(IrqAction {
        handler: h_log,
        name: b"second",
        flags: 0,
        irq: 0,
        dev_id: 0,
        next: None,
    }));
    let a1 = Box::leak(Box::new(IrqAction {
        handler: h_none,
        name: b"first",
        flags: 0,
        irq: 0,
        dev_id: 0,
        next: Some(a2),
    }));
    let mut d = era_desc(&CHIP);
    d.action = Some(a1);
    assert_eq!(irq_core::handle::handle_irq_event(&mut d), IrqRet::Handled);
    assert_eq!(d.irqs_unhandled, 0);

    // A chain with no HANDLED return bumps `irqs_unhandled`.
    let mut d2 = era_desc(&CHIP);
    d2.action = Some(Box::leak(Box::new(IrqAction {
        handler: h_none,
        name: b"nobody",
        flags: 0,
        irq: 0,
        dev_id: 0,
        next: None,
    })));
    assert_eq!(irq_core::handle::handle_irq_event(&mut d2), IrqRet::None_);
    assert_eq!(d2.irqs_unhandled, 1);

    // IRQ_WAKEUP normalizes to HANDLED (handle.c).
    let mut d3 = era_desc(&CHIP);
    d3.action = Some(Box::leak(Box::new(IrqAction {
        handler: h_wakeup,
        name: b"w",
        flags: 0,
        irq: 0,
        dev_id: 0,
        next: None,
    })));
    assert_eq!(irq_core::handle::handle_irq_event(&mut d3), IrqRet::Handled);
    assert_eq!(d3.irqs_unhandled, 0);

    // handle_irq_event brackets IRQD_INPROGRESS across the run and
    // clears it after (transient, chip.c reentry guard relies on it).
    assert_eq!(d3.state & irqd::IRQ_INPROGRESS, 0);
}

// ---- F.7b-live-2 era-2 cells ------------------------------------------

/// `desc_set_defaults` fresh state (irqdesc.c:131-134): `depth = 1`
/// with BOTH `IRQD_IRQ_DISABLED` and `IRQD_IRQ_MASKED` set — the
/// MASKED bit is what makes the startup `unmask_irq` callback branch
/// reachable (the era-2 correction of the F.7c-era MASKED-less
/// model).
#[test]
fn fresh_desc_state_carries_masked() {
    let d = IrqDesc::new(7, &CHIP);
    assert_eq!(d.depth, 1);
    assert!(d.irq_disabled(), "IRQD_IRQ_DISABLED initial");
    assert!(d.irq_masked(), "IRQD_IRQ_MASKED initial (irqdesc.c:132)");
    assert_eq!(d.irq, 7);
    assert!(d.chip_data.is_none() && d.action.is_none() && d.handle.is_none());
}

/// The XT-PIC-shaped startup — the era-2 corrected chip timeline
/// (irqinit.c:54-74 binds `i8259A_chip` BEFORE `time_init`'s
/// `request_irq(0, …)`): `__irq_startup` (chip.c:254-272) takes the
/// NO-`.irq_startup` branch → `irq_enable` (chip.c:239-252) →
/// disabled branch → the chip has no `.irq_enable` slot →
/// `unmask_irq` → `chip->irq_unmask(&irq_data)` RUNS (the real PIC
/// port write in the payload) and `IRQD_IRQ_MASKED` clears. NO
/// `chip_data` is needed (the PIC callbacks drive `irq_data->irq`).
#[test]
fn startup_xt_pic_takes_irq_enable_unmask() {
    let _s = ser();
    drain();
    let mut d = IrqDesc::new(0, &XT_PIC); // fresh: depth 1, DISABLED|MASKED
    d.state |= irqd::ACTIVATED; // the `__setup_irq` pre-startup activate leg
    let (warn, ret) = irq_startup_call(&mut d);
    assert!(!warn, "activated before startup: no WARN_ON_ONCE");
    assert_eq!(ret, 0, "no chip startup value on this branch");
    assert_eq!(
        drain(),
        vec!["unmask"],
        "no .irq_startup ⇒ irq_enable ⇒ unmask_irq ⇒ chip .irq_unmask"
    );
    assert_eq!(d.depth, 0, "irq_startup resets depth");
    assert!(!d.irq_disabled(), "irq_enable's disabled branch cleared it");
    assert!(!d.irq_masked(), "unmask_irq cleared it in the cb branch");
    assert!(d.is_started());
    assert!(
        d.chip_data.is_none(),
        "the PIC leg needs only the irq number"
    );
}

/// `mask_ack_irq` (chip.c:420-430) reaching the upstream
/// `chip->irq_mask_ack` branch (i8259A_chip's `mask_and_ack_8259A`,
/// not expressible) is explicit out-of-model — the level flow entry
/// AND the edge flow's `!can_handle` arm both propagate
/// [`FlowOutOfModel::MaskAckCombined`] with NO silent mask/ack ops
/// and no leaked desc lock.
#[test]
fn mask_ack_combined_is_loud() {
    let _s = ser();
    drain();
    let mut d = era_desc(&XT_PIC);
    d.state = irqd::ACTIVATED | irqd::IRQ_STARTED;
    d.handle = Some(handle_level_irq::<TData>);
    d.action = Some(fresh_action());
    assert_eq!(
        handle_level_irq(&mut d, 0),
        Err(FlowOutOfModel::MaskAckCombined)
    );
    assert!(drain().is_empty(), "neither mask nor ack ran");
    assert!(!d.lock_held, "the flow released the lock on the Err path");

    // The edge flow's `!can_handle` arm sits BEHIND the pm leg
    // (which is itself always loud in this reduction), so the level
    // flow entry above is the reachable face of this gate.
    let mut d2 = era_desc(&XT_PIC);
    d2.state = irqd::ACTIVATED | irqd::IRQ_STARTED;
    d2.handle = Some(handle_edge_irq::<TData>);
    d2.action = Some(fresh_action());
    d2.state |= irqd::IRQ_INPROGRESS; // pm-leg precedes the mask_ack arm
    assert_eq!(handle_edge_irq(&mut d2, 0), Err(FlowOutOfModel::PmPath));
    assert!(drain().is_empty());
}

/// `handle_level_irq` (chip.c:689-702) on an expressible chip (the
/// ioapic shape, no `.irq_mask_ack`): mask + ack at the entry, the
/// handler, then `cond_unmask_irq`'s masked-and-enabled tail.
#[test]
fn level_flow_mask_ack_handler_unmask() {
    let _s = ser();
    drain();
    HANDLERS.store(0, Ordering::SeqCst);
    let mut d = era_desc(&CHIP);
    d.state = irqd::ACTIVATED | irqd::IRQ_STARTED;
    d.chip_data = Some(TData);
    d.handle = Some(handle_level_irq::<TData>);
    d.action = Some(fresh_action());
    assert_eq!(handle_level_irq(&mut d, 0), Ok(()));
    assert_eq!(
        drain(),
        vec!["mask", "ack", "handler", "unmask"],
        "mask_ack entry (else leg), handler, cond_unmask tail"
    );
    assert!(!d.irq_masked(), "cond_unmask_irq cleared the state");
    assert_eq!(HANDLERS.load(Ordering::SeqCst), 1);
    assert_eq!(d.kstat_sum(), 1);
    assert!(!d.lock_held);
}

/// `handle_fasteoi_irq` (chip.c:740-778) — the flow
/// `mp_register_handler` binds for LEVEL ioapic pins
/// (io_apic.c:858, the four golden 0xd overrides; bound-and-unrun
/// there, exercised HERE): NO mask at the entry (that is the level
/// flow's difference), handler, then the `cond_unmask_eoi` tail
/// runs `chip->irq_eoi` (upstream `ioapic_ack_level`); the
/// `!action` leg masks + EOI's and records `IRQS_PENDING`
/// (:757-762).
#[test]
fn fasteoi_flow_eoi_tail() {
    let _s = ser();
    drain();
    HANDLERS.store(0, Ordering::SeqCst);
    let mut d = era_desc(&EOI_CHIP);
    d.state = irqd::ACTIVATED | irqd::IRQ_STARTED;
    d.chip_data = Some(TData);
    d.handle = Some(handle_fasteoi_irq::<TData>);
    d.action = Some(fresh_action());
    assert_eq!(handle_fasteoi_irq(&mut d, 0), Ok(()));
    assert_eq!(
        drain(),
        vec!["handler", "eoi"],
        "no entry mask; EOI after the handler (non-ONESHOT)"
    );
    assert_eq!(HANDLERS.load(Ordering::SeqCst), 1);
    assert_eq!(d.kstat_sum(), 1);
    assert!(!d.irq_masked(), "non-ONESHOT fasteoi never masks here");
    assert!(!d.lock_held);

    // The `!action` arm (:757-762): mask + EOI + PENDING recorded.
    let mut d2 = era_desc(&EOI_CHIP);
    d2.state = irqd::ACTIVATED | irqd::IRQ_STARTED;
    d2.chip_data = Some(TData);
    d2.handle = Some(handle_fasteoi_irq::<TData>);
    d2.action = None;
    assert_eq!(handle_fasteoi_irq(&mut d2, 0), Ok(()));
    assert_eq!(drain(), vec!["mask", "eoi"]);
    assert_ne!(d2.istate & istate::PENDING, 0);
}
