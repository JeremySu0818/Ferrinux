// SPDX-License-Identifier: GPL-2.0
//! Ferrinux tick device layer — the `kernel/time/tick-common.c`
//! device-binding core plus the `tick-broadcast.c` registration
//! STATE (the `tick_broadcast_device`/`tick_broadcast_mask` statics
//! and their read legs), pinned v7.3.9.
//!
//! # Scope at F.7c (docs/design/f7c-first-live-irq-notes.md)
//!
//! Ported: `tick_periodic`, `tick_handle_periodic`,
//! `tick_setup_periodic`, `tick_setup_device`,
//! `tick_check_new_device`, `tick_check_replacement`/
//! `tick_check_percpu`/`tick_check_preferred`,
//! `tick_set_periodic_handler` (the `!broadcast` leg),
//! `tick_device_is_functional` (tick-internal.h:41-44),
//! `tick_is_broadcast_device` (tick-broadcast.c:220-223),
//! `tick_device_uses_broadcast` (tick-broadcast.c:258-333, functional
//! path), `tick_oneshot_notify` (tick-sched.c:1587-1592 — the
//! `check_clocks` bit itself) and `tick_oneshot_mode_active`
//! (tick-oneshot.c:121-130).
//! NOT ported (RECORDED FUNCTIONAL OBLIGATIONS, docs/inventory/08 —
//! each cited where upstream calls it): inside `tick_periodic`
//! `update_process_times(user_mode(get_irq_regs()))` +
//! `profile_tick(CPU_PROFILING)` (scheduler/hrtimer era) — the
//! `do_timer(1)` leg below is the real state transition the golden
//! jiffies growth runs through, and F.6c wired the real
//! `update_wall_time()` callback (timekeeping crate);
//! `tick_handle_periodic_broadcast`,
//! the `tick_broadcast_{start,oneshot}` machinery (no broadcast
//! device exists in this boot family — the state read legs ARE
//! implemented, the actuation legs return [`OUT_OF_MODEL`] rather
//! than silently passing); the full `tick-sched` (NOHZ) machinery.
//!
//! # Representation deviations (recorded)
//!
//! * `this_cpu_ptr(&tick_cpu_device)` + the file-scope statics
//!   (`tick_do_timer_cpu`, `tick_next_period`, `tick_broadcast_*`)
//!   are bundled into [`TickLayer`], passed explicitly so host tests
//!   run in parallel on local copies; the payload drives the
//!   crate-level [`TICK_LAYER`] boot-CPU instance (upstream's own
//!   boot-CPU slot).
//! * `struct tick_device::evtdev` is the raw `*mut
//!   ClockEventDevice` it is upstream (tick-sched.h:11-14).
//! * cpumasks are single `u64` words (`CONFIG_NR_CPUS=64`).
//! * The `clockevents`/`tick` call cycle (upstream cross-calls the
//!   two translation units) is explicit: the exchange/list inputs
//!   arrive as `clockevents` types directly (this crate MAY depend on
//!   `clockevents`; the reverse direction uses the `TickControl`
//!   trait at the payload).
//! * `ktime_get()` inputs are caller-supplied closures (the
//!   timekeeping obligation, clockevents module docs).
//! * `try_module_get/put`: no module slots this era (recorded; both
//!   legs are constant-true/false upstream there).
//! * `tick_oneshot_notify`'s consumer (`tick_check_oneshot_change`
//!   from the hrtimer softirq) belongs to the tick-sched era; the
//!   bit itself is implemented as real state.
#![no_std]

use clockevents::{
    clockevents_shutdown, clockevents_switch_state, clockevents_program_event,
    clockevents_exchange_device_core, CeHandler, CeList, CeWarn, ClockEventDevice, Cpumask,
    Ktime, OUT_OF_MODEL,
};
use clocksource::{tick_nsec, CONFIG_HZ};

/// `TICK_NSEC` (`NSEC_PER_SEC/HZ` with rounding, via the verified
/// `tick_nsec` helper; 1_000_000 at the pinned `CONFIG_HZ=1000`).
pub const TICK_NSEC: u64 = tick_nsec(CONFIG_HZ);

