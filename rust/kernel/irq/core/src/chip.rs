//! `kernel/irq/chip.c` — the flow handlers, the chip-callback
//! wrappers and the startup machinery (pinned v7.3.9).

use crate::desc::{wakeup_to_handled, IrqAction, IrqDesc, IrqRet};
use crate::handle::handle_irq_event;
use crate::{irqd, istate};

/// `struct irq_chip` (include/linux/irq.h:479-527) reduced to this
/// era's callbacks. The callbacks take the full `&mut IrqDesc<D>`
/// (the payload's `irq_data` counterpart): upstream's chip methods
/// are all `fn(struct irq_data *d)`, and `irq_data` carries BOTH the
/// irq number (`d->irq` — what `enable_8259A_irq` drives, i8259.c:92)
/// and the chip-private data (`d->chip_data` — what `mask_ioapic_irq`
/// drives) — a `fn(&mut D)` shape could express only the second half
/// and forced the (now retired) virq0-constant collapse of the PIC
/// legs. A `None` slot means `chip->cb == NULL` upstream.
pub struct IrqChip<D: 'static> {
    /// `chip->name` (`"IO-APIC"`, `"XT-PIC"`, `"none"`, …).
    pub name: &'static [u8],
    /// `chip->irq_startup` (`startup_ioapic_irq`, io_apic.c:1564).
    pub irq_startup: Option<fn(&mut IrqDesc<D>) -> u32>,
    /// `chip->irq_mask` (`mask_ioapic_irq`, io_apic.c:401;
    /// `disable_8259A_irq`, i8259.c:68).
    pub irq_mask: Option<fn(&mut IrqDesc<D>)>,
    /// `chip->irq_unmask` (`unmask_ioapic_irq`, io_apic.c:415;
    /// `enable_8259A_irq`, i8259.c:92).
    pub irq_unmask: Option<fn(&mut IrqDesc<D>)>,
    /// `chip->irq_ack` (`irq_chip_ack_parent` for `ioapic_chip`,
    /// io_apic.c:1856 — the payload chains it into the LAPIC EOI).
    pub irq_ack: Option<fn(&mut IrqDesc<D>)>,
    /// `chip->irq_eoi` (`ioapic_ack_level`, io_apic.c:1655 — level
    /// flow only; unused by the golden edge timer).
    pub irq_eoi: Option<fn(&mut IrqDesc<D>)>,
    /// PRESENCE marker for `chip->irq_mask_ack` (i8259A_chip
    /// `.irq_mask_ack = mask_and_ack_8259A`, i8259.c; init_8259A
    /// switches it to `disable_8259A_irq` in AEOI mode, i8259.c
    /// :387-392): the combined read-IRR/ISR-and-EOI callback is not
    /// expressible in this reduced struct, so it is NOT carried —
    /// this flag makes [`mask_ack_irq`] report the branch taken as
    /// out-of-model instead of silently degrading it to mask+ack.
    /// `false` for `ioapic_chip` (io_apic.c:1851-1867 — no
    /// `.irq_mask_ack`) and `no_irq_chip` (dummychip.c:39-47).
    pub has_irq_mask_ack: bool,
}

/// `mask_irq(desc)` (chip.c:432-440): the masked early-return;
/// `chip->irq_mask(&irq_data)` + `irq_state_set_masked`.
pub fn mask_irq<D: 'static>(desc: &mut IrqDesc<D>) {
    if desc.irq_masked() {
        return;
    }
    if let Some(mask) = desc.chip.irq_mask {
        mask(desc);
        desc.state |= irqd::IRQ_MASKED;
    }
}

/// `unmask_irq(desc)` (chip.c:443-453): the NOT-masked early-return;
/// `chip->irq_unmask(&irq_data)` + `irq_state_clr_masked` — the
/// masked state is cleared ONLY in the callback branch (upstream
/// text; a chip without `.irq_unmask` keeps the masked state).
pub fn unmask_irq<D: 'static>(desc: &mut IrqDesc<D>) {
    if !desc.irq_masked() {
        return;
    }
    if let Some(unmask) = desc.chip.irq_unmask {
        unmask(desc);
        desc.state &= !irqd::IRQ_MASKED;
    }
}

