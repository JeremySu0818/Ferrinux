//! Host cells for the F.7c tick layer: the golden
//! `tick_check_new_device` → `tick_setup_device` → periodic setup
//! sequence on the HPET legacy device, the no-reprogram equality
//! gate the `tick_oneshot_notify` era relies on, the
//! `tick_handle_periodic` legs (including the do_timer/jiffies
//! transitions) and the rating-based replacement. All cells sharing
//! the crate statics run inside ONE `#[test]` (the harness threads
//! separate ones).
use std::sync::atomic::{AtomicUsize, Ordering};

use clockevents::{self, CeState, CeWarn, ClockEventDevice, cpumask_of};
use tick::{
    tick_check_new_device_core, tick_device_is_functional, tick_handle_periodic_core,
    tick_set_periodic_handler, tick_setup_periodic_core, TickLayer, TickdevMode, TICK_DO_TIMER_BOOT,
    TICK_NSEC,
};

const EPOCH: i64 = 0x0BAD_0000; // the frozen early-boot ktime_get()

static PERIODIC_CALLS: [AtomicUsize; 4] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];
static HANDLER_CALLS: [AtomicUsize; 4] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];
static AFF_CALLS: AtomicUsize = AtomicUsize::new(0);
static WALL_UPDATES: AtomicUsize = AtomicUsize::new(0);

fn idx(dev: &ClockEventDevice) -> usize {
    dev.backend_idx.min(3)
}

fn st_periodic(dev: &mut ClockEventDevice) -> i32 {
    PERIODIC_CALLS[idx(dev)].fetch_add(1, Ordering::SeqCst);
    0
}
fn next_evt(_delta: u32, _dev: &mut ClockEventDevice) -> i32 {
    0
}

fn glue_a(dev: &mut ClockEventDevice) {
    HANDLER_CALLS[idx(dev)].fetch_add(1, Ordering::SeqCst);
}
fn glue_b(dev: &mut ClockEventDevice) {
    HANDLER_CALLS[idx(dev)].fetch_add(1, Ordering::SeqCst);
}

fn legacy_dev(backend: usize, rating: i32) -> ClockEventDevice {
    let mut dev = ClockEventDevice::new();
    dev.backend_idx = backend;
    dev.features = clockevents::feat::PERIODIC | clockevents::feat::ONESHOT;
    dev.set_state_periodic = Some(st_periodic);
    dev.set_next_event = Some(next_evt);
    dev.name = b"hpet";
    dev.rating = rating;
    dev.irq = 0;
    dev.cpumask = cpumask_of(0);
    dev
}

fn warnsink() -> impl FnMut(CeWarn) {
    |_w| {}
}

fn jiff() -> u64 {
    unsafe { time_timer::JIFFIES_64 }
}

