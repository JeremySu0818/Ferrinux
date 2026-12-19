// SPDX-License-Identifier: GPL-2.0
//! Ferrinux generic IRQ layer — the `kernel/irq` subset the first
//! live-interrupt era (F.7c) executes; pinned v7.3.9.
//!
//! Mirrors, at the upstream file boundaries:
//! * `include/linux/irqdesc.h` + `kernel/irq/irqdesc.c` —
//!   [`desc::IrqDesc`] and the state flags (the `IRQS_*` of
//!   `include/linux/irq.h:284-301` and the `IRQD_*` of
//!   `kernel/irq/internals.h:83-103`);
//! * `kernel/irq/chip.c` — the flow handlers ([`chip::handle_edge_irq`]
//!   with `irq_can_handle{,_actions}` — the
//!   `irq_can_handle_pm` legs are SMP-affinity-wait machinery,
//!   recorded), `mask_irq`/`unmask_irq`/`mask_ack_irq`/`irq_eoi`,
//!   `irq_startup`/`__irq_startup`/`irq_enable` and the
//!   activate/deactivate core ordering of `kernel/irq/irqdomain.c`;
//! * `kernel/irq/handle.c` — [`handle::handle_irq_event`] and the
//!   action loop of `__handle_irq_event_percpu` (the `note_interrupt`
//!   spurious-detection state machine is a recorded obligation;
//!   the `irqs_unhandled` counter leg is implemented);
//! * `kernel/irq/manage.c` — the FIRST-ACTION section of
//!   `__setup_irq` ([`manage::setup_irq_first_action`]: action link,
//!   the `IRQF_NOBALANCING`/`IRQF_TIMER` flag effects, `irq_activate`
//!   + `irq_startup(IRQ_RESEND, IRQ_START_COND)`);
//! * `kernel/irq/kstat.c` — the per-desc `kstat_irqs` counters
//!   ([`desc::IrqDesc::kstat_incr_this_cpu`]).
//!
//! # Representation deviations (recorded)
//!
//! * The chip-data payload is the generic parameter `D` (upstream
//!   `void *chip_data` + per-driver container casts); the chip
//!   callbacks are `fn(&mut D)` pointers, and the x86 glue supplies
//!   the hardware access the same way upstream reaches the global
//!   fixmap accessors.
//! * `desc->action` is a real chain of `&'static mut IrqAction`
//!   (upstream `struct irqaction *next`); the `irqaction` thread/
//!   affinity/devres fields of `manage.c` are outside this era.
//! * `raw_spinlock` guards are single-boot-thread state machines: the
//!   `desc.lock` acquire leg asserts the uncontended case and reports
//!   contention loudly, never a silent pass.
//! * `kstat_irqs` is a fixed 4-slot array (the pinned golden family's
//!   CPU count) in place of `__kstat_irqs` per-CPU flex arrays.
//! * `handle_bad_irq` (the pre-startup handler) is the `None` flow
//!   handler: dispatch on a `None` handler is the caller's explicit
//!   out-of-model path, never a silent return.
#![no_std]

pub mod chip;
pub mod desc;
pub mod handle;
pub mod manage;

pub use chip::IrqChip;
pub use desc::{irqf, FlowHandler, IrqAction, IrqDesc, IrqRet};

/// The pinned golden family's CPU count (`rcu_task_cpu_ids=4`,
/// `smp=4`) — the `kstat_irqs` slot bound (see the module docs).
pub const KSTAT_CPUS: usize = 4;

/// `desc->istate` bits (`enum` in kernel/irq/internals.h:69-81,
/// pinned v7.3.9 — note this baseline moved the `IRQS_*` set from
/// `irqdesc.h` into the internals enum with these values).
pub mod istate {
    /// `IRQS_AUTODETECT`.
    pub const AUTODETECT: u32 = 0x0000_0001;
    /// `IRQS_SPURIOUS_DISABLED`.
    pub const SPURIOUS_DISABLED: u32 = 0x0000_0002;
    /// `IRQS_POLL_INPROGRESS` (unused at this pin).
    pub const POLL_INPROGRESS: u32 = 0x0000_0008;
    /// `IRQS_ONESHOT` (unused at this pin).
    pub const ONESHOT: u32 = 0x0000_0020;
    /// `IRQS_REPLAY`.
    pub const REPLAY: u32 = 0x0000_0040;
    /// `IRQS_WAITING`.
    pub const WAITING: u32 = 0x0000_0080;
    /// `IRQS_PENDING`.
    pub const PENDING: u32 = 0x0000_0200;
    /// `IRQS_SUSPENDED`.
    pub const SUSPENDED: u32 = 0x0000_0800;
    /// `IRQS_TIMINGS` (unused at this pin).
    pub const TIMINGS: u32 = 0x0000_1000;
    /// `IRQS_NMI` (unused at this pin).
    pub const NMI: u32 = 0x0000_2000;
    /// `IRQS_SYSFS` (unused at this pin).
    pub const SYSFS: u32 = 0x0000_4000;
}