/// `mask_ack_irq(desc)` (chip.c:420-430): the upstream
/// `if (chip->irq_mask_ack)` branch cannot be executed here (see
/// [`IrqChip::has_irq_mask_ack`]) — reaching it is an explicit
/// out-of-model boundary, NEVER a silent mask+ack degradation; the
/// taken `else` leg is `mask_irq` + a trailing `chip->irq_ack`.
pub fn mask_ack_irq<D: 'static>(desc: &mut IrqDesc<D>) -> Result<(), FlowOutOfModel> {
    if desc.chip.has_irq_mask_ack {
        return Err(FlowOutOfModel::MaskAckCombined);
    }
    mask_irq(desc);
    if let Some(ack) = desc.chip.irq_ack {
        ack(desc);
    }
    Ok(())
}

/// `ack_irq(desc)` (chip.c:403-408).
pub fn ack_irq<D: 'static>(desc: &mut IrqDesc<D>) {
    if let Some(ack) = desc.chip.irq_ack {
        ack(desc);
    }
}

/// `irq_eoi(desc)` (chip.c:410-416).
pub fn irq_eoi<D: 'static>(desc: &mut IrqDesc<D>) {
    if let Some(eoi) = desc.chip.irq_eoi {
        eoi(desc);
    }
}

/// `irq_enable(desc)` (chip.c:239-252): the not-disabled branch is
/// `unmask_irq`; the disabled branch clears `IRQD_IRQ_DISABLED` then
/// takes `chip->irq_enable` when present — `ioapic_chip` has no
/// `.irq_enable` (io_apic.c:1851-1867), so the upstream `else` leg
/// (`unmask_irq`) is the taken one here.
pub fn irq_enable<D: 'static>(desc: &mut IrqDesc<D>) {
    if !desc.irq_disabled() {
        unmask_irq(desc);
    } else {
        desc.state &= !irqd::IRQ_DISABLED;
        unmask_irq(desc);
    }
}

/// `__irq_startup(desc)` (chip.c:254-272):
/// `WARN_ON_ONCE(!irqd_is_activated)` (the payload's out-of-model
/// boundary — reported via the `warn_not_activated` return flag,
/// never silently), `chip->irq_startup` with the
/// `IRQD_IRQ_DISABLED`/`IRQD_IRQ_MASKED` clears, else `irq_enable`;
/// then `irq_state_set_started`. Returns the chip startup value
/// (`was_pending` for `startup_ioapic_irq`).
pub fn irq_startup_core<D: 'static>(desc: &mut IrqDesc<D>) -> (bool, u32) {
    let warn_not_activated = !desc.is_activated();
    let mut ret = 0u32;
    if let Some(startup) = desc.chip.irq_startup {
        ret = startup(desc);
        desc.state &= !irqd::IRQ_DISABLED;
        desc.state &= !irqd::IRQ_MASKED;
    } else {
        irq_enable(desc);
    }
    desc.set_started();
    (warn_not_activated, ret)
}

