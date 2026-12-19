//! `struct irq_desc` (`include/linux/irqdesc.h:38-66` +
//! `kernel/irq/irqdesc.c`) with its `irq_data` (`include/linux/
//! irq_types.h`/`irq.h:198-224`).

use crate::chip::IrqChip;
use crate::{irqd, KSTAT_CPUS};

/// `irqreturn_t` (include/linux/irqreturn.h): `IRQ_HANDLED`/
/// `IRQ_NONE`/`IRQ_WAKEUP`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IrqRet {
    /// `IRQ_HANDLED`.
    Handled,
    /// `IRQ_NONE`.
    None_,
    /// `IRQ_WAKEUP` (normalized to `IRQ_HANDLED` by
    /// `__handle_irq_event_percpu`, handle.c).
    Wakeup,
}

/// `struct irqaction` (include/linux/interrupt.h:90-118) reduced to
/// this era's fields; the `next` pointer keeps the real chain shape.
/// `dev_id` is modeled as an opaque `usize` token (upstream
/// `void *`).
pub struct IrqAction {
    /// `action->handler` (`irq_handler_t`).
    pub handler: fn(irq: u32, dev_id: usize) -> IrqRet,
    /// `action->name` (the `request_irq` name; `"timer"` for the
    /// golden timer action).
    pub name: &'static [u8],
    /// `action->flags` (`IRQF_*`).
    pub flags: u32,
    /// `action->irq`.
    pub irq: u32,
    /// `action->dev_id`.
    pub dev_id: usize,
    /// `action->next`.
    pub next: Option<&'static mut IrqAction>,
}

/// `irqaction->handler` return normalization
/// (`__handle_irq_event_percpu`, handle.c:
/// `if (action_ret == IRQ_WAKEUP) action_ret = IRQ_HANDLED;`).
#[must_use]
pub const fn wakeup_to_handled(ret: IrqRet) -> IrqRet {
    match ret {
        IrqRet::Wakeup => IrqRet::Handled,
        other => other,
    }
}

/// The flow handler slot (`irq_flow_handler_t` — `desc->handle_irq`)
/// for this pin's representation: `cpu` supplies the
/// `smp_processor_id()` consumed by `kstat_incr_irqs_this_cpu`, and
/// the `Result` carries the out-of-model signals (pm-leg reentry,
/// lock contention) the payload turns into sentinels. `None` models
/// the `handle_bad_irq` initial state; the x86 entry treats dispatch
/// into `None` as an explicit out-of-model event.
pub type FlowHandler<D> =
    fn(&mut IrqDesc<D>, cpu: usize) -> Result<(), crate::chip::FlowOutOfModel>;

/// One interrupt description. `D` is the chip data (upstream
/// `struct irq_data::chip_data`, `void *`).
pub struct IrqDesc<D: 'static> {
    /// `irq_data::irq` — the virtual irq number (`desc->irq`).
    pub irq: u32,
    /// `desc->istate` (`IRQS_*`).
    pub istate: u32,
    /// `desc->depth` (disable depth; `irqd_irq_disabled` is
    /// `depth > 0` via `IRQD_IRQ_DISABLED` — upstream keeps BOTH in
    /// sync, `irq_disable`/`irq_enable` maintain the flag).
    pub depth: u8,
    /// `irq_data::state_flags` (`IRQD_*`).
    pub state: u32,
    /// `desc->handle_irq`.
    pub handle: Option<FlowHandler<D>>,
    /// `irq_data::chip`.
    pub chip: &'static IrqChip<D>,
    /// `irq_data::chip_data` — the `D` payload (the ioapic
    /// `mp_chip_data` once the ioapic domain owns this irq).
    pub chip_data: Option<D>,
    /// `desc->action` — the head of the chain.
    pub action: Option<&'static mut IrqAction>,
    /// `desc->kstat_irqs` (the per-CPU array of `kstat.c`; see the
    /// module-doc representation note — 4 fixed slots).
    pub kstat_irqs: [u32; KSTAT_CPUS],
    /// `desc->irqs_unhandled` (`irqdesc.h:64`) — the
    /// `note_interrupt` spurious-detector counter advanced by the
    /// `!IRQ_HANDLED` leg of `__handle_irq_event_percpu`.
    pub irqs_unhandled: u32,
    /// The `desc->lock` `raw_spinlock` state (single-boot-thread
    /// model; see the module docs).
    pub lock_held: bool,
}