/// `TICK_DO_TIMER_NONE` (tick-internal.h:19).
pub const TICK_DO_TIMER_NONE: i32 = -1;
/// `TICK_DO_TIMER_BOOT` (tick-internal.h:20) — the initial
/// `tick_do_timer_cpu` (tick-common.c:51).
pub const TICK_DO_TIMER_BOOT: i32 = -2;

/// `enum tick_device_mode` (kernel/time/tick-sched.h:7-10 —
/// `TICKDEV_MODE_PERIODIC = 0` so the C statics' zero init lands on
/// PERIODIC, preserved by the `Default` impls below).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u32)]
pub enum TickdevMode {
    /// `TICKDEV_MODE_PERIODIC` (the `#[default]` — the C zero-init
    /// lands here).
    #[default]
    Periodic = 0,
    /// `TICKDEV_MODE_ONESHOT`.
    Oneshot = 1,
}

/// `struct tick_device` (tick-sched.h:12-15).
#[derive(Clone, Copy)]
pub struct TickDevice {
    /// `evtdev` — `NULL` is the upstream static state.
    pub evtdev: *mut ClockEventDevice,
    /// `mode`.
    pub mode: TickdevMode,
}

impl Default for TickDevice {
    fn default() -> Self {
        Self {
            evtdev: core::ptr::null_mut(),
            mode: TickdevMode::Periodic,
        }
    }
}

/// The `tick-broadcast.c:27-29` statics:
/// `static struct tick_device tick_broadcast_device;` +
/// `tick_broadcast_mask` + `tick_broadcast_on` (cpumask words).
#[derive(Clone, Copy, Default)]
pub struct TickBroadcast {
    /// `tick_broadcast_device` (mode + evtdev).
    pub dev: TickDevice,
    /// `cpumask_var_t tick_broadcast_mask`.
    pub mask: Cpumask,
    /// `cpumask_var_t tick_broadcast_on`.
    pub on: Cpumask,
    /// `cpumask_var_t tick_broadcast_oneshot_mask` (the
    /// `tick_broadcast_clear_oneshot` target).
    pub oneshot_mask: Cpumask,
}

/// The per-CPU state of `tick-common.c`/`tick-oneshot.c` for the
/// boot CPU (module docs).
pub struct TickLayer {
    /// `tick_cpu_device` (boot-CPU slot).
    pub td: TickDevice,
    /// `tick_do_timer_cpu` (tick-common.c:51).
    pub do_timer_cpu: i32,
    /// `tick_next_period` (tick-common.c:35).
    pub next_period: Ktime,
    /// The `tick-broadcast.c` statics.
    pub broadcast: TickBroadcast,
    /// `tick_sched::check_clocks` bit 0 (the `tick_oneshot_notify`
    /// state; consumer is the tick-sched era).
    pub oneshot_check_clocks: bool,
}

impl Default for TickLayer {
    fn default() -> Self {
        Self {
            td: TickDevice::default(),
            do_timer_cpu: TICK_DO_TIMER_BOOT,
            next_period: 0,
            broadcast: TickBroadcast::default(),
            oneshot_check_clocks: false,
        }
    }
}

/// `cpumask_test_cpu`.
#[must_use]
pub const fn cpumask_test_cpu(cpu: usize, mask: Cpumask) -> bool {
    (mask >> cpu) & 1 != 0
}

/// `cpumask_equal` (single-word masks).
#[must_use]
pub const fn cpumask_equal(a: Cpumask, b: Cpumask) -> bool {
    a == b
}

/// `cpumask_empty`.
#[must_use]
pub const fn cpumask_empty(mask: Cpumask) -> bool {
    mask == 0
}

/// `tick_device_is_functional(dev)` (tick-internal.h:41-44): only
/// `CLOCK_EVT_FEAT_DUMMY` makes a device non-functional.
#[must_use]
pub fn tick_device_is_functional(dev: &ClockEventDevice) -> bool {
    dev.features & clockevents::feat::DUMMY == 0
}

/// `tick_is_broadcast_device(dev)` (tick-broadcast.c:220-223):
/// `dev && tick_broadcast_device.evtdev == dev`.
#[must_use]
pub fn tick_is_broadcast_device(broadcast: &TickBroadcast, dev: *const ClockEventDevice) -> bool {
    !dev.is_null() && core::ptr::eq(broadcast.dev.evtdev, dev)
}