/// `check_irq_resend(desc, inject)` (kernel/irq/resend.c:122-150)
/// for this pin. The level-type leg (`irq_settings_is_level` =
/// `IRQD_LEVEL`, settings.h:86), the `IRQS_REPLAY` leg and the
/// fresh-`!PENDING` early return (THE golden boot leg: the timer
/// `__setup_irq` reaches here with `IRQS_PENDING` clear and upstream
/// returns 0 — no state change) are exact.
///
/// `try_retrigger` (resend.c:105-116): `ioapic_chip`
/// (io_apic.c:1851-1867) and the vector chip carry no
/// `.irq_retrigger`, and the legacy hierarchy exposes none, so
/// `irq_chip_retrigger_hierarchy()` returns 0 → `!try_retrigger` is
/// always true at this pin (recorded; `irq_retrigger` has no
/// `IrqChip` slot because no instantiated chip has it). The
/// `irq_sw_resend` leg (CONFIG_HARDIRQS_SW_RESEND=y, pinned config:
/// global resend list + `irq_work` + the softirq-era tasklet replay)
/// is a RECORDED ACTUATION OBLIGATION (docs/inventory/08): it returns
/// [`RESEND_QUEUE_OUT_OF_MODEL`] WITHOUT setting `IRQS_REPLAY` and
/// the payload maps it to its sentinel — never a silently dropped
/// resend. No golden-family path reaches it (host cell
/// `check_irq_resend_fresh_zero` pins the early return that the boot
/// slice depends on).
pub fn check_irq_resend<D: 'static>(desc: &mut IrqDesc<D>, inject: bool) -> i32 {
    // "We do not resend level type interrupts." (resend.c:131-135)
    if desc.state & irqd::LEVEL != 0 {
        desc.istate &= !istate::PENDING;
        return -EINVAL;
    }
    if desc.istate_has(istate::REPLAY) {
        return -EBUSY;
    }
    if !desc.istate_has(istate::PENDING) && !inject {
        return 0;
    }
    desc.istate &= !istate::PENDING;
    // `if (!try_retrigger(desc)) err = irq_sw_resend(desc);` — see
    // the fn docs: try_retrigger is 0 here, the sw-resend queue is
    // the unported actuation leg. `err != 0` upstream means the
    // `IRQS_REPLAY` completion bit is NOT set, reproduced.
    RESEND_QUEUE_OUT_OF_MODEL
}

/// `irq_sw_resend` actuation boundary (see [`check_irq_resend`]).
pub const RESEND_QUEUE_OUT_OF_MODEL: i32 = i32::MIN;
/// `-EINVAL` (uapi asm-generic/errno.h), `check_irq_resend`'s
/// level-type return.
pub const EINVAL: i32 = 22;
/// `-EBUSY`, the `IRQS_REPLAY` return.
pub const EBUSY: i32 = 16;

/// `irq_startup(desc, resend, force)` (chip.c:274-306) — the
/// non-managed build (`__irq_startup_managed` →
/// `IRQ_STARTUP_NORMAL`, chip.c:231-236): `depth = 0`, the
/// already-started branch is `irq_enable`, otherwise the affinity
/// legs (recorded obligation — `irq_setup_affinity` needs the
/// affinity layer) and `__irq_startup`; `resend` is
/// `check_irq_resend(desc, false)` (chip.c:303 — upstream discards
/// the return, reproduced).
///
/// Returns `(warn_not_activated, chip_startup_value)`. BOTH values
/// are DISCARDED by the pinned callers (`manage.c:795` in
/// `enable_irq`, `manage.c:1771-1773` in `__setup_irq` — no error
/// path in this revision); they are surfaced for the payload's
/// out-of-model sentinels only. F.11c differential: the i8042 AUX
/// request's `startup_ioapic_irq` returns was_pending = 1 (the
/// check_aux delivery-test IRQ12 pulse edge-latches the 8259 slave
/// IRR; IMR 0xff means it is never serviced) and the golden boot
/// proceeds — the value is genuinely unobserved upstream.
pub fn irq_startup<D: 'static>(desc: &mut IrqDesc<D>, resend: bool, _force: bool) -> (bool, u32) {
    desc.depth = 0;
    let mut warn = false;
    let mut ret = 0u32;
    if desc.is_started() {
        irq_enable(desc);
    } else {
        // IRQ_STARTUP_NORMAL leg (this config's
        // __irq_startup_managed). Affinity legs: RECORDED.
        let (w, r) = irq_startup_core(desc);
        warn = w;
        ret = r;
    }
    if resend {
        // chip.c:303 `check_irq_resend(desc, false);`. The golden
        // boot leg returns 0 (fresh action, PENDING clear); the
        // PENDING-set leg is the loud sw-resend boundary (fn docs).
        let _ = check_irq_resend(desc, false);
    }
    (warn, ret)
}

