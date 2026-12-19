//! `kernel/irq/manage.c` — the FIRST-ACTION section of `__setup_irq`
//! (pinned v7.3.9, the `!shared` fresh-action path around
//! manage.c:1720-1788) plus the `kernel/irq/irqdomain.c`
//! activate/deactivate core (irqdomain.c:1978-2029).

use crate::chip::irq_startup;
use crate::desc::IrqDesc;
use crate::irqd;
use crate::istate;

/// The `irq_activate(desc)` leg (chip.c:292-299 →
/// `irq_domain_activate_irq(d, false)`, irqdomain.c:2007-2015) for
/// a non-managed irq.
///
/// The domain ops are supplied by the caller (upstream
/// `domain->ops->activate` lives with the domain driver): this core
/// owns the `irqd_is_activated` gate, the parent-first recursion
/// order, the skip of both ops when no hierarchy is mapped yet
/// (`if (irqd->domain)` — the legacy pre-`mp_map_pin_to_irq` state),
/// and the `irqd_set_activated` completion. A failing op aborts the
/// activation (the activated flag is NOT set — never a partial
/// success).
pub fn irq_domain_activate<D: 'static>(
    desc: &mut IrqDesc<D>,
    parent_op: Option<fn(&mut D) -> bool>,
    self_op: Option<fn(&mut D) -> bool>,
) -> bool {
    if !desc.is_activated() && desc.chip_data.is_some() {
        // `__irq_domain_activate_irq` (irqdomain.c:1978-1997):
        // parent data first (the vector domain — the legacy
        // fixed-assignment op, a state-checked no-op for
        // already-configured vectors), then this domain's op
        // (`mp_irqdomain_activate` → `ioapic_configure_entry`).
        if let Some(op) = parent_op {
            let ok = match desc.chip_data.as_mut() {
                Some(data) => op(data),
                None => true,
            };
            if !ok {
                return false;
            }
        }
        if let Some(op) = self_op {
            let ok = match desc.chip_data.as_mut() {
                Some(data) => op(data),
                None => true,
            };
            if !ok {
                return false;
            }
        }
    }
    desc.state |= irqd::ACTIVATED;
    true
}

/// `irq_domain_deactivate_irq(irq_data)` (irqdomain.c:2023-2029):
/// only when activated — `__irq_domain_deactivate_irq`
/// (irqdomain.c:1963-1976) runs the OWN domain op first
/// (`mp_irqdomain_deactivate` → `ioapic_mask_entry`), then the
/// parent's (the vector domain: a no-op for fixed-assigned legacy
/// irqs, vector.c:381-389), then clears `IRQD_ACTIVATED`.
pub fn irq_domain_deactivate<D: 'static>(
    desc: &mut IrqDesc<D>,
    self_op: Option<fn(&mut D)>,
    parent_op: Option<fn(&mut D)>,
) {
    if desc.is_activated() {
        if let Some(op) = self_op {
            if let Some(data) = desc.chip_data.as_mut() {
                op(data);
            }
        }
        if let Some(op) = parent_op {
            if let Some(data) = desc.chip_data.as_mut() {
                op(data);
            }
        }
        desc.state &= !irqd::ACTIVATED;
    }
}

/// The `__setup_irq` fresh-action section (`!shared` arm,
/// manage.c:1722-1788) consumed by `setup_default_timer_irq` and the
/// i8042 port requests: `irq_activate`; clear `IRQS_AUTODETECT|
/// SPURIOUS_DISABLED|ONESHOT|WAITING`; `irqd_clear(
/// IRQ_INPROGRESS)`; the per-flag legs of `new->flags` (currently
/// only `IRQF_NOBALANCING → irqd_set(NO_BALANCING)`
/// manage.c:1765-1769 — `IRQF_TRIGGER_MASK` selects
/// `__irq_set_trigger` and `IRQF_ONESHOT`/`IRQF_PERCPU` mark their
/// own state: none of those are set by the golden-era requesters, so
/// reaching them here is out of model and panics); then
/// `irq_startup(desc, IRQ_RESEND, IRQ_START_COND)` (auto-enable:
/// `irq_settings_can_autoenable` is true for a fresh legacy irq —
/// the `else` `depth = 1` leg is not taken).
///
/// `resend`/`force` use the upstream constants; the `force`
/// (`IRQ_START_COND`) value is inert in this config
/// (`__irq_startup_managed` → `IRQ_STARTUP_NORMAL`).
///
/// Returns `(warn_not_activated, chip_startup_value)`.
pub fn setup_irq_first_action<D: 'static>(
    desc: &mut IrqDesc<D>,
    flags: u32,
    activate: impl FnOnce(&mut IrqDesc<D>) -> bool,
) -> (bool, u32) {
    if !activate(desc) {
        // `goto out_unlock` with the error — the payload's
        // out-of-model boundary (activation of the timer irq cannot
        // fail in the golden family).
        panic!("irq_activate failed for a fresh action (out of model)");
    }

    desc.istate &=
        !(istate::AUTODETECT | istate::SPURIOUS_DISABLED | istate::ONESHOT | istate::WAITING);
    desc.state &= !irqd::IRQ_INPROGRESS;

    // The per-flag legs of `new->flags` (manage.c:1724-1769). None
    // of the golden-era requesters (timer:
    // NOBALANCING|IRQPOLL|TIMER; i8042: SHARED) exercise the trigger,
    // PERCPU or NO_AUTOEN arms — reaching them is an explicit
    // out-of-model boundary, never a silent skip:
    if flags
        & (crate::irqf::TRIGGER_RISING
            | crate::irqf::TRIGGER_FALLING
            | crate::irqf::TRIGGER_HIGH
            | crate::irqf::TRIGGER_LOW)
        != 0
    {
        panic!("IRQF_TRIGGER_MASK fresh-action `__irq_set_trigger` leg (out of model)");
    }
    if flags & crate::irqf::PERCPU != 0 {
        panic!("IRQF_PERCPU fresh-action leg (out of model)");
    }
    if flags & crate::irqf::NO_AUTOEN != 0 {
        panic!("IRQF_NO_AUTOEN fresh-action leg (out of model)");
    }
    // `IRQF_ONESHOT → desc->istate |= IRQS_ONESHOT` (:1761-1762).
    if flags & crate::irqf::ONESHOT != 0 {
        desc.istate |= istate::ONESHOT;
    }
    // "Exclude IRQ from balancing if requested" (:1765-1769):
    // NOBALANCING → IRQD_NO_BALANCING. IRQF_TIMER's own
    // `irq_settings_set_no_debug`/NO_SUSPEND legs (irqd / istate
    // markers) are handled by the caller passing the flags it
    // registered with — see x86-time's `setup_default_timer_irq`.
    if flags & crate::irqf::NOBALANCING != 0 {
        desc.state |= irqd::NO_BALANCING;
    }

    irq_startup(desc, crate::IRQ_RESEND, crate::IRQ_START_COND)
}