/// `tick_broadcast_oneshot_active()` (tick-broadcast.c:1219-1222):
/// the broadcast device's mode is ONESHOT.
#[must_use]
pub fn tick_broadcast_oneshot_active(broadcast: &TickBroadcast) -> bool {
    broadcast.dev.mode == TickdevMode::Oneshot
}

/// `tick_oneshot_mode_active()` (tick-oneshot.c:121-130): the local
/// tick device's mode is ONESHOT.
#[must_use]
pub fn tick_oneshot_mode_active(layer: &TickLayer) -> bool {
    layer.td.mode == TickdevMode::Oneshot
}

/// `tick_periodic(cpu)` (tick-common.c:86-103) — the do_timer leg.
/// The `tick_next_period += TICK_NSEC` advance and `do_timer(1)` run
/// under `jiffies_lock` + `jiffies_seq` exactly as upstream
/// (:89-96); `update_wall_time()` (:99) runs through the injected
/// callback (F.6c: the payload wires `timekeeping::update_wall_time`
/// with the bound clock's read);
/// `update_process_times(user_mode(get_irq_regs()))` (:101) and
/// `profile_tick(CPU_PROFILING)` (:102) calls are RECORDED
/// OBLIGATIONS (module docs) — honestly absent, never faked.
pub fn tick_periodic(
    cpu: usize,
    layer: &mut TickLayer,
    update_wall_time: &mut dyn FnMut(),
) {
    if layer.do_timer_cpu == cpu as i32 {
        // raw_spin_lock(&jiffies_lock); write_seqcount_begin(&jiffies_seq);
        if !time_timer::jiffies_lock() {
            // A double-take is genuine state corruption upstream
            // also cannot survive — the payload treats false from
            // `jiffies_lock()` as its out-of-model condition.
            return;
        }
        time_timer::jiffies_seq_begin();

        // Keep track of the next tick event (:93).
        layer.next_period = clockevents::ktime_add_ns(layer.next_period, TICK_NSEC);

        time_timer::do_timer(1); // :95
        time_timer::jiffies_seq_end();
        time_timer::jiffies_unlock();
        update_wall_time(); // :99
    }
    // update_process_times(user_mode(get_irq_regs())); — RECORDED
    // OBLIGATION (scheduler/accounting era).
    // profile_tick(CPU_PROFILING); — RECORDED OBLIGATION.
}

/// `tick_handle_periodic(dev)` (tick-common.c:108-150) for
/// `smp_processor_id() == cpu`. `expected_handler` is the registered
/// `tick_handle_periodic` handler pointer (the `CONFIG_TICK_ONESHOT`
/// hijack check compares `dev->event_handler` against it, as
/// upstream); `now`/`valid_for_hres` supply the `ktime_get()` and
/// `timekeeping_valid_for_hres()` legs (module docs).
#[allow(clippy::too_many_arguments)] // upstream call-site legs, injected
pub fn tick_handle_periodic_core(
    dev: &mut ClockEventDevice,
    cpu: usize,
    layer: &mut TickLayer,
    expected_handler: CeHandler,
    now: &mut dyn FnMut() -> Ktime,
    valid_for_hres: &mut dyn FnMut() -> bool,
    update_wall_time: &mut dyn FnMut(),
    warn: &mut dyn FnMut(CeWarn),
) -> i32 {
    // ktime_t next = dev->next_event;
    let mut next = dev.next_event;

    dev.next_event_forced = 0; // :115
    tick_periodic(cpu, layer, update_wall_time); // :116

    // `IS_ENABLED(CONFIG_TICK_ONESHOT) &&
    //  dev->event_handler != tick_handle_periodic` — the
    // update_process_times->hrtimer_run_queues hijack leg (the
    // hijack path is a RECORDED OBLIGATION; the comparison itself is
    // exact).
    let hijacked = match dev.event_handler {
        // `fn_addr_eq` — the C `!=` on function pointers (a raw
        // `Option<CeHandler>` comparison trips the fn-ptr-equality
        // lint; the C semantics is address equality).
        Some(h) => !core::ptr::fn_addr_eq(h, expected_handler),
        None => true,
    };
    if hijacked {
        return 0;
    }

    if !dev.is_oneshot() {
        return 0;
    }

    // The periodic-in-oneshot-mode catch-up loop (:133-149):
    // unreachable in the golden family (hpet runs PERIODIC);
    // implemented so an oneshot-era device gets the real leg.
    loop {
        next = clockevents::ktime_add_ns(next, TICK_NSEC);

        if clockevents_program_event(dev, next, false, now, warn) == 0 {
            return 0;
        }
        // "Have to be careful here…" (:141-147)
        if valid_for_hres() {
            tick_periodic(cpu, layer, update_wall_time);
        }
    }
}

