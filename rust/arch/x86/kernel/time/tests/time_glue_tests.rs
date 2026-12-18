//! Host cells for the F.7c x86 time glue: `global_clock_event`
//! state, the `timer_interrupt` dispatch, the `setup_default_timer_irq`
//! flag pin and the `hpet_time_init` routing shape.
use std::sync::atomic::{AtomicUsize, Ordering};

use clockevents::ClockEventDevice;
use irq_core::desc::IrqRet;
use x86_time::{
    enable_legacy_int_state, global_clock_event_is_null, hpet_legacy_int_enabled,
    hpet_time_init_shape, set_global_clock_event, timer_interrupt, TimeInitPath, TIMER_IRQ_FLAGS,
};

static TICKS: AtomicUsize = AtomicUsize::new(0);

/// The `tick_handle_periodic` stand-in reached via
/// `event_handler` (upstream: the tick layer's handler).
fn handle_tick(_dev: &mut ClockEventDevice) {
    TICKS.fetch_add(1, Ordering::SeqCst);
}

/// The cell covering the crate statics (`GLOBAL_CLOCK_EVENT`,
/// `HPET_LEGACY_INT_ENABLED`) — one cell, sequential legs.
#[test]
fn global_clock_event_and_timer_interrupt() {
    // Before any clockevent: NULL slot (upstream would fault; this
    // model returns the explicit out-of-model signal).
    assert!(global_clock_event_is_null());
    assert_eq!(timer_interrupt(0, 0), IrqRet::None_);
    assert_eq!(TICKS.load(Ordering::SeqCst), 0, "no silent HANDLED");

    // hpet_legacy_clockevent_register's `global_clock_event =
    // &hc->evt` (hpet.c:466).
    let mut dev = ClockEventDevice::new();
    dev.event_handler = Some(handle_tick);
    unsafe {
        set_global_clock_event(&mut dev as *mut ClockEventDevice);
    }
    assert!(!global_clock_event_is_null());

    // `timer_interrupt` (time.c:37-41): the handler runs on the
    // global device, IRQ_HANDLED returned.
    assert_eq!(timer_interrupt(0, 0x9999), IrqRet::Handled);
    assert_eq!(TICKS.load(Ordering::SeqCst), 1);
    assert_eq!(timer_interrupt(0, 0), IrqRet::Handled);
    assert_eq!(TICKS.load(Ordering::SeqCst), 2);

    // hpet_legacy_int_enabled state.
    assert!(!hpet_legacy_int_enabled());
    enable_legacy_int_state();
    assert!(hpet_legacy_int_enabled());
}

#[test]
fn timer_irq_flags_pin() {
    // time.c:45: `IRQF_NOBALANCING | IRQF_IRQPOLL | IRQF_TIMER`
    // with IRQF_TIMER = IRQF_TIMER(0x200)|IRQF_NO_SUSPEND(0x4000)|
    // IRQF_NO_THREAD(0x10000) → 0x15A00.
    assert_eq!(TIMER_IRQ_FLAGS, 0x15A00);
}

#[test]
fn hpet_time_init_routing() {
    // time.c:57-65: hpet_enable success → setup_default_timer_irq.
    assert_eq!(hpet_time_init_shape(true), TimeInitPath::Hpet);
    // Failure → the (unported, sentineled) PIT leg; a failed PIT
    // falls through to `setup_default_timer_irq` upstream.
    assert_eq!(
        hpet_time_init_shape(false),
        TimeInitPath::Pit {
            pit_registered: false
        }
    );
}