/// The out-of-model signal on the flow-handler legs: the payload
/// maps it onto its `panic_model_irq_substrate` sentinel — never a
/// silent pass.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FlowOutOfModel {
    /// `irq_can_handle_pm`: INPROGRESS/WAKEUP_ARMED handling
    /// (irq_wait_on_inprogress etc.) is SMP/pm machinery
    /// (chip.c:481-546), unported at this pin.
    PmPath,
    /// `desc->lock` contention (the `guard(raw_spinlock)` leg) —
    /// impossible in the single-boot-thread model, reported loudly.
    LockHeld,
    /// `mask_ack_irq` reached on a chip carrying
    /// `chip->irq_mask_ack` (see [`IrqChip::has_irq_mask_ack`]) —
    /// the combined `mask_and_ack_8259A` read-IRR/ISR + EOI callback
    /// is unported, so the branch is refused, never degraded.
    MaskAckCombined,
}

/// `irq_can_handle_pm(desc)` (chip.c:481-546) for this pin: the
/// INPROGRESS/WAKEUP_ARMED/POLL legs are SMP/pm machinery — with
/// none of those bits ever set, the function reduces to `true`. The
/// bits are still CHECKED, so a genuine in-progress reentry is
/// reported loudly instead of handled twice.
fn irq_can_handle_pm<D>(desc: &IrqDesc<D>) -> Result<bool, FlowOutOfModel> {
    if desc.state & (irqd::IRQ_INPROGRESS | irqd::WAKEUP_ARMED) == 0 {
        return Ok(true);
    }
    // In-progress or wakeup-armed handling (irq_wait_on_inprogress
    // etc.) is SMP/pm machinery — explicit out-of-model here.
    Err(FlowOutOfModel::PmPath)
}

/// `irq_can_handle_actions(desc)` (chip.c:548-557): clears
/// `IRQS_REPLAY|IRQS_WAITING`; `!action || irqd_irq_disabled` → set
/// `IRQS_PENDING`, false.
fn irq_can_handle_actions<D>(desc: &mut IrqDesc<D>) -> bool {
    desc.istate &= !(istate::REPLAY | istate::WAITING);
    if desc.action.is_none() || desc.irq_disabled() {
        desc.istate |= istate::PENDING;
        return false;
    }
    true
}

/// `irq_can_handle(desc)` (chip.c:559-566). The `Err(())` carries
/// the pm-leg out-of-model signal through the payload's sentinel.
pub fn irq_can_handle<D: 'static>(desc: &mut IrqDesc<D>) -> Result<bool, FlowOutOfModel> {
    if !irq_can_handle_pm(desc)? {
        return Ok(false);
    }
    Ok(irq_can_handle_actions(desc))
}

/// `handle_edge_irq(desc)` (chip.c:605-646) — THE golden timer flow
/// (edge pin 2 via `ioapic_chip`). `cpu` is the
/// `smp_processor_id()` for the kstat leg (the payload passes 0; the
/// per-cpu representation is recorded).
///
/// Returns `Err(())` for the pm-leg out-of-model case (never taken
/// in the golden family) — the payload turns it into its sentinel.
pub fn handle_edge_irq<D: 'static>(
    desc: &mut IrqDesc<D>,
    cpu: usize,
) -> Result<(), FlowOutOfModel> {
    // `guard(raw_spinlock)(&desc->lock)` — single-boot-thread model:
    // the acquire leg reports held-lock contention loudly.
    if desc.lock_held {
        return Err(FlowOutOfModel::LockHeld);
    }
    desc.lock_held = true;

    let outcome = handle_edge_irq_inner(desc, cpu);

    desc.lock_held = false;
    outcome
}