/// `tick_set_periodic_handler(dev, broadcast)`
/// (tick-broadcast.c:527-533): the `!broadcast` leg binds
/// `tick_handle_periodic`; the broadcast binding belongs to the
/// unported broadcast actuation (module docs) and reports
/// [`OUT_OF_MODEL`]. `handler` is the payload's
/// `tick_handle_periodic` glue.
pub fn tick_set_periodic_handler(
    dev: &mut ClockEventDevice,
    broadcast: bool,
    handler: CeHandler,
) -> i32 {
    if !broadcast {
        dev.event_handler = Some(handler);
        0
    } else {
        // `dev->event_handler = tick_handle_periodic_broadcast` —
        // unported (module docs).
        OUT_OF_MODEL
    }
}

/// `tick_setup_periodic(dev, broadcast)` (tick-common.c:155-182).
/// `handler`/`now`/`warn` as above; returns an i32 outcome (0 as
/// upstream's normal void exit, negative on the explicit boundaries).
pub fn tick_setup_periodic_core(
    dev: &mut ClockEventDevice,
    broadcast: bool,
    layer: &mut TickLayer,
    handler: CeHandler,
    now: &mut dyn FnMut() -> Ktime,
    warn: &mut dyn FnMut(CeWarn),
) -> i32 {
    if tick_set_periodic_handler(dev, broadcast, handler) != 0 {
        return OUT_OF_MODEL;
    }

    // Broadcast setup? — a non-functional (DUMMY) device exits here.
    if !tick_device_is_functional(dev) {
        return 0;
    }

    if dev.features & clockevents::feat::PERIODIC != 0
        && !tick_broadcast_oneshot_active(&layer.broadcast)
    {
        clockevents_switch_state(dev, clockevents::CeState::Periodic);
    } else {
        // The oneshot-emulation fallback (:169-181) reading
        // `tick_next_period` under `jiffies_seq`.
        let mut next;
        loop {
            let seq = time_timer::jiffies_seq_read_begin();
            next = layer.next_period;
            if !time_timer::jiffies_seq_retry(seq) {
                break;
            }
        }

        clockevents_switch_state(dev, clockevents::CeState::Oneshot);

        loop {
            if clockevents_program_event(dev, next, false, now, warn) == 0 {
                return 0;
            }
            next = clockevents::ktime_add_ns(next, TICK_NSEC);
        }
    }
    0
}

/// `tick_setup_oneshot(newdev, handler, next_event)`
/// (tick-oneshot.c:72-79).
pub fn tick_setup_oneshot_core(
    newdev: &mut ClockEventDevice,
    handler: CeHandler,
    next_event: Ktime,
    now: &mut dyn FnMut() -> Ktime,
    warn: &mut dyn FnMut(CeWarn),
) -> i32 {
    newdev.event_handler = Some(handler);
    clockevents_switch_state(newdev, clockevents::CeState::Oneshot);
    clockevents_program_event(newdev, next_event, true, now, warn)
}

/// The `irq_set_affinity` leg input of `tick_setup_device`
/// (upstream `irq_set_affinity(newdev->irq, cpumask)`,
/// tick-common.c:235): supplied by the payload (the affinity era
/// owns the descriptor lookup); never reached for a cpu-local device.
pub type SetAffinity<'a> = &'a mut dyn FnMut(i32, Cpumask);

