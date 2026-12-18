//! Host cells for the F.7c clockevents core: the HPET-era mult/shift
//! pins, the state machine, `clockevents_program_event`,
//! `cev_delta2ns` and the exchange/notify list mechanics. All cells
//! share the global callback logs, so they serialize on `SER`.
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use clockevents::{
    clockevents_config, clockevents_config_and_register_core, clockevents_exchange_device_core,
    clockevents_program_event, clockevents_register_device_core, clockevents_shutdown,
    clockevents_switch_state, clockevents_switch_state_inner, cev_delta2ns, CeList, CeState,
    CeWarn, ClockEventDevice, TickControl, CPU_ALL_MASK, ENOSYS, ETIME,
};

static SER: Mutex<()> = Mutex::new(());
fn ser() -> MutexGuard<'static, ()> {
    match SER.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

// ---- device callback fixtures ----------------------------------------

/// `set_state_*` results: 0 (success) or a forced error.
static PERIODIC_RET: AtomicI32 = AtomicI32::new(0);
static ONESHOT_RET: AtomicI32 = AtomicI32::new(0);
static SHUTDOWN_RET: AtomicI32 = AtomicI32::new(0);
/// `set_next_event` result.
static NEXT_RET: AtomicI32 = AtomicI32::new(0);
/// The last cycle value handed to `set_next_event`.
static LAST_CLC: AtomicU64 = AtomicU64::new(0);
/// Per-`backend_idx` callback counts.
static PERIODIC_CALLS: [AtomicUsize; 4] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];
static SHUTDOWN_CALLS: [AtomicUsize; 4] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];
static NEXT_CALLS: AtomicUsize = AtomicUsize::new(0);

fn idx(dev: &ClockEventDevice) -> usize {
    dev.backend_idx.min(3)
}

fn st_periodic(dev: &mut ClockEventDevice) -> i32 {
    PERIODIC_CALLS[idx(dev)].fetch_add(1, Ordering::SeqCst);
    PERIODIC_RET.load(Ordering::SeqCst)
}
fn st_oneshot(_dev: &mut ClockEventDevice) -> i32 {
    ONESHOT_RET.load(Ordering::SeqCst)
}
fn st_shutdown(dev: &mut ClockEventDevice) -> i32 {
    SHUTDOWN_CALLS[idx(dev)].fetch_add(1, Ordering::SeqCst);
    SHUTDOWN_RET.load(Ordering::SeqCst)
}
fn next_evt(delta: u32, _dev: &mut ClockEventDevice) -> i32 {
    LAST_CLC.store(u64::from(delta), Ordering::SeqCst);
    NEXT_CALLS.fetch_add(1, Ordering::SeqCst);
    NEXT_RET.load(Ordering::SeqCst)
}

fn reset_globals() {
    PERIODIC_RET.store(0, Ordering::SeqCst);
    ONESHOT_RET.store(0, Ordering::SeqCst);
    SHUTDOWN_RET.store(0, Ordering::SeqCst);
    NEXT_RET.store(0, Ordering::SeqCst);
    LAST_CLC.store(0, Ordering::SeqCst);
    NEXT_CALLS.store(0, Ordering::SeqCst);
    for c in PERIODIC_CALLS.iter().chain(SHUTDOWN_CALLS.iter()) {
        c.store(0, Ordering::SeqCst);
    }
}

/// A device in the `hpet_legacy_clockevent_setup` shape minus the
/// hpet crate (ONESHOT|PERIODIC, all callbacks wired).
fn legacy_dev(backend: usize) -> ClockEventDevice {
    let mut dev = ClockEventDevice::new();
    dev.backend_idx = backend;
    dev.features = clockevents::feat::PERIODIC | clockevents::feat::ONESHOT;
    dev.set_state_periodic = Some(st_periodic);
    dev.set_state_oneshot = Some(st_oneshot);
    dev.set_state_shutdown = Some(st_shutdown);
    dev.set_next_event = Some(next_evt);
    dev.name = b"hpet";
    dev
}

/// The `tick_check_new_device` leg observer.
struct Tc {
    calls: Vec<usize>,
}
impl TickControl for Tc {
    fn tick_check_new_device(&mut self, newdev: &mut ClockEventDevice) {
        self.calls.push(newdev.backend_idx);
    }
}