fn handle_edge_irq_inner<D: 'static>(
    desc: &mut IrqDesc<D>,
    cpu: usize,
) -> Result<(), FlowOutOfModel> {
    if !irq_can_handle(desc)? {
        desc.istate |= istate::PENDING;
        mask_ack_irq(desc)?;
        return Ok(());
    }

    desc.kstat_incr_this_cpu(cpu);

    // Start handling the irq (LAPIC EOI via the parent-ack chain
    // happens HERE for edge, at handler entry — vector.c:1014-1025).
    ack_irq(desc);

    loop {
        if desc.action.is_none() {
            // `mask_irq(desc); return;` — the locked-guard return.
            mask_irq(desc);
            return Ok(());
        }

        // PENDING re-enable leg: a second edge arrived while
        // handling; unmask if it was masked and not disabled.
        if desc.istate_has(istate::PENDING) && !desc.irq_disabled() && desc.irq_masked() {
            unmask_irq(desc);
        }

        handle_irq_event(desc);

        // `} while ((desc->istate & IRQS_PENDING) &&
        // !irqd_irq_disabled(&desc->irq_data));`
        if !(desc.istate_has(istate::PENDING) && !desc.irq_disabled()) {
            return Ok(());
        }
    }
}

/// `cond_unmask_irq(desc)` (chip.c:666-681) — the level-flow tail.
fn cond_unmask_irq<D: 'static>(desc: &mut IrqDesc<D>) {
    // `!irqd_irq_disabled && irqd_irq_masked && !desc->threads_-
    // oneshot` — threaded handling is a later era (no threaded
    // actions at this pin: `threads_oneshot` is structurally 0).
    if !desc.irq_disabled() && desc.irq_masked() {
        unmask_irq(desc);
    }
}

/// `handle_level_irq(desc)` (chip.c:689-702) — the flow `init_ISA_-
/// irqs` (irqinit.c:52-73) binds to EVERY legacy desc at init_IRQ
/// (and `native_init_IRQ`'s vector prefill pairs with it); the ioapic
/// era rebinds level pins through `mp_register_handler` only for
/// `level → handle_fasteoi_irq` (io_apic.c:845-859), so this handler
/// survives on the ioapic family for the UNMAPPED descs (the
/// cascade irq2 on the golden family — never dispatched: its PIC
/// source never fires an LVT delivery). Bound-and-unrun is the
/// golden fact here (FEXPR `traploop irq=2 chip=XT-PIC`), so the
/// flow body is ported complete and correct, never exercised.
pub fn handle_level_irq<D: 'static>(
    desc: &mut IrqDesc<D>,
    cpu: usize,
) -> Result<(), FlowOutOfModel> {
    if desc.lock_held {
        return Err(FlowOutOfModel::LockHeld);
    }
    desc.lock_held = true;
    let outcome = handle_level_irq_inner(desc, cpu);
    desc.lock_held = false;
    outcome
}

fn handle_level_irq_inner<D: 'static>(
    desc: &mut IrqDesc<D>,
    cpu: usize,
) -> Result<(), FlowOutOfModel> {
    mask_ack_irq(desc)?; // :692
    if !irq_can_handle(desc)? {
        return Ok(()); // :694-695
    }
    desc.kstat_incr_this_cpu(cpu); // :697
    handle_irq_event(desc); // :698
    cond_unmask_irq(desc); // :700
    Ok(())
}