/// `tick_setup_device(td, newdev, cpu, cpumask)`
/// (tick-common.c:185-262). `handler` is the
/// `tick_handle_periodic` glue; `oneshot_handler` the retained
/// per-device handler for the replacement leg (upstream carries the
/// `void (*)(struct clock_event_device *)` from the old device —
/// captured from `td.evtdev.event_handler`).
#[allow(clippy::too_many_arguments)]
pub fn tick_setup_device_core(
    layer: &mut TickLayer,
    newdev: &mut ClockEventDevice,
    cpu: usize,
    cpumask: Cpumask,
    handler: CeHandler,
    now: &mut dyn FnMut() -> Ktime,
    warn: &mut dyn FnMut(CeWarn),
    set_affinity: SetAffinity<'_>,
) -> i32 {
    let mut retained_handler: Option<CeHandler> = None;
    let mut next_event: Ktime = 0;

    // SAFETY: `td.evtdev` is a live device pointer or NULL (upstream
    // `tick_cpu_device.evtdev` invariant).
    if layer.td.evtdev.is_null() {
        // :200-225 — the do_timer handoff. The `#ifdef
        // CONFIG_NO_HZ_FULL` `tick_do_timer_boot_cpu` leg is absent
        // from the pinned config (`# CONFIG_NO_HZ_FULL is not
        // set`).
        if layer.do_timer_cpu == TICK_DO_TIMER_BOOT {
            layer.do_timer_cpu = cpu as i32; // :201
            layer.next_period = now(); // tick_next_period = ktime_get() :202
        }

        // "Startup in periodic mode first." (:230)
        layer.td.mode = TickdevMode::Periodic;
    } else {
        // The replacement capture legs (:245-248): handler/next_event
        // from the old device, then
        // `td->evtdev->event_handler = clockevents_handle_noop`.
        let cur = unsafe { &mut *layer.td.evtdev };
        retained_handler = cur.event_handler;
        next_event = cur.next_event;
        cur.event_handler = Some(clockevents::clockevents_handle_noop);
    }

    layer.td.evtdev = newdev; // :232

    // "When the device is not per cpu, pin the interrupt to the
    // current cpu" (:234-236).
    if !cpumask_equal(newdev.cpumask, cpumask) {
        set_affinity(newdev.irq, cpumask);
    }

    // "When the global broadcasting is active…" (:242-246):
    if tick_device_uses_broadcast(newdev, cpu, layer) != 0 {
        return 0;
    }

    let mode = layer.td.mode;
    if mode == TickdevMode::Periodic {
        tick_setup_periodic_core(newdev, false, layer, handler, now, warn)
    } else {
        // tick_setup_oneshot(newdev, handler, next_event) — the
        // retained handler is the old device's (never NULL on this
        // path upstream); the era's first setup is always periodic,
        // a NULL retained handler on a mode-switch is out of model.
        match retained_handler {
            Some(h) => tick_setup_oneshot_core(newdev, h, next_event, now, warn),
            None => OUT_OF_MODEL,
        }
    }
}

/// `tick_check_percpu(curdev, newdev, cpu)` (tick-common.c:272-286);
/// `irq_can_set_affinity` is the payload's descriptor query
/// (irq-core era).
pub fn tick_check_percpu(
    curdev: Option<&ClockEventDevice>,
    newdev: &ClockEventDevice,
    cpu: usize,
    irq_can_set_affinity: &dyn Fn(i32) -> bool,
) -> bool {
    if !cpumask_test_cpu(cpu, newdev.cpumask) {
        return false;
    }
    if cpumask_equal(newdev.cpumask, clockevents::cpumask_of(cpu)) {
        return true;
    }
    // "Check if irq affinity can be set" (:280):
    if newdev.irq >= 0 && !irq_can_set_affinity(newdev.irq) {
        return false;
    }
    // "Prefer an existing cpu local device" (:282-284):
    if let Some(c) = curdev {
        if cpumask_equal(c.cpumask, clockevents::cpumask_of(cpu)) {
            return false;
        }
    }
    true
}