fn warn_sink() -> impl FnMut(CeWarn) {
    // individual cells that care use `warns()` instead
    |_w| {}
}
static WARNS: Mutex<Vec<CeWarn>> = Mutex::new(Vec::new());
fn warn_col() -> impl FnMut(CeWarn) {
    |w| match WARNS.lock() {
        Ok(mut v) => v.push(w),
        Err(p) => p.into_inner().push(w),
    }
}
fn warns() -> Vec<CeWarn> {
    match WARNS.lock() {
        Ok(mut v) => std::mem::take(&mut *v),
        Err(p) => std::mem::take(&mut *p.into_inner()),
    }
}

// ---- cells ------------------------------------------------------------

/// The golden `clockevents_config_and_register(&hc->evt, hpet_freq,
/// HPET_MIN_PROG_DELTA, 0x7FFFFFFF)` numbers (hpet.c:464-465 with
/// the pinned 100 MHz legacy HPET): `clocks_calc_mult_shift`
/// (1e9, 1e8, sec=21) → (429496730, 32); `cev_delta2ns(192)` →
/// 1920 ns; `cev_delta2ns(0x7FFFFFFF, ismax)` → 21474836451 ns.
/// Plus the registration state transitions.
#[test]
fn config_and_register_hpet_pins() {
    let _s = ser();
    reset_globals();
    let mut dev = legacy_dev(3);
    let mut devices = CeList::new();
    let mut released = CeList::new();
    let mut tc = Tc { calls: Vec::new() };

    let r = clockevents_config_and_register_core(
        &mut dev,
        100_000_000,
        192,
        0x7FFF_FFFF,
        &mut devices,
        &mut released,
        &mut tc,
        0,
        1,
        &mut warn_col(),
    );
    assert_eq!(r, 0);
    assert_eq!(dev.mult, 429_496_730, "clockevents_calc_mult_shift pin");
    assert_eq!(dev.shift, 32);
    assert_eq!(dev.min_delta_ticks, 192);
    assert_eq!(dev.max_delta_ticks, 0x7FFF_FFFF);
    assert_eq!(dev.min_delta_ns, 1920, "cev_delta2ns(192) pin");
    assert_eq!(dev.max_delta_ns, 21_474_836_451, "cev_delta2ns(0x7FFFFFFF)");
    assert!(dev.is_detached(), "register forces CLOCK_EVT_STATE_DETACHED");
    assert_eq!(dev.cpumask, clockevents::cpumask_of(0));
    assert_eq!(devices.count, 1, "list_add into clockevent_devices");
    assert_eq!(devices.slots[0], &mut dev as *mut ClockEventDevice);
    assert_eq!(tc.calls, vec![3], "tick_check_new_device ran once");
    assert!(warns().is_empty(), "no WARN legs on the golden path");
    assert!(dev.list_attached);
}

/// `clockevents_config` runs only for ONESHOT-capable devices
/// (clockevents.c:531-536).
#[test]
fn config_oneshot_gate() {
    let _s = ser();
    reset_globals();
    let mut dev = ClockEventDevice::new();
    dev.features = clockevents::feat::PERIODIC;
    clockevents_config(&mut dev, 100_000_000);
    assert_eq!(dev.mult, 0, "no mult for a !ONESHOT device");
    assert_eq!(dev.min_delta_ns, 0);
    assert_eq!(dev.max_delta_ns, 0);
}