/// `handle_fasteoi_irq(desc)` (chip.c:740-778) — the flow
/// `mp_register_handler` binds to the LEVEL-triggered ioapic pins
/// (`hdl = fasteoi ? handle_fasteoi_irq : handle_edge_irq`,
/// io_apic.c:845-859). Golden q35 binds it to the four LEVEL
/// overrides (ISA 5/9/10/11, MADT flags 0xd); the flow never runs on
/// the boot family because their RTEs stay masked from
/// `clear_IO_APIC` through the era (never programmed with a vector
/// before device activation). Ported complete for the binding; the
/// `cond_eoi_irq`/`cond_unmask_eoi_irq` `chip->irq_eoi` dereferences
/// are `irq_eoi`-guarded (upstream guarantees non-NULL for
/// fasteoi-bound chips — `ioapic_chip.irq_eoi = ioapic_ack_level`,
/// io_apic.c:1858; the payload binds the slot or refuses the flow).
pub fn handle_fasteoi_irq<D: 'static>(
    desc: &mut IrqDesc<D>,
    cpu: usize,
) -> Result<(), FlowOutOfModel> {
    if desc.lock_held {
        return Err(FlowOutOfModel::LockHeld);
    }
    desc.lock_held = true;
    let outcome = handle_fasteoi_irq_inner(desc, cpu);
    desc.lock_held = false;
    outcome
}

fn handle_fasteoi_irq_inner<D: 'static>(
    desc: &mut IrqDesc<D>,
    cpu: usize,
) -> Result<(), FlowOutOfModel> {
    // :751-756 the pm-race arm — irq_can_handle_pm's out-of-model
    // legs (INPROGRESS/WAKEUP_ARMED) never set here; the crate
    // reports them loudly (mirroring handle_edge_irq's treatment),
    // so the resend-when-in-progress + cond_eoi arm below is
    // reached only via the legitimate `!action || disabled` path.
    if !irq_can_handle_pm(desc)? {
        if desc.state & irqd::RESEND_WHEN_IN_PROGRESS != 0 {
            desc.istate |= istate::PENDING;
        }
        irq_eoi(desc); // cond_eoi_irq (:754)
        return Ok(());
    }

    if !irq_can_handle_actions(desc) {
        // :758-762
        mask_irq(desc);
        irq_eoi(desc);
        return Ok(());
    }

    desc.kstat_incr_this_cpu(cpu); // :764
    if desc.istate_has(istate::ONESHOT) {
        // :765-766
        mask_irq(desc);
    }

    handle_irq_event(desc); // :768

    // :770 cond_unmask_eoi_irq(desc, chip) (:704-723, reduced:
    // no threaded actions at this pin → threads_oneshot ≡ 0, no
    // IRQCHIP_EOI_THREADED/IRQCHIP_EOI_IF_HANDLED flags on
    // ioapic_chip).
    if desc.istate_has(istate::ONESHOT) {
        if !desc.irq_disabled() && desc.irq_masked() {
            irq_eoi(desc);
            unmask_irq(desc);
        } else {
            irq_eoi(desc);
        }
    } else {
        irq_eoi(desc);
    }

    // :775-776 the resend tail.
    if desc.istate_has(istate::PENDING) {
        check_irq_resend(desc, false);
    }
    Ok(())
}

/// The action chain walk helper (upstream
/// `for_each_action_of_desc`). Collects into a local vector-free
/// loop over the `next` pointers.
pub fn action_ret_or(actions: Option<&mut IrqAction>) -> IrqRet {
    // IRQ_NONE is the identity for the `|=` accumulation of
    // irqreturn_t (handle.c: IRQ_HANDLED dominates).
    let mut retval = IrqRet::None_;
    let mut action = actions;
    while let Some(a) = action {
        let mut action_ret = (a.handler)(a.irq, a.dev_id);
        action_ret = wakeup_to_handled(action_ret);
        retval = combine(retval, action_ret);
        action = a.next.as_deref_mut();
    }
    retval
}

/// `retval |= action_ret` for `irqreturn_t` (handle.c):
/// HANDLED > NONE in the OR accumulation (`IRQ_HANDLED = 1`,
/// `IRQ_NONE = 0`, handle.c tests `retval & IRQ_HANDLED`).
#[must_use]
pub const fn combine(a: IrqRet, b: IrqRet) -> IrqRet {
    match (a, b) {
        (IrqRet::Handled, _) | (_, IrqRet::Handled) => IrqRet::Handled,
        _ => IrqRet::None_,
    }
}