/// `tick_check_preferred(curdev, newdev)` (tick-common.c:288-305).
pub fn tick_check_preferred(
    curdev: Option<&ClockEventDevice>,
    newdev: &ClockEventDevice,
    layer: &TickLayer,
) -> bool {
    // "Prefer oneshot capable device":
    if newdev.features & clockevents::feat::ONESHOT == 0 {
        if let Some(c) = curdev {
            if c.features & clockevents::feat::ONESHOT != 0 {
                return false;
            }
        }
        if tick_oneshot_mode_active(layer) {
            return false;
        }
    }

    // "Use the higher rated one, but prefer a CPU local device with
    // a lower rating than a non-CPU local device":
    match curdev {
        None => true,
        Some(c) => {
            newdev.rating > c.rating
                || !cpumask_equal(c.cpumask, newdev.cpumask)
        }
    }
}

/// `tick_check_replacement(curdev, newdev)` (tick-common.c:313-321).
pub fn tick_check_replacement(
    curdev: Option<&ClockEventDevice>,
    newdev: &ClockEventDevice,
    cpu: usize,
    layer: &TickLayer,
    irq_can_set_affinity: &dyn Fn(i32) -> bool,
) -> bool {
    if !tick_check_percpu(curdev, newdev, cpu, irq_can_set_affinity) {
        return false;
    }
    tick_check_preferred(curdev, newdev, layer)
}

/// `tick_device_uses_broadcast(dev, cpu)` (tick-broadcast.c:258-333)
/// functional path. The `!tick_device_is_functional` path
/// (`tick_broadcast_start_periodic`/`tick_broadcast_setup_oneshot`
/// actuation, tick-broadcast.c:271-281) belongs to the unported
/// broadcast machinery and reports [`OUT_OF_MODEL`].
pub fn tick_device_uses_broadcast(
    dev: &mut ClockEventDevice,
    cpu: usize,
    layer: &mut TickLayer,
) -> i32 {
    let bc_is_null = layer.broadcast.dev.evtdev.is_null();

    if !tick_device_is_functional(dev) {
        // DUMMY placeholder path — broadcast actuation unported
        // (module docs).
        return OUT_OF_MODEL;
    }

    // "Clear the broadcast bit for this cpu if the device is not
    // power state affected" (:284-288):
    if dev.features & clockevents::feat::C3STOP == 0 {
        layer.broadcast.mask &= !clockevents::cpumask_of(cpu);
    }
    // (the C3STOP branch installs `__tick_broadcast` — the broadcast
    // actuation era; no C3STOP device exists in this family.)

    // "Clear the broadcast bit if the CPU is not in periodic
    // broadcast on state" (:293-297):
    if !cpumask_test_cpu(cpu, layer.broadcast.on) {
        layer.broadcast.mask &= !clockevents::cpumask_of(cpu);
    }

    // `switch (tick_broadcast_device.mode)` (:299-329) — the static
    // zero-init makes this PERIODIC until the broadcast era changes
    // it.
    if layer.broadcast.dev.mode == TickdevMode::Periodic {
        // "If the system is in periodic mode, check whether the
        // broadcast device can be switched off now" (:304-307):
        if cpumask_empty(layer.broadcast.mask) && !bc_is_null {
            // SAFETY: upstream invariant — `evtdev` names a live
            // registered device.
            let bc = unsafe { &mut *layer.broadcast.dev.evtdev };
            clockevents_shutdown(bc);
        }
        // "…the periodic interrupt is delivered by the broadcast
        // device, if the broadcast device exists and is not hrtimer
        // based" (:318-320):
        if !bc_is_null {
            // SAFETY: as above (the bc slot is a live device).
            let bc_hrtimer = unsafe {
                (*layer.broadcast.dev.evtdev).features & clockevents::feat::HRTIMER
            } != 0;
            if !bc_hrtimer {
                return i32::from(cpumask_test_cpu(cpu, layer.broadcast.mask));
            }
        }
    } else if layer.broadcast.dev.mode == TickdevMode::Oneshot {
        // "If the system is in oneshot mode we can unconditionally
        // clear the oneshot mask bit…" (:310-316):
        // `tick_broadcast_clear_oneshot(cpu)`:
        layer.broadcast.oneshot_mask &= !clockevents::cpumask_of(cpu);
    }
    0
}