/// The state machine: equality gate, feature gates, failing-callback
/// non-commit, `ONESHOT_STOPPED`'s precondition.
#[test]
fn switch_state_machine() {
    let _s = ser();
    reset_globals();

    // Detached -> Periodic (the F.7c `tick_setup_periodic` leg).
    let mut dev = legacy_dev(0);
    clockevents_switch_state(&mut dev, CeState::Periodic);
    assert!(dev.is_periodic());
    assert_eq!(PERIODIC_CALLS[0].load(Ordering::SeqCst), 1);
    // Equality gate: a second switch runs no callback (the
    // `tick_oneshot_notify` double-`tick_setup_periodic` contract).
    clockevents_switch_state(&mut dev, CeState::Periodic);
    assert_eq!(
        PERIODIC_CALLS[0].load(Ordering::SeqCst),
        1,
        "no re-program on the equal state"
    );

    // Failing callback: state NOT committed.
    PERIODIC_RET.store(-ETIME, Ordering::SeqCst);
    let mut dev = legacy_dev(1);
    clockevents_switch_state(&mut dev, CeState::Periodic);
    assert!(dev.is_detached(), "a failing set_state never commits");
    assert_eq!(
        clockevents_switch_state_inner(&mut dev, CeState::Periodic),
        -ETIME
    );
    PERIODIC_RET.store(0, Ordering::SeqCst);

    // Feature gates: no ONESHOT capability → -ENOSYS, nothing ran.
    let mut dev = ClockEventDevice::new();
    dev.features = clockevents::feat::PERIODIC;
    dev.set_state_oneshot = Some(st_oneshot);
    assert_eq!(
        clockevents_switch_state_inner(&mut dev, CeState::Oneshot),
        -ENOSYS
    );
    // no PERIODIC capability → -ENOSYS.
    dev.features = clockevents::feat::ONESHOT;
    assert_eq!(
        clockevents_switch_state_inner(&mut dev, CeState::Periodic),
        -ENOSYS
    );

    // ONESHOT_STOPPED precondition (the WARN_ONCE leg as a loud
    // -EINVAL): from Periodic it fails…
    let mut dev = legacy_dev(2);
    dev.state = CeState::Periodic;
    assert_eq!(
        clockevents_switch_state_inner(&mut dev, CeState::OneshotStopped),
        -clockevents::EINVAL
    );
    // …and from Oneshot it is accepted (cb absent → -ENOSYS here).
    dev.state = CeState::Oneshot;
    assert_eq!(
        clockevents_switch_state_inner(&mut dev, CeState::OneshotStopped),
        -ENOSYS,
        "no `.set_state_oneshot_stopped` slot wired"
    );

    // DUMMY devices exit the inner switch with 0 without touching
    // any hardware callback (clockevents.c:94-96); the OUTER
    // wrapper still commits the state.
    let mut dev = ClockEventDevice::new();
    dev.features = clockevents::feat::DUMMY;
    assert_eq!(
        clockevents_switch_state_inner(&mut dev, CeState::Periodic),
        0
    );
    clockevents_switch_state(&mut dev, CeState::Periodic);
    assert!(dev.is_periodic());
    assert_eq!(PERIODIC_CALLS[3].load(Ordering::SeqCst), 0);
}

