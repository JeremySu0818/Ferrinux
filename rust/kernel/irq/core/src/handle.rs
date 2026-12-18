//! `kernel/irq/handle.c` — `handle_irq_event` and the action loop of
//! `__handle_irq_event_percpu` (pinned v7.3.9).

use crate::chip::combine;
use crate::desc::{wakeup_to_handled, IrqDesc, IrqRet};
use crate::{istate, irqd};

/// `handle_irq_event(desc)` (handle.c:199-213): clear
/// `IRQS_PENDING`; set `IRQD_IRQ_INPROGRESS`; (the raw-spinlock
/// release/re-acquire around the handler run is the single-thread
/// no-op, recorded); run [`__handle_irq_event_percpu`]; clear
/// `IRQD_IRQ_INPROGRESS`; return the accumulated `irqreturn_t`.
pub fn handle_irq_event<D: 'static>(desc: &mut IrqDesc<D>) -> IrqRet {
    desc.istate &= !istate::PENDING;
    desc.state |= irqd::IRQ_INPROGRESS;

    let ret = __handle_irq_event_percpu(desc);

    desc.state &= !irqd::IRQ_INPROGRESS;
    ret
}

/// `__handle_irq_event_percpu(desc)` (handle.c:139-197): walk
/// `desc->action`, call each `action->handler(action->irq,
/// action->dev_id)`, normalize `IRQ_WAKEUP → IRQ_HANDLED`, OR the
/// returns; on the `!handled` path advance
/// `desc->irqs_unhandled`.
///
/// The `trace_irq_handler_entry/exit` lines and the
/// `note_interrupt()` spurious-detection state machine (the
/// `irq_notice` window, "irq N: nobody cared" masking) are RECORDED
/// OBLIGATIONS (docs/inventory/08); the `irqs_unhandled` counter
/// leg IS the visible part of `note_interrupt` at this pin and is
/// implemented.
fn __handle_irq_event_percpu<D: 'static>(desc: &mut IrqDesc<D>) -> IrqRet {
    let mut retval = IrqRet::None_;
    let mut action = desc.action.as_deref_mut();
    while let Some(a) = action {
        let action_ret = wakeup_to_handled((a.handler)(a.irq, a.dev_id));
        retval = combine(retval, action_ret);
        action = a.next.as_deref_mut();
    }

    if retval != IrqRet::Handled {
        // handle.c: `desc->irqs_unhandled++` sits in the note path
        // (note_interrupt advances it per unhandled return).
        desc.irqs_unhandled = desc.irqs_unhandled.wrapping_add(1);
    }
    retval
}