/// `IRQF_*` (include/linux/interrupt.h:31-89, pinned values).
pub mod irqf {
    /// `IRQF_TRIGGER_RISING`.
    pub const TRIGGER_RISING: u32 = 0x0000_0001;
    /// `IRQF_TRIGGER_FALLING`.
    pub const TRIGGER_FALLING: u32 = 0x0000_0002;
    /// `IRQF_TRIGGER_HIGH`.
    pub const TRIGGER_HIGH: u32 = 0x0000_0004;
    /// `IRQF_TRIGGER_LOW`.
    pub const TRIGGER_LOW: u32 = 0x0000_0008;
    /// `IRQF_SHARED`.
    pub const SHARED: u32 = 0x0000_0080;
    /// `__IRQF_TIMER`.
    pub const PRIVATE_TIMER: u32 = 0x0000_0200;
    /// `IRQF_PERCPU`.
    pub const PERCPU: u32 = 0x0000_0400;
    /// `IRQF_NOBALANCING`.
    pub const NOBALANCING: u32 = 0x0000_0800;
    /// `IRQF_IRQPOLL`.
    pub const IRQPOLL: u32 = 0x0000_1000;
    /// `IRQF_ONESHOT`.
    pub const ONESHOT: u32 = 0x0000_2000;
    /// `IRQF_NO_SUSPEND`.
    pub const NO_SUSPEND: u32 = 0x0000_4000;
    /// `IRQF_NO_THREAD`.
    pub const NO_THREAD: u32 = 0x0001_0000;
    /// `IRQF_NO_AUTOEN`.
    pub const NO_AUTOEN: u32 = 0x0008_0000;
    /// `IRQF_NO_DEBUG`.
    pub const NO_DEBUG: u32 = 0x0010_0000;
    /// `IRQF_TIMER` = `__IRQF_TIMER | IRQF_NO_SUSPEND |
    /// IRQF_NO_THREAD` (interrupt.h:90) — the `setup_default_timer_irq`
    /// request also adds `IRQF_NOBALANCING | IRQF_IRQPOLL`
    /// (arch/x86/kernel/time.c:46).
    pub const TIMER: u32 = PRIVATE_TIMER | NO_SUSPEND | NO_THREAD;
}

impl<D: 'static> IrqDesc<D> {
    /// The `early_irq_init`/`desc_set_defaults` + `init_desc` initial
    /// state of a preallocated legacy irq (`irqdesc.c:120-140`):
    /// no action, `depth = 1` with BOTH `IRQD_IRQ_DISABLED` and
    /// `IRQD_IRQ_MASKED` set (`:131-134`), the `handle_bad_irq` flow
    /// (`None` here), zeroed kstat — `chip: &no_irq_chip` is supplied
    /// by the caller's default chip table. The MASKED bit matters on
    /// the startup leg: `unmask_irq`'s early return keys on it, so
    /// the fresh `irq_startup` (check_timer-era `request_irq` shape)
    /// takes the chip `irq_unmask` callback ONLY when the desc
    /// really carries the masked state (the F.7b-live-2 era-2
    /// correction of the F.7c-era MASKED-less model).
    #[must_use]
    pub const fn new(irq: u32, chip: &'static IrqChip<D>) -> Self {
        Self {
            irq,
            istate: 0,
            depth: 1,
            state: irqd::IRQ_DISABLED | irqd::IRQ_MASKED,
            handle: None,
            chip,
            chip_data: None,
            action: None,
            kstat_irqs: [0; KSTAT_CPUS],
            irqs_unhandled: 0,
            lock_held: false,
        }
    }

    /// `irqd_irq_disabled(irqd)` (`irqd->state_flags &
    /// IRQD_IRQ_DISABLED`).
    #[must_use]
    pub fn irq_disabled(&self) -> bool {
        self.state & irqd::IRQ_DISABLED != 0
    }

    /// `irqd_irq_masked(irqd)`.
    #[must_use]
    pub fn irq_masked(&self) -> bool {
        self.state & irqd::IRQ_MASKED != 0
    }

    /// `irqd_is_activated(irqd)`.
    #[must_use]
    pub fn is_activated(&self) -> bool {
        self.state & irqd::ACTIVATED != 0
    }

    /// `irqd_is_started` (include/linux/irq.h:396-399 — the
    /// `IRQD_IRQ_STARTED` bit).
    #[must_use]
    pub fn is_started(&self) -> bool {
        self.state & irqd::IRQ_STARTED != 0
    }

    /// `irq_state_set_started(desc)` (chip.c `__irq_startup`).
    pub fn set_started(&mut self) {
        self.state |= irqd::IRQ_STARTED;
    }

    /// `kstat_incr_irqs_this_cpu(desc)` (`include/linux/irqdesc.h` →
    /// `this_cpu_inc(*desc->kstat_irqs)`).
    pub fn kstat_incr_this_cpu(&mut self, cpu: usize) {
        debug_assert!(cpu < KSTAT_CPUS);
        self.kstat_irqs[cpu] = self.kstat_irqs[cpu].wrapping_add(1);
    }

    /// The sum leg of `kstat_irqs(desc)` (`kernel/irq/proc.c:
    /// kstat_irqs`: `for_each_possible_cpu sum`), for the later
    /// `/proc/interrupts` renderer.
    #[must_use]
    pub fn kstat_sum(&self) -> u32 {
        self.kstat_irqs.iter().sum()
    }

    /// `desc->istate` set/clear/test helpers (the `IRQS_` bit ops
    /// upstream writes inline).
    pub fn istate_set(&mut self, bits: u32) {
        self.istate |= bits;
    }
    /// clear.
    pub fn istate_clr(&mut self, bits: u32) {
        self.istate &= !bits;
    }
    /// test.
    #[must_use]
    pub fn istate_has(&self, bits: u32) -> bool {
        self.istate & bits != 0
    }
}

/// Crate-local mirror of `irqd_has_set`/`irqd_set`/`irqd_clear` for
/// the `IRQD_*` bits.
pub fn irqd_has(desc_state: u32, bits: u32) -> bool {
    desc_state & bits != 0
}
/// `irqd_set`.
pub fn irqd_set(desc_state: &mut u32, bits: u32) {
    *desc_state |= bits;
}
/// `irqd_clear`.
pub fn irqd_clear(desc_state: &mut u32, bits: u32) {
    *desc_state &= !bits;
}