/// `clockevents_program_event` legs: the shutdown short-circuit,
/// the negative expiry guard, the `delta <= 0 && !force` ETIME, the
/// delta→cycles pin, the forced min-ticks leg and the
/// min-delta-increase failure loop.
#[test]
fn program_event_legs() {
    let _s = ser();
    reset_globals();

    let now = &mut || 1_000_000i64;

    // shutdown: next_event is still written, then 0.
    let mut dev = legacy_dev(0);
    dev.state = CeState::Shutdown;
    assert_eq!(clockevents_program_event(&mut dev, 5_000, false, now, &mut warn_sink()), 0);
    assert_eq!(dev.next_event, 5_000);

    // negative expiry (the WARN_ON_ONCE leg's return): -ETIME.
    let mut dev = legacy_dev(0);
    dev.state = CeState::Oneshot;
    assert_eq!(
        clockevents_program_event(&mut dev, -1, false, now, &mut warn_sink()),
        -ETIME
    );

    // delta <= 0, not forced: -ETIME (the "in the past" leg).
    assert_eq!(
        clockevents_program_event(&mut dev, 1_000_000, false, now, &mut warn_sink()),
        -ETIME
    );
    assert_eq!(
        clockevents_program_event(&mut dev, 999_999, false, now, &mut warn_sink()),
        -ETIME
    );

    // delta > min_delta: cycles = (delta * mult) >> shift — the
    // 1 ms leg at the pinned mult/shift is the periodic-era
    // `100000` cycles.
    let mut dev = legacy_dev(0);
    dev.state = CeState::Oneshot;
    dev.mult = 429_496_730;
    dev.shift = 32;
    dev.min_delta_ns = 1920;
    dev.max_delta_ns = 21_474_836_451;
    assert_eq!(
        clockevents_program_event(&mut dev, 1_000_000 + 1_000_000, false, now, &mut warn_sink()),
        0
    );
    assert_eq!(LAST_CLC.load(Ordering::SeqCst), 100_000, "1 ms @ 100 MHz");
    assert_eq!(dev.next_event_forced, 0);
    assert_eq!(NEXT_CALLS.load(Ordering::SeqCst), 1);

    // max_delta clamp: a 60 s delta clamps to max_delta_ns →
    // cycles from 21474836451 ns (mult/shift): (21474836451*mult)
    // >>32 = 2147483647 (0x7FFFFFFF max_delta_ticks).
    assert_eq!(
        clockevents_program_event(&mut dev, 60_000_000_000 + 1_000_000, false, now, &mut warn_sink()),
        0
    );
    assert_eq!(LAST_CLC.load(Ordering::SeqCst), 2_147_483_647);

    // forced (delta 0, force=true): the `min_delta_ticks` program
    // leg then `next_event_forced = 1`.
    reset_globals();
    let mut dev = legacy_dev(0);
    dev.state = CeState::Oneshot;
    dev.mult = 429_496_730;
    dev.shift = 32;
    dev.min_delta_ns = 1920;
    dev.min_delta_ticks = 192;
    assert_eq!(clockevents_program_event(&mut dev, 1_000_000, true, now, &mut warn_sink()), 0);
    assert_eq!(LAST_CLC.load(Ordering::SeqCst), 192, "forced min_delta_ticks");
    assert_eq!(dev.next_event_forced, 1);

    // Failing program WITHOUT force: `if (!force || …)` returns
    // -ETIME straight away — no ramp, no warnings.
    reset_globals();
    NEXT_RET.store(-1, Ordering::SeqCst);
    let mut dev = legacy_dev(0);
    dev.state = CeState::Oneshot;
    dev.mult = 429_496_730;
    dev.shift = 32;
    dev.min_delta_ns = 1920;
    dev.min_delta_ticks = 192;
    dev.max_delta_ns = 21_474_836_451;
    assert_eq!(
        clockevents_program_event(&mut dev, 1_000_000 + 1_000_000, false, now, &mut warn_col()),
        -ETIME,
        "non-forced failure returns without the ramp"
    );
    assert!(warns().is_empty());

    // Failing program WITH force: the min-delta increase loop —
    // after the ramp hits `MIN_DELTA_LIMIT` it gives up with the
    // `CE: Reprogramming failure. Giving up` warning and -ETIME.
    reset_globals();
    NEXT_RET.store(-1, Ordering::SeqCst);
    let mut dev = legacy_dev(0);
    dev.state = CeState::Oneshot;
    dev.mult = 429_496_730;
    dev.shift = 32;
    dev.min_delta_ns = 1920;
    dev.min_delta_ticks = 192;
    dev.max_delta_ns = 21_474_836_451;
    assert_eq!(
        clockevents_program_event(&mut dev, 1_000_000 + 1_000_000, true, now, &mut warn_col()),
        -ETIME
    );
    let ws = warns();
    assert!(
        ws.contains(&CeWarn::ReprogrammingFailure),
        "the limit-reached warning must fire, got {ws:?}"
    );
    assert_eq!(dev.min_delta_ns, clockevents::min_delta_limit());
    assert_eq!(dev.next_event, clockevents::KTIME_MAX);
    // MIN_DELTA_LIMIT = NSEC_PER_SEC/HZ = 1 ms (MIN_ADJUST variant,
    // x86-selected per the pinned config).
    assert_eq!(clockevents::min_delta_limit(), 1_000_000);
}

/// `clockevents_shutdown`: the state transition + `next_event =
/// KTIME_MAX` + the forced-flag reset.
#[test]
fn shutdown_legs() {
    let _s = ser();
    reset_globals();
    let mut dev = legacy_dev(0);
    dev.state = CeState::Periodic;
    dev.next_event = 42;
    dev.next_event_forced = 1;
    clockevents_shutdown(&mut dev);
    assert!(dev.is_shutdown());
    assert_eq!(dev.next_event, clockevents::KTIME_MAX);
    assert_eq!(dev.next_event_forced, 0);
    assert_eq!(SHUTDOWN_CALLS[0].load(Ordering::SeqCst), 1);
}

/// `cev_delta2ns` arithmetic legs: the `!mult` correction, the
/// u64-overflow clamp, the `ismax` rounding exclusion and the
/// 1 µs floor.
#[test]
fn cev_delta2ns_legs() {
    let _s = ser();

    // `WARN_ON(!evt->mult)` correction: mult is fixed to 1.
    let mut dev = ClockEventDevice::new();
    assert_eq!(cev_delta2ns(1, &mut dev, false), 1000);
    assert_eq!(dev.mult, 1, "the corrective assignment ran");

    // Shift overflow: `(clc >> shift) != latch` → ~0ULL → /mult.
    let mut dev = ClockEventDevice::new();
    dev.mult = 1000;
    dev.shift = 32;
    assert_eq!(cev_delta2ns(1u64 << 32, &mut dev, false), 18_446_744_073_709_551);

    // The ismax rounding exclusion: mult (2e8) > 1<<shift (1<<27).
    let mut dev = ClockEventDevice::new();
    dev.mult = 200_000_000;
    dev.shift = 27;
    assert_eq!(cev_delta2ns(1_000_000, &mut dev, true), 671_088);
    assert_eq!(cev_delta2ns(1_000_000, &mut dev, false), 671_089);

    // The 1 µs floor ("deltas less than 1usec are pointless
    // noise").
    let mut dev = ClockEventDevice::new();
    dev.mult = 1_000_000_000;
    dev.shift = 0;
    assert_eq!(cev_delta2ns(1, &mut dev, false), 1000);
}