/// `irq_data` `state_use_accessors` bits (`enum` in
/// include/linux/irq.h:236-262, pinned v7.3.9).
pub mod irqd {
    /// `IRQD_TRIGGER_MASK`.
    pub const TRIGGER_MASK: u32 = 0xf;
    /// `IRQD_SETAFFINITY_PENDING`.
    pub const SETAFFINITY_PENDING: u32 = 1 << 8;
    /// `IRQD_ACTIVATED`.
    pub const ACTIVATED: u32 = 1 << 9;
    /// `IRQD_NO_BALANCING`.
    pub const NO_BALANCING: u32 = 1 << 10;
    /// `IRQD_PER_CPU`.
    pub const PER_CPU: u32 = 1 << 11;
    /// `IRQD_AFFINITY_SET`.
    pub const AFFINITY_SET: u32 = 1 << 12;
    /// `IRQD_LEVEL`.
    pub const LEVEL: u32 = 1 << 13;
    /// `IRQD_WAKEUP_STATE`.
    pub const WAKEUP_STATE: u32 = 1 << 14;
    /// `IRQD_IRQ_DISABLED`.
    pub const IRQ_DISABLED: u32 = 1 << 16;
    /// `IRQD_IRQ_MASKED`.
    pub const IRQ_MASKED: u32 = 1 << 17;
    /// `IRQD_IRQ_INPROGRESS`.
    pub const IRQ_INPROGRESS: u32 = 1 << 18;
    /// `IRQD_WAKEUP_ARMED` (unused at this pin).
    pub const WAKEUP_ARMED: u32 = 1 << 19;
    /// `IRQD_FORWARDED_TO_VCPU` (unused at this pin).
    pub const FORWARDED_TO_VCPU: u32 = 1 << 20;
    /// `IRQD_AFFINITY_MANAGED` (unused at this pin).
    pub const AFFINITY_MANAGED: u32 = 1 << 21;
    /// `IRQD_IRQ_STARTED`.
    pub const IRQ_STARTED: u32 = 1 << 22;
    /// `IRQD_MANAGED_SHUTDOWN` (unused at this pin).
    pub const MANAGED_SHUTDOWN: u32 = 1 << 23;
    /// `IRQD_SINGLE_TARGET`.
    pub const SINGLE_TARGET: u32 = 1 << 24;
    /// `IRQD_DEFAULT_TRIGGER_SET`.
    pub const DEFAULT_TRIGGER_SET: u32 = 1 << 25;
    /// `IRQD_CAN_RESERVE`.
    pub const CAN_RESERVE: u32 = 1 << 26;
    /// `IRQD_HANDLE_ENFORCE_IRQCTX` (unused at this pin).
    pub const HANDLE_ENFORCE_IRQCTX: u32 = 1 << 27;
    /// `IRQD_AFFINITY_ON_ACTIVATE`.
    pub const AFFINITY_ON_ACTIVATE: u32 = 1 << 28;
    /// `IRQD_IRQ_ENABLED_ON_SUSPEND` (unused at this pin).
    pub const IRQ_ENABLED_ON_SUSPEND: u32 = 1 << 29;
    /// `IRQD_RESEND_WHEN_IN_PROGRESS` (unused at this pin).
    pub const RESEND_WHEN_IN_PROGRESS: u32 = 1 << 30;
}

/// `IRQ_RESEND`/`IRQ_NORESEND`/`IRQ_START_FORCE`/`IRQ_START_COND`
/// (kernel/irq/internals.h:83-90).
pub const IRQ_RESEND: bool = true;
/// `IRQ_NORESEND`.
pub const IRQ_NORESEND: bool = false;
/// `IRQ_START_FORCE`.
pub const IRQ_START_FORCE: bool = true;
/// `IRQ_START_COND`.
pub const IRQ_START_COND: bool = false;