#[test]
fn golden_tick_era_sequence() {
    unsafe {
        time_timer::JIFFIES_64 = time_timer::INITIAL_JIFFIES;
    }
    for c in PERIODIC_CALLS.iter().chain(HANDLER_CALLS.iter()) {
        c.store(0, Ordering::SeqCst);
    }
    AFF_CALLS.store(0, Ordering::SeqCst);

    let mut layer = TickLayer::default();
    assert_eq!(layer.do_timer_cpu, TICK_DO_TIMER_BOOT);
    let mut devices = clockevents::CeList::new();
    let mut released = clockevents::CeList::new();
    let now = &mut || EPOCH;
    let mut set_aff = |_irq: i32, _mask: u64| {
        AFF_CALLS.fetch_add(1, Ordering::SeqCst);
    };
    let can_aff = |_irq: i32| -> bool { true };

    // ---- (1) the HPET legacy registration on the boot CPU.
    let mut hpet = legacy_dev(0, 50);
    let r = tick_check_new_device_core(
        &mut hpet,
        0,
        &mut layer,
        &mut devices,
        &mut released,
        glue_a,
        now,
        &mut warnsink(),
        &mut set_aff,
        &can_aff,
    );
    assert_eq!(r, 0);
    assert_eq!(layer.do_timer_cpu, 0, "tick_do_timer_cpu = boot cpu");
    assert_eq!(layer.next_period, EPOCH, "tick_next_period = ktime_get()");
    assert_eq!(layer.td.mode, TickdevMode::Periodic, "periodic mode first");
    assert_eq!(
        layer.td.evtdev,
        &mut hpet as *mut ClockEventDevice,
        "td.evtdev bound"
    );
    assert!(hpet.is_periodic(), "switched to CLOCK_EVT_STATE_PERIODIC");
    assert_eq!(
        PERIODIC_CALLS[0].load(Ordering::SeqCst),
        1,
        "ONE program_event (set_state_periodic) on registration"
    );
    assert!(
        hpet.event_handler.is_some()
            && core::ptr::fn_addr_eq(hpet.event_handler.unwrap(), glue_a as clockevents::CeHandler),
        "tick_set_periodic_handler bound the handler"
    );
    assert!(layer.oneshot_check_clocks, "ONESHOT feature → tick_oneshot_notify");
    assert_eq!(AFF_CALLS.load(Ordering::SeqCst), 0, "cpu-local: no set_affinity");

    // ---- (2) the equality gate: a re-`tick_setup_periodic` (the
    // `tick_oneshot_notify` → `tick_setup_periodic` shape) rebinds
    // the handler but the SAME state commits no second program.
    let r = tick_setup_periodic_core(&mut hpet, false, &mut layer, glue_a, now, &mut warnsink());
    assert_eq!(r, 0);
    assert_eq!(
        PERIODIC_CALLS[0].load(Ordering::SeqCst),
        1,
        "clockevents_switch_state equality gate: NO second MMIO program"
    );

    // ---- (3) `tick_handle_periodic` in the PERIODIC state: the
    // do_timer leg advances jiffies + tick_next_period, then the
    // `!clockevent_state_oneshot` early return (no re-program).
    let j0 = jiff();
    let w0 = WALL_UPDATES.load(Ordering::SeqCst);
    let r = tick_handle_periodic_core(
        &mut hpet,
        0,
        &mut layer,
        glue_a,
        now,
        &mut || false,
        &mut || {
            WALL_UPDATES.fetch_add(1, Ordering::SeqCst);
        },
        &mut warnsink(),
    );
    assert_eq!(r, 0);
    assert_eq!(jiff(), j0 + 1, "do_timer(1) ran");
    assert_eq!(
        WALL_UPDATES.load(Ordering::SeqCst),
        w0 + 1,
        "update_wall_time() ran once at tick-common.c:99"
    );
    assert_eq!(layer.next_period, EPOCH + TICK_NSEC as i64);
    assert_eq!(
        PERIODIC_CALLS[0].load(Ordering::SeqCst),
        1,
        "periodic-state handle never re-programs"
    );
    tick_handle_periodic_core(
        &mut hpet,
        0,
        &mut layer,
        glue_a,
        now,
        &mut || false,
        &mut || {
            WALL_UPDATES.fetch_add(1, Ordering::SeqCst);
        },
        &mut warnsink(),
    );
    assert_eq!(jiff(), j0 + 2);
    assert_eq!(layer.next_period, EPOCH + 2 * TICK_NSEC as i64);

    // ---- (4) the hijack check: handler != tick_handle_periodic
    // (the CONFIG_TICK_ONESHOT update_process_times→hrtimer leg)
    // returns AFTER the periodic work without touching the device.
    hpet.event_handler = Some(glue_b);
    tick_handle_periodic_core(
        &mut hpet,
        0,
        &mut layer,
        glue_a,
        now,
        &mut || false,
        &mut || {
            WALL_UPDATES.fetch_add(1, Ordering::SeqCst);
        },
        &mut warnsink(),
    );
    assert_eq!(
        jiff(),
        j0 + 3,
        "tick_periodic ran before the hijack check returns"
    );
    assert_eq!(PERIODIC_CALLS[0].load(Ordering::SeqCst), 1);

    // ---- (5) replacement by a higher-rated cpu-local device (the
    // later lapic era shape): old → DETACHED + released + noop
    // handler; new → bound and programmed once.
    let mut lapic = legacy_dev(1, 300);
    lapic.name = b"lapic";
    let r = tick_check_new_device_core(
        &mut lapic,
        0,
        &mut layer,
        &mut devices,
        &mut released,
        glue_a,
        now,
        &mut warnsink(),
        &mut set_aff,
        &can_aff,
    );
    assert_eq!(r, 0);
    assert!(hpet.is_detached(), "replaced device DETACHED");
    assert!(
        hpet.event_handler.is_some()
            && core::ptr::fn_addr_eq(
                hpet.event_handler.unwrap(),
                clockevents::clockevents_handle_noop as clockevents::CeHandler
            ),
        "old device handler → clockevents_handle_noop"
    );
    assert_eq!(released.count, 1, "old entered clockevents_released");
    assert_eq!(
        layer.td.evtdev,
        &mut lapic as *mut ClockEventDevice,
        "td.evtdev moved"
    );
    assert!(lapic.is_periodic());
    assert_eq!(PERIODIC_CALLS[1].load(Ordering::SeqCst), 1);
    assert_eq!(layer.next_period, EPOCH + 3 * TICK_NSEC as i64, "period untouched");

    // ---- (6) a lower-rated arrival is rejected (tick_check_replacement
    // false → out_bc, an explicit boundary in this model).
    let mut weak = legacy_dev(2, 40);
    let r = tick_check_new_device_core(
        &mut weak,
        0,
        &mut layer,
        &mut devices,
        &mut released,
        glue_a,
        now,
        &mut warnsink(),
        &mut set_aff,
        &can_aff,
    );
    assert_eq!(r, clockevents::OUT_OF_MODEL, "out_bc is loud, never silent");
    assert_eq!(
        layer.td.evtdev,
        &mut lapic as *mut ClockEventDevice,
        "the layer is untouched on rejection"
    );

    // ---- (7) the broadcast handler binding is the recorded
    // actuation boundary.
    let mut dummy = ClockEventDevice::new();
    assert_eq!(
        tick_set_periodic_handler(&mut dummy, true, glue_a),
        clockevents::OUT_OF_MODEL
    );
    assert!(dummy.event_handler.is_none());
}

#[test]
fn pure_helper_pins() {
    let mut dev = ClockEventDevice::new();
    assert!(tick_device_is_functional(&dev));
    dev.features = clockevents::feat::DUMMY;
    assert!(!tick_device_is_functional(&dev), "only DUMMY is non-functional");

    // tick_device_uses_broadcast with no broadcast device installed.
    let mut layer = TickLayer::default();
    let mut dev = ClockEventDevice::new();
    dev.features = clockevents::feat::ONESHOT; // no C3STOP
    assert_eq!(tick::tick_device_uses_broadcast(&mut dev, 0, &mut layer), 0);
    assert_eq!(layer.broadcast.mask, 0, "mask cleared and stayed clear");
    assert!(
        !tick::tick_broadcast_oneshot_active(&layer.broadcast),
        "static init mode is PERIODIC"
    );
    assert!(!tick::tick_oneshot_mode_active(&layer));
    assert!(tick::cpumask_test_cpu(0, cpumask_of(0)));
    assert!(tick::cpumask_empty(0));
    assert_eq!(CeState::Periodic as u32, 2, "enum clock_event_state order");
    assert_eq!(
        TICK_NSEC,
        1_000_000,
        "TICK_NSEC at HZ=1000 is 1 ms in ns"
    );
}
