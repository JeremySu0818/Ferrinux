// SPDX-License-Identifier: GPL-2.0
//! Ferrinux x86 legacy timer glue — `arch/x86/kernel/time.c`
//! (pinned v7.3.9): the `global_clock_event` static (:26 extern
//! here, defined :`struct clock_event_device *global_clock_event` in
//! the upstream file), `timer_interrupt` (:37-41),
//! `setup_default_timer_irq`'s flag constant (:43-54) and the
//! `hpet_time_init` orchestration shape (:57-65).
//!
//! # Scope at F.7c
//!
//! `setup_default_timer_irq`'s `request_irq` EXECUTION needs the
//! descriptor registry, which is payload state (the entry orchestrates
//! `irq_core::manage::setup_irq_first_action` with this crate's
//! [`TIMER_IRQ_FLAGS`] and [`timer_interrupt`]); `hpet_time_init`
//! orchestration is provided as [`hpet_time_init_shape`] over injected
//! steps. `pit_timer_init` (the PIT clockevent fallback,
//! `arch/x86/kernel/i8253.c`) is a RECORDED obligation — on the
//! golden family `hpet_enable()` succeeds and the fallback is never
//! taken; the payload guards it with an explicit sentinel rather than
//! a fake PIT clockevent.
//!
//! # Representation deviations (recorded)
//!
//! * Upstream `timer_interrupt` dereferences `global_clock_event`
//!   unconditionally (NULL would be a host fault); here a NULL slot
//!   is an explicit `false` return the payload maps to its sentinel
//!   — equally loud, no silent success.
//! * `dev_id` is the era's `void *`-as-token (irq-core convention).
#![no_std]

pub mod rtc;

use clockevents::ClockEventDevice;
use irq_core::desc::IrqRet;

/// `global_clock_event` (arch/x86/kernel/time.c:26 extern — the
/// definition; written by `hpet_legacy_clockevent_register`
/// (hpet.c:466) / `lapic` clockevent eras, read by `check_timer`
/// (io_apic.c:2046) and `timer_interrupt`).
pub static mut GLOBAL_CLOCK_EVENT: *mut ClockEventDevice = core::ptr::null_mut();
/// `hpet_legacy_int_enabled` (hpet.c:70) — stored by the payload's
/// hpet window via [`enable_legacy_int_state`].
static mut HPET_LEGACY_INT_ENABLED: bool = false;

/// Install `global_clock_event` (upstream's `global_clock_event =
/// &hc->evt` at hpet.c:466).
///
/// # Safety
///
/// `dev` must remain live for the era (a static device, like the
/// upstream `hpet_clockevents` static).
pub unsafe fn set_global_clock_event(dev: *mut ClockEventDevice) {
    // SAFETY: caller contract (upstream stores a static device
    // address into a file-scope pointer).
    unsafe {
        GLOBAL_CLOCK_EVENT = dev;
    }
}

/// `global_clock_event` read (the `check_timer`
/// `if (!global_clock_event) return;` gate and later eras).
#[must_use]
pub fn global_clock_event_is_null() -> bool {
    // SAFETY: file-scope static pointer; single boot CPU.
    unsafe { GLOBAL_CLOCK_EVENT.is_null() }
}

/// Record `hpet_legacy_int_enabled = true` (the state transition of
/// `hpet_enable_legacy_int`).
pub fn enable_legacy_int_state() {
    // SAFETY: file-scope static bool; single boot CPU.
    unsafe {
        HPET_LEGACY_INT_ENABLED = true;
    }
}

/// `is_hpet_enabled()` (hpet.c:139-142) reduced to the flag leg
/// (capability is the caller's — `is_hpet_capable`).
#[must_use]
pub fn hpet_legacy_int_enabled() -> bool {
    // SAFETY: file-scope static bool; single boot CPU.
    unsafe { HPET_LEGACY_INT_ENABLED }
}

/// `setup_default_timer_irq`'s flag set (time.c:45):
/// `IRQF_NOBALANCING | IRQF_IRQPOLL | IRQF_TIMER`. The `IRQF_*`
/// constants live with irq-core (include/linux/interrupt.h:31-90).
pub const TIMER_IRQ_FLAGS: u32 =
    irq_core::desc::irqf::NOBALANCING | irq_core::desc::irqf::IRQPOLL | irq_core::desc::irqf::TIMER;

/// `timer_interrupt(irq, dev_id)` (time.c:37-41):
/// `global_clock_event->event_handler(global_clock_event);
/// return IRQ_HANDLED;`. Returns `false` for the NULL-slot
/// out-of-model condition (see module docs) instead of the upstream
/// host fault.
pub fn timer_interrupt(irq: u32, _dev_id: usize) -> IrqRet {
    // SAFETY: file-scope static pointer to a live static device
    // (upstream invariant; every era writer stores a static).
    let dev = unsafe { GLOBAL_CLOCK_EVENT };
    if dev.is_null() {
        // Upstream would fault; the payload maps this to its
        // sentinel (explicit out-of-model, never a silent HANDLED).
        return IrqRet::None_;
    }
    // SAFETY: as above.
    let handler = unsafe { (*dev).event_handler };
    if let Some(h) = handler {
        // `global_clock_event->event_handler(global_clock_event)`
        // — the real handler call; `h` receives the device.
        // SAFETY: `dev` is live for the era (module docs).
        unsafe { h(&mut *dev) };
    }
    let _ = irq; // the action's `action->irq` bookkeeping is the
                 // irq-core action chain's; upstream ignores it here.
    IrqRet::Handled
}

/// The `hpet_time_init()` decision (time.c:57-65) as a shape over
/// the injected `hpet_enable()` result: `Hpet` →
/// `setup_default_timer_irq()`, `Pit` → `pit_timer_init()` (a
/// RECORDED obligation the payload sentinels; returning `Pit` on the
/// golden family is itself the failure signal), `PitThenIrq` models
/// the upstream `if (!pit_timer_init()) return;` — a successful PIT
/// registration SKIPS `setup_default_timer_irq`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TimeInitPath {
    /// `hpet_enable()` succeeded → `setup_default_timer_irq()`.
    Hpet,
    /// `hpet_enable()` failed and the (unported) PIT path is taken;
    /// `false` = `pit_timer_init()` failed → still register the
    /// legacy timer irq (upstream falls through).
    Pit {
        /// `pit_timer_init()` succeeded (upstream `return`).
        pit_registered: bool,
    },
}

/// `hpet_time_init()` (time.c:57-65) as a routing function over the
/// caller's `hpet_enable()` outcome.
#[must_use]
pub fn hpet_time_init_shape(hpet_enabled: bool) -> TimeInitPath {
    if hpet_enabled {
        TimeInitPath::Hpet
    } else {
        // `if (!pit_timer_init()) return;` — the PIT clockevent
        // registration is the recorded obligation; the payload
        // evaluates the real i8253 legs or sentinels BEFORE calling
        // this shape with the result.
        TimeInitPath::Pit {
            pit_registered: false,
        }
    }
}