/// `tick_check_new_device(newdev)` (tick-common.c:326-361) against
/// the layer + the clockevents list globals (module docs).
#[allow(clippy::too_many_arguments)]
pub fn tick_check_new_device_core(
    newdev: &mut ClockEventDevice,
    cpu: usize,
    layer: &mut TickLayer,
    devices: &mut CeList,
    released: &mut CeList,
    handler: CeHandler,
    now: &mut dyn FnMut() -> Ktime,
    warn: &mut dyn FnMut(CeWarn),
    set_affinity: SetAffinity<'_>,
    irq_can_set_affinity: &dyn Fn(i32) -> bool,
) -> i32 {
    // curdev = td->evtdev (may be NULL).
    let curdev: *mut ClockEventDevice = layer.td.evtdev;

    // SAFETY: `curdev` is NULL or the currently bound live device
    // (upstream invariant); `newdev` is the caller's live device.
    let accept = tick_check_replacement(
        if curdev.is_null() {
            None
        } else {
            Some(unsafe { &*curdev })
        },
        newdev,
        cpu,
        layer,
        irq_can_set_affinity,
    );
    if !accept {
        // `goto out_bc` — `tick_install_broadcast_device` (the
        // broadcast actuation era, module docs): explicit boundary
        // rather than a silent skip (a device reaching this leg in
        // the golden family would mean the replacement math changed).
        return OUT_OF_MODEL;
    }

    // `try_module_get(newdev->owner)` — no module slots (module
    // docs; upstream: module-less always succeeds).

    // "Replace the eventually existing device…" (:344-350):
    let mut curdev_opt: Option<&mut ClockEventDevice> = if curdev.is_null() {
        None
    } else {
        Some(unsafe { &mut *curdev })
    };
    let curdev_ptr = curdev_opt.as_ref().map_or_else(core::ptr::null, |c| *c as *const ClockEventDevice);
    if tick_is_broadcast_device(&layer.broadcast, curdev_ptr) {
        if let Some(c) = curdev_opt.as_mut() {
            clockevents_shutdown(c);
        }
        curdev_opt = None; // `curdev = NULL`
    }
    clockevents_exchange_device_core(curdev_opt, Some(newdev), devices, released);
    let cpumask = clockevents::cpumask_of(cpu);
    let setup_ret = tick_setup_device_core(
        layer, newdev, cpu, cpumask, handler, now, warn, set_affinity,
    );
    if setup_ret != 0 {
        return setup_ret;
    }

    // `if (newdev->features & CLOCK_EVT_FEAT_ONESHOT)
    //      tick_oneshot_notify();` (:353-354): the `check_clocks`
    // bit state (module docs).
    if newdev.features & clockevents::feat::ONESHOT != 0 {
        layer.oneshot_check_clocks = true;
    }
    0
}

// ---------------------------------------------------------------------------
// The boot-CPU layer instance (upstream's per-cpu static + the
// tick-common/tick-broadcast file statics) for the payload.
// ---------------------------------------------------------------------------

/// The boot-CPU `tick_cpu_device` + globals + broadcast statics
/// (module docs). The payload runs with interrupts disabled during
/// registration (`clockevents_lock` discipline) and the tick handler
/// only mutates the `time-timer` jiffies/seq state and this layer on
/// the single boot CPU.
pub static mut TICK_LAYER: TickLayer = TickLayer {
    td: TickDevice {
        evtdev: core::ptr::null_mut(),
        mode: TickdevMode::Periodic,
    },
    do_timer_cpu: TICK_DO_TIMER_BOOT,
    next_period: 0,
    broadcast: TickBroadcast {
        dev: TickDevice {
            evtdev: core::ptr::null_mut(),
            mode: TickdevMode::Periodic,
        },
        mask: 0,
        on: 0,
        oneshot_mask: 0,
    },
    oneshot_check_clocks: false,
};

/// Mutable access to [`TICK_LAYER`] for the payload (single boot CPU;
/// see the static's safety comment).
#[must_use]
pub fn tick_layer() -> &'static mut TickLayer {
    // SAFETY: the static's documented single-boot-CPU discipline.
    unsafe { &mut *core::ptr::addr_of_mut!(TICK_LAYER) }
}