/// `__clockevents_exchange_device` + `clockevents_notify_released`:
/// old → DETACHED + released list, new → shutdown; the released
/// drain re-attaches and re-runs `tick_check_new_device`.
#[test]
fn exchange_and_notify_legs() {
    let _s = ser();
    reset_globals();

    let mut old = legacy_dev(0);
    old.state = CeState::Periodic;
    let mut new = legacy_dev(2);
    let mut devices = CeList::new();
    assert!(devices.add(&mut old));
    let mut released = CeList::new();

    clockevents_exchange_device_core(Some(&mut old), Some(&mut new), &mut devices, &mut released);
    assert!(old.is_detached(), "old device is DETACHED");
    assert_eq!(SHUTDOWN_CALLS[0].load(Ordering::SeqCst), 1, "detach shutdown cb");
    assert_eq!(devices.count, 0, "old left clockevent_devices");
    assert_eq!(released.count, 1, "old entered clockevents_released");
    assert_eq!(released.slots[0], &mut old as *mut ClockEventDevice);
    assert!(new.is_shutdown(), "new device is shut down");
    assert_eq!(SHUTDOWN_CALLS[2].load(Ordering::SeqCst), 1);

    // notify_released: drain back into devices + tick leg.
    let mut tc = Tc { calls: Vec::new() };
    assert_eq!(
        clockevents::clockevents_notify_released(&mut devices, &mut released, &mut tc),
        0
    );
    assert_eq!(tc.calls, vec![0], "tick_check_new_device re-ran");
    assert_eq!(devices.count, 1);
    assert!(released.is_empty());

    // Registering a device whose cpumask is cpu_all_mask takes the
    // WARN leg + the possible-mask substitution (the `CeList` slot
    // bound path is covered by the same boundary return).
    reset_globals();
    let mut wide = legacy_dev(1);
    wide.cpumask = CPU_ALL_MASK;
    let mut tc = Tc { calls: Vec::new() };
    let mut devices = CeList::new();
    let mut released = CeList::new();
    let r = clockevents_register_device_core(
        &mut wide,
        &mut devices,
        &mut released,
        &mut tc,
        0,
        1,
        &mut warn_col(),
    );
    assert_eq!(r, 0);
    assert_eq!(wide.cpumask, 1, "substituted with cpumask_of(0)");
    assert!(warns().contains(&CeWarn::CpumaskAllMask { name: b"hpet" }));

    // A zero cpumask takes the `WARN_ON(num_possible_cpus() > 1)`-
    // era substitution to `cpumask_of(smp_processor_id())`.
    let mut zero = legacy_dev(1);
    zero.cpumask = 0;
    assert_eq!(
        clockevents_register_device_core(&mut zero, &mut devices, &mut released, &mut tc, 0, 1, &mut warn_sink()),
        0
    );
    assert_eq!(zero.cpumask, 1);
}

/// The 32-bit cycle conversion at the pinned mult/shift never
/// exceeds `u32::MAX` for the legacy HPET range (the
/// `(u64)delta * mult >> shift` truncations in
/// clockevents_program_event/`clockevents_program_min_delta`).
#[test]
fn cycle_conversion_range() {
    let mult: u64 = 429_496_730;
    let shift: u32 = 32;
    let max_delta_ns: u64 = 21_474_836_451;
    let clc = (max_delta_ns * mult) >> shift;
    assert_eq!(clc, 2_147_483_647, "exactly 0x7FFFFFFF — the max_delta");
    assert!(clc <= u64::from(u32::MAX));
    let min_clc = (1920u64 * mult) >> shift;
    assert!(min_clc <= 193, "min delta programs ≈ min_delta_ticks: {min_clc}");
}
