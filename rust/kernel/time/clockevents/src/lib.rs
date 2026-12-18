// SPDX-License-Identifier: GPL-2.0
//! Ferrinux mirror of `kernel/time/clockevents.c` — the clock event
//! device object, the state machine, the mult/shift registration math
//! and the program/register legs (pinned v7.3.9).
//!
//! # Scope at F.7c (docs/design/f7c-first-live-irq-notes.md)
//!
//! Ported: `cev_delta2ns`/`clockevent_delta2ns`,
//! `__clockevents_switch_state`/`clockevents_switch_state`,
//! `clockevents_shutdown`, `clockevents_handle_noop`,
//! `clockevents_program_event` (with the `MIN_ADJUST` variant of
//! `clockevents_program_min_delta` — x86 selects
//! `CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST`, reference .config pinned),
//! `clockevents_notify_released`, `__clockevents_exchange_device`/
//! `clockevents_exchange_device`, `clockevents_config`,
//! `clockevents_config_and_register`, `clockevents_register_device`.
//! NOT ported (later-era subsystems, tracked absences —
//! docs/inventory/08): the unbind/`clockevents_replace` machinery,
//! `clockevents_{suspend,resume}`, `clockevents_update_freq`, the
//! `CLOCK_EVT_FEAT_HRTIMER`/`CLOCK_EVT_FEAT_CLOCKSOURCE_COUPLED`
//! programming legs (their device slots do not exist here at all —
//! a device claiming them is a loud [`OUT_OF_MODEL`], never a silent
//! pass; same discipline as the `irq_mask_ack` leg in `irq-core`).
//!
//! # Representation deviations (recorded)
//!
//! * `ktime_t` is `i64` (nanoseconds; `KTIME_MAX = i64::MAX`).
//!   `ktime_add_ns`/`ktime_sub` saturate exactly like the
//!   `ktime_add_ns`/`ktime_sub` clamps in `include/linux/ktime.h`.
//! * Upstream callbacks receive the `struct clock_event_device *` and
//!   recover their owner with `container_of` (e.g.
//!   `clockevent_to_channel`, hpet.c:336). Rust has no `container_of`:
//!   [`ClockEventDevice::backend_idx`] is the recorded stand-in — the
//!   payload arch glue indexes its backend-slot array with it, exactly
//!   as the C `container_of` resolves the channel.
//! * `struct cpumask *` members are single-word `u64` bitmasks (the
//!   pinned `CONFIG_NR_CPUS=64` makes the mask one word);
//!   `cpumask_of(cpu) = 1 << cpu`, `cpu_all_mask = !0`.
//! * `clockevent_devices`/`clockevents_released` are the fixed-slot
//!   [`CeList`] mirror of the C list heads (`list_add` prepends). The
//!   slot bound (8 devices) is a loud [`OUT_OF_MODEL`] boundary, never
//!   a silent drop. `dev->list` membership is the `list_attached`
//!   bit. `module_put/try_module_get` legs have no slots (no modules
//!   exist in this era; recorded).
//! * `clockevents_lock` (`raw_spin_lock_irqsave`) is structural at
//!   this pin: every registration site runs with interrupts disabled
//!   on the single boot CPU (upstream's own
//!   `WARN_ON(num_possible_cpus() > 1)` cpumask leg documents the
//!   single-CPU registration era).
//! * `WARN`/`WARN_ON` legs that merely print are surfaced through the
//!   caller-supplied [`CeWarn`] emit callback so the payload formats
//!   the byte-exact upstream text (and host tests pin the trigger
//!   conditions).
//! * The `clockevents_program_event` `ktime_get()` inputs are
//!   caller-supplied (`now`): the timekeeping core's monotonic clock
//!   is a RECORDED FUNCTIONAL OBLIGATION (inventory-08,
//!   `update_wall_time`), so the era caller supplies the frozen-boot
//!   epoch reading rather than the crate faking timekeeping.
#![no_std]

use clocksource::{clocks_calc_mult_shift, CONFIG_HZ, NSEC_PER_SEC};

/// `ktime_t` (include/linux/ktime.h: `s64` in the `KTIME_MSEC==NSEC`
/// scalar representation used here).
pub type Ktime = i64;

/// `KTIME_MAX` (include/linux/ktime.h).
pub const KTIME_MAX: Ktime = i64::MAX;

/// Sentinel return meaning "the device claims a feature whose
/// programming leg is not part of this representation" — the payload
/// maps it onto its out-of-model sentinel, never a silent success.
pub const OUT_OF_MODEL: i32 = i32::MIN;

/// `enum clock_event_state` (include/linux/clockchips.h:34-41,
/// discriminants in source order — the `%d` of the
/// `WARN_ONCE("Current state: %d\n", …)` messages).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum CeState {
    /// `CLOCK_EVT_STATE_DETACHED`.
    Detached = 0,
    /// `CLOCK_EVT_STATE_SHUTDOWN`.
    Shutdown = 1,
    /// `CLOCK_EVT_STATE_PERIODIC`.
    Periodic = 2,
    /// `CLOCK_EVT_STATE_ONESHOT`.
    Oneshot = 3,
    /// `CLOCK_EVT_STATE_ONESHOT_STOPPED`.
    OneshotStopped = 4,
}

/// `CLOCK_EVT_FEAT_PERIODIC` … `CLOCK_EVT_FEAT_HRTIMER`
/// (include/linux/clockchips.h:46-68).
pub mod feat {
    /// `CLOCK_EVT_FEAT_PERIODIC` (0x000001).
    pub const PERIODIC: u32 = 0x0000_0001;
    /// `CLOCK_EVT_FEAT_ONESHOT` (0x000002).
    pub const ONESHOT: u32 = 0x0000_0002;
    /// `CLOCK_EVT_FEAT_CLOCKSOURCE_COUPLED` (0x000004).
    pub const CLOCKSOURCE_COUPLED: u32 = 0x0000_0004;
    /// `CLOCK_EVT_FEAT_C3STOP` (0x000008).
    pub const C3STOP: u32 = 0x0000_0008;
    /// `CLOCK_EVT_FEAT_DUMMY` (0x000010).
    pub const DUMMY: u32 = 0x0000_0010;
    /// `CLOCK_EVT_FEAT_DYNIRQ` (0x000020).
    pub const DYNIRQ: u32 = 0x0000_0020;
    /// `CLOCK_EVT_FEAT_PERCPU` (0x000040).
    pub const PERCPU: u32 = 0x0000_0040;
    /// `CLOCK_EVT_FEAT_HRTIMER` (0x000080).
    pub const HRTIMER: u32 = 0x0000_0080;
}

/// `cpumask` word representation (module docs).
pub type Cpumask = u64;

/// `cpumask_of(cpu)`.
#[must_use]
pub const fn cpumask_of(cpu: usize) -> Cpumask {
    1u64 << cpu
}

/// `cpu_all_mask` (the `CONFIG_NR_CPUS=64` all-ones word).
pub const CPU_ALL_MASK: Cpumask = u64::MAX;

/// `event_handler` — `void (*event_handler)(struct
/// clock_event_device *)` (clockchips.h:104).
pub type CeHandler = fn(&mut ClockEventDevice);

/// `set_next_event` — `int (*set_next_event)(unsigned long evt,
/// struct clock_event_device *)` (clockchips.h:105).
pub type CeSetNextEvent = fn(delta: u32, dev: &mut ClockEventDevice) -> i32;

/// `set_state_*` — `int (*set_state_X)(struct clock_event_device *)`
/// (clockchips.h:117-121).
pub type CeSetState = fn(dev: &mut ClockEventDevice) -> i32;

/// `struct clock_event_device` (include/linux/clockchips.h:103-136)
/// for the F.7c era. Unported slots (`set_next_ktime`,
/// `set_next_coupled`, `cs_id`, `broadcast`, `suspend`, `resume`,
/// `bound_on`, `owner`, `tick_resume`) are module-doc obligations;
/// `tick_resume` lives in the arch backend (hpet resume era).
pub struct ClockEventDevice {
    /// `event_handler` — assigned by the framework
    /// (`tick_set_periodic_handler`, `clockevents_handle_noop`).
    pub event_handler: Option<CeHandler>,
    /// `set_next_event`.
    pub set_next_event: Option<CeSetNextEvent>,
    /// `next_event` — local storage for the next event in oneshot
    /// mode (also read by `tick_handle_periodic`).
    pub next_event: Ktime,
    /// `max_delta_ns`.
    pub max_delta_ns: u64,
    /// `min_delta_ns`.
    pub min_delta_ns: u64,
    /// `mult` — nanosecond to cycles multiplicator.
    pub mult: u32,
    /// `shift`.
    pub shift: u32,
    /// `state_use_accessors` — only through the accessors below
    /// (`clockevent_set_state`/`clockevent_get_state`).
    pub state: CeState,
    /// `features`.
    pub features: u32,
    /// `next_event_forced` (unsigned int 0/1).
    pub next_event_forced: u32,
    /// `retries` (unsigned long).
    pub retries: u64,
    /// `set_state_periodic`.
    pub set_state_periodic: Option<CeSetState>,
    /// `set_state_oneshot`.
    pub set_state_oneshot: Option<CeSetState>,
    /// `set_state_oneshot_stopped`.
    pub set_state_oneshot_stopped: Option<CeSetState>,
    /// `set_state_shutdown`.
    pub set_state_shutdown: Option<CeSetState>,
    /// `min_delta_ticks`.
    pub min_delta_ticks: u64,
    /// `max_delta_ticks`.
    pub max_delta_ticks: u64,
    /// `name` (the `const char *`; kept as bytes for the `KERN_*`
    /// formatters).
    pub name: &'static [u8],
    /// `rating`.
    pub rating: i32,
    /// `irq`.
    pub irq: i32,
    /// `cpumask` (word representation; `0` models the `NULL` pre-set
    /// leg in `clockevents_register_device`).
    pub cpumask: Cpumask,
    /// `list` node membership: attached to `clockevent_devices`
    /// (module docs).
    pub list_attached: bool,
    /// `container_of` stand-in (module docs): the backend slot the
    /// arch callbacks index.
    pub backend_idx: usize,
}

impl ClockEventDevice {
    /// The zero-state device (`state` starts `DETACHED` like the C
    /// static's `state_use_accessors` after
    /// `clockevents_register_device`'s `clockevent_set_state`; the
    /// caller sets it explicitly per upstream ordering).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            event_handler: None,
            set_next_event: None,
            next_event: 0,
            max_delta_ns: 0,
            min_delta_ns: 0,
            mult: 0,
            shift: 0,
            state: CeState::Detached,
            features: 0,
            next_event_forced: 0,
            retries: 0,
            set_state_periodic: None,
            set_state_oneshot: None,
            set_state_oneshot_stopped: None,
            set_state_shutdown: None,
            min_delta_ticks: 0,
            max_delta_ticks: 0,
            name: b"",
            rating: 0,
            irq: -1,
            cpumask: 0,
            list_attached: false,
            backend_idx: 0,
        }
    }

    /// `clockevent_state_detached(dev)`.
    #[must_use]
    pub fn is_detached(&self) -> bool {
        self.state == CeState::Detached
    }
    /// `clockevent_state_shutdown(dev)`.
    #[must_use]
    pub fn is_shutdown(&self) -> bool {
        self.state == CeState::Shutdown
    }
    /// `clockevent_state_periodic(dev)`.
    #[must_use]
    pub fn is_periodic(&self) -> bool {
        self.state == CeState::Periodic
    }
    /// `clockevent_state_oneshot(dev)`.
    #[must_use]
    pub fn is_oneshot(&self) -> bool {
        self.state == CeState::Oneshot
    }
}

impl Default for ClockEventDevice {
    fn default() -> Self {
        Self::new()
    }
}

/// `ktime_add_ns(ktime, nsec)` with the `KTIME_MAX` saturation
/// (ktime.h).
#[must_use]
pub fn ktime_add_ns(kt: Ktime, nsec: u64) -> Ktime {
    kt.saturating_add(i64::try_from(nsec).unwrap_or(i64::MAX))
}

/// The print-only `WARN` legs of the framework (see module docs).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CeWarn {
    /// `clockevents_register_device`:
    /// `WARN(1, "%s cpumask == cpu_all_mask, using cpu_possible_mask
    /// instead\n", dev->name)` (clockevents.c:494-497).
    CpumaskAllMask {
        /// `dev->name`.
        name: &'static [u8],
    },
    /// `clockevents_program_min_delta`/`clockevents_increase_min_delta`
    /// (MIN_ADJUST variant): `printk_deferred(KERN_WARNING "CE: %s
    /// increased min_delta_ns to %llu nsec\n", …)` (:220-223).
    MinDeltaIncreased {
        /// `dev->name` (upstream prints `"?"` for NULL — the Ferrinux
        /// `name` is never NULL).
        name: &'static [u8],
        /// The new `min_delta_ns`.
        min_ns: u64,
    },
    /// `clockevents_increase_min_delta`:
    /// `printk_deferred(KERN_WARNING "CE: Reprogramming failure.
    /// Giving up\n")` (:201-202).
    ReprogrammingFailure,
}

/// `cev_delta2ns(latch, evt, ismax)` (clockevents.c:35-79) — the
/// latch→ns scaled conversion with the overflow sanity check, the
/// `mult - 1` rounding add (with the `ismax`/`mult > 1<<shift`
/// exclusions and the u64-overflow guard) and the 1µs floor.
pub fn cev_delta2ns(latch: u64, evt: &mut ClockEventDevice, ismax: bool) -> u64 {
    let mut clc = latch << evt.shift;
    // `if (WARN_ON(!evt->mult)) evt->mult = 1;` — the corrective leg
    // (the WARN print itself is unreachable in the golden family:
    // every registration computes a nonzero mult).
    if evt.mult == 0 {
        evt.mult = 1;
    }
    let rnd = u64::from(evt.mult) - 1;

    // Upper bound sanity check: a shifted-out latch means the `<<
    // shift` overflowed — clamp to ~0ULL.
    if (clc >> evt.shift) != latch {
        clc = u64::MAX;
    }

    // Rounding add unless: u64 overflow, or (ismax and mult > 1<<shift).
    let fits = u64::MAX - clc > rnd;
    let want_add = !ismax || u64::from(evt.mult) <= (1u64 << evt.shift);
    if fits && want_add {
        clc += rnd;
    }

    clc /= u64::from(evt.mult);

    // "Deltas less than 1usec are pointless noise"
    if clc > 1000 {
        clc
    } else {
        1000
    }
}

/// `clockevent_delta2ns(latch, evt)` (clockevents.c:87-90).
#[must_use]
pub fn clockevent_delta2ns(latch: u64, evt: &mut ClockEventDevice) -> u64 {
    cev_delta2ns(latch, evt, false)
}

/// `__clockevents_switch_state(dev, state)` (clockevents.c:92-141).
pub fn clockevents_switch_state_inner(
    dev: &mut ClockEventDevice,
    state: CeState,
) -> i32 {
    if dev.features & feat::DUMMY != 0 {
        return 0;
    }

    // "On state transitions clear the forced flag unconditionally"
    dev.next_event_forced = 0;

    match state {
        CeState::Detached | CeState::Shutdown => {
            if let Some(cb) = dev.set_state_shutdown {
                return cb(dev);
            }
            0
        }
        CeState::Periodic => {
            // "Core internal bug"
            if dev.features & feat::PERIODIC == 0 {
                return -ENOSYS;
            }
            if let Some(cb) = dev.set_state_periodic {
                return cb(dev);
            }
            0
        }
        CeState::Oneshot => {
            if dev.features & feat::ONESHOT == 0 {
                return -ENOSYS;
            }
            if let Some(cb) = dev.set_state_oneshot {
                return cb(dev);
            }
            0
        }
        CeState::OneshotStopped => {
            // `WARN_ONCE(!clockevent_state_oneshot(dev), "Current
            // state: %d\n", …)` → -EINVAL: the payload maps the
            // WARN-condition to its sentinel via the negative return
            // plus the state visible to the caller.
            if !dev.is_oneshot() {
                return -EINVAL;
            }
            if let Some(cb) = dev.set_state_oneshot_stopped {
                return cb(dev);
            }
            -ENOSYS
        }
    }
}

/// `clockevents_switch_state(dev, state)` (clockevents.c:148-165):
/// only on actual transition; a successful callback commits the
/// state; the oneshot `mult == 0` fixup.
pub fn clockevents_switch_state(dev: &mut ClockEventDevice, state: CeState) {
    if dev.state != state {
        if clockevents_switch_state_inner(dev, state) != 0 {
            return;
        }
        dev.state = state;

        // "A nsec2cyc multiplicator of 0 is invalid and we'd crash on
        // it, so fix it up and emit a warning" (the WARN print is a
        // recorded leg — never triggered after `clockevents_config`).
        if dev.is_oneshot() && dev.mult == 0 {
            dev.mult = 1;
        }
    }
}

/// `clockevents_shutdown(dev)` (clockevents.c:171-177).
pub fn clockevents_shutdown(dev: &mut ClockEventDevice) {
    clockevents_switch_state(dev, CeState::Shutdown);
    dev.next_event = KTIME_MAX;
    dev.next_event_forced = 0;
}

/// `clockevents_handle_noop(dev)` (clockevents.c:182-184) — the empty
/// noop handler installed on replaced devices.
pub fn clockevents_handle_noop(_dev: &mut ClockEventDevice) {}

/// `MIN_DELTA_LIMIT` (`NSEC_PER_SEC / HZ`, clockevents.c:194 under
/// `CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST` — SELECTED by x86
/// (arch/x86/Kconfig:169, present in the pinned .config)).
#[must_use]
pub const fn min_delta_limit() -> u64 {
    NSEC_PER_SEC / CONFIG_HZ as u64
}

/// `clockevents_increase_min_delta(dev)` (clockevents.c:200-229,
/// MIN_ADJUST variant): the limit check, the `< 5000 → 5000` /
/// `+= min_delta_ns >> 1` ramp, the limit clamp and the warning.
/// Returns `false` for the `-ETIME` (limit reached) outcome.
fn clockevents_increase_min_delta(
    dev: &mut ClockEventDevice,
    warn: &mut dyn FnMut(CeWarn),
) -> bool {
    if dev.min_delta_ns >= min_delta_limit() {
        warn(CeWarn::ReprogrammingFailure);
        dev.next_event = KTIME_MAX;
        return false;
    }

    if dev.min_delta_ns < 5000 {
        dev.min_delta_ns = 5000;
    } else {
        dev.min_delta_ns += dev.min_delta_ns >> 1;
    }
    if dev.min_delta_ns > min_delta_limit() {
        dev.min_delta_ns = min_delta_limit();
    }

    warn(CeWarn::MinDeltaIncreased {
        name: dev.name,
        min_ns: dev.min_delta_ns,
    });
    true
}

/// `clockevents_program_min_delta(dev)` (clockevents.c:236-268,
/// MIN_ADJUST variant): three attempts at `min_delta_ns`, then the
/// increase loop. `now` supplies the `ktime_get()` reading (module
/// docs). Returns 0 on success, `-ETIME` when the loop failed.
fn clockevents_program_min_delta(
    dev: &mut ClockEventDevice,
    now: &mut dyn FnMut() -> Ktime,
    warn: &mut dyn FnMut(CeWarn),
) -> i32 {
    let mut i = 0u32;
    loop {
        // `delta = dev->min_delta_ns;` (unsigned long long)
        let delta = dev.min_delta_ns;
        dev.next_event = ktime_add_ns(now(), delta);

        if dev.is_shutdown() {
            return 0;
        }

        dev.retries += 1;
        let clc = (delta.wrapping_mul(u64::from(dev.mult)) >> dev.shift) as u32;
        if let Some(set_next) = dev.set_next_event {
            if set_next(clc, dev) == 0 {
                return 0;
            }
        }

        i += 1;
        if i > 2 {
            // "We tried 3 times to program the device with the given
            // min_delta_ns. Try to increase the minimum delta, if
            // that fails as well get out of here."
            if !clockevents_increase_min_delta(dev, warn) {
                return -ETIME;
            }
            i = 0;
        }
    }
}

/// `clockevents_program_event(dev, expires, force)`
/// (clockevents.c:336-386). `now` supplies `ktime_get()` (module
/// docs). Returns 0 on success, `-ETIME` when the event is in the
/// past, or [`OUT_OF_MODEL`] for the unported `HRTIMER`/`COUPLED`
/// programming legs (never silently skipped).
pub fn clockevents_program_event(
    dev: &mut ClockEventDevice,
    expires: Ktime,
    force: bool,
    now: &mut dyn FnMut() -> Ktime,
    warn: &mut dyn FnMut(CeWarn),
) -> i32 {
    // `WARN_ON_ONCE(expires < 0)` — the return leg is exact; the
    // once-print is a recorded no-op for the era's log family.
    if expires < 0 {
        return -ETIME;
    }

    dev.next_event = expires;

    if dev.is_shutdown() {
        return 0;
    }

    // `WARN_ONCE(!clockevent_state_oneshot(dev), …)` — prints and
    // CONTINUES upstream; state stays observable to the caller.

    // The unported programming legs (module docs): a device CLAIMING
    // them is out of model, never silently ignored.
    if dev.features & feat::HRTIMER != 0 {
        return OUT_OF_MODEL; // dev->set_next_ktime — no slot.
    }
    if dev.features & feat::CLOCKSOURCE_COUPLED != 0 {
        return OUT_OF_MODEL; // clockevent_set_next_coupled — no slot.
    }

    // `delta = ktime_to_ns(ktime_sub(expires, ktime_get()))`
    let delta: i64 = expires.saturating_sub(now());

    // "Required for tick_periodic() during early boot"
    if delta <= 0 && !force {
        return -ETIME;
    }

    if delta > dev.min_delta_ns as i64 {
        let mut d = delta;
        if d > dev.max_delta_ns as i64 {
            d = dev.max_delta_ns as i64;
        }
        let cycles = ((d as u64)
            .wrapping_mul(u64::from(dev.mult))
            >> dev.shift) as u32;
        if let Some(set_next) = dev.set_next_event {
            if set_next(cycles, dev) == 0 {
                dev.next_event_forced = 0;
                return 0;
            }
        }
    }

    if dev.next_event_forced != 0 {
        return 0;
    }

    let mut failed = true;
    if let Some(set_next) = dev.set_next_event {
        failed = set_next(dev.min_delta_ticks as u32, dev) != 0;
    }
    if failed && (!force || clockevents_program_min_delta(dev, now, warn) != 0) {
        return -ETIME;
    }
    dev.next_event_forced = 1;
    0
}

/// The fixed-slot mirror of `clockevent_devices` /
/// `clockevents_released` (see module docs).
pub struct CeList {
    /// Upstream list order (`list_add` prepends → index 0 is head).
    pub slots: [*mut ClockEventDevice; CE_LIST_SLOTS],
    /// Length.
    pub count: usize,
}

/// The slot bound (module docs) — exceeding it is [`OUT_OF_MODEL`].
pub const CE_LIST_SLOTS: usize = 8;

impl Default for CeList {
    fn default() -> Self {
        Self::new()
    }
}

impl CeList {
    /// The empty list (`LIST_HEAD`).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            slots: [core::ptr::null_mut(); CE_LIST_SLOTS],
            count: 0,
        }
    }

    /// `list_empty`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// `list_add(&dev->list, &head)` — prepend. Returns false when
    /// the slot bound is exhausted (loud boundary).
    pub fn add(&mut self, dev: &mut ClockEventDevice) -> bool {
        if self.count >= CE_LIST_SLOTS {
            return false;
        }
        let mut i = self.count;
        while i > 0 {
            self.slots[i] = self.slots[i - 1];
            i -= 1;
        }
        self.slots[0] = dev;
        self.count += 1;
        dev.list_attached = true;
        true
    }

    /// Drop the entry at `idx` (used by the exchange/notify legs that
    /// already hold the device identity).
    fn remove_at(&mut self, idx: usize) {
        let mut i = idx;
        while i + 1 < self.count {
            self.slots[i] = self.slots[i + 1];
            i += 1;
        }
        self.count -= 1;
        self.slots[self.count] = core::ptr::null_mut();
    }
}

/// The `tick_check_new_device` leg of `clockevents_register_device`/
/// `clockevents_notify_released`. Upstream `tick-common.c` calls into
/// `clockevents.c` and back; crates may not mutually depend, so the
/// tick layer enters as an explicit parameter (recorded deviation).
pub trait TickControl {
    /// `tick_check_new_device(newdev)` (tick-common.c:326).
    fn tick_check_new_device(&mut self, newdev: &mut ClockEventDevice);
}

/// `clockevents_notify_released()` (clockevents.c:395-413): drain the
/// released list, moving each device back into the devices list and
/// re-running `tick_check_new_device`. The [`OUT_OF_MODEL`] return is
/// the [`CE_LIST_SLOTS`] boundary (an artifact of the fixed-slot
/// representation — upstream's list is unbounded).
pub fn clockevents_notify_released(
    devices: &mut CeList,
    released: &mut CeList,
    tick: &mut dyn TickControl,
) -> i32 {
    while !released.is_empty() {
        // `dev = list_entry(clockevents_released.next, …); list_move
        // (&dev->list, &clockevent_devices); tick_check_new_device(dev);`
        let dev = released.slots[0];
        // SAFETY: upstream list invariant (see `CeList`).
        let r = unsafe { &mut *dev };
        released.remove_at(0);
        if !devices.add(r) {
            return OUT_OF_MODEL;
        }
        tick.tick_check_new_device(r);
    }
    0
}

/// `__clockevents_exchange_device(old, new)` (clockevents.c:186-203):
/// the old device DETACHED and moved to the released list; the new
/// one `WARN_ON(!detached)` + shutdown. `module_put(old->owner)` has
/// no slot (no modules this era; recorded).
pub fn clockevents_exchange_device_core(
    old: Option<&mut ClockEventDevice>,
    new: Option<&mut ClockEventDevice>,
    devices: &mut CeList,
    released: &mut CeList,
) {
    if let Some(old) = old {
        clockevents_switch_state(old, CeState::Detached);
        // `list_move(&old->list, &clockevents_released)`: old leaves
        // the devices list.
        let p = old as *mut ClockEventDevice;
        for i in 0..devices.count {
            if devices.slots[i] == p {
                devices.remove_at(i);
                break;
            }
        }
        if released.count < CE_LIST_SLOTS {
            let mut j = released.count;
            while j > 0 {
                released.slots[j] = released.slots[j - 1];
                j -= 1;
            }
            released.slots[0] = p;
            released.count += 1;
        }
    }

    if let Some(new) = new {
        // `WARN_ON(!clockevent_state_detached(new))` — print-only,
        // state check preserved by the caller's era contract
        // (register sets DETACHED first).
        clockevents_shutdown(new);
    }
}

/// The `clockevents_register_device` core with the upstream globals
/// passed explicitly (module docs; host tests drive this form).
pub fn clockevents_register_device_core(
    dev: &mut ClockEventDevice,
    devices: &mut CeList,
    released: &mut CeList,
    tick: &mut dyn TickControl,
    cpu: usize,
    possible_cpus: usize,
    warn: &mut dyn FnMut(CeWarn),
) -> i32 {
    // "Initialize state to DETACHED"
    dev.state = CeState::Detached;

    if dev.cpumask == 0 {
        // `WARN_ON(num_possible_cpus() > 1)` — print-only in the
        // single-CPU era (possible_cpus == 1 here).
        let _ = possible_cpus;
        // `dev->cpumask = cpumask_of(smp_processor_id())` — the boot
        // era's `cpu_possible_mask` is the boot CPU (secondary
        // enumeration is the later `smp_prepare_cpus` era).
        dev.cpumask = cpumask_of(cpu);
    }

    if dev.cpumask == CPU_ALL_MASK {
        warn(CeWarn::CpumaskAllMask { name: dev.name });
        dev.cpumask = cpumask_of(cpu);
    }

    // `raw_spin_lock_irqsave(&clockevents_lock, flags)` — structural
    // (module docs).
    if !devices.add(dev) {
        return OUT_OF_MODEL; // slot bound (never a silent drop).
    }
    tick.tick_check_new_device(dev);
    clockevents_notify_released(devices, released, tick)
}

/// `clockevents_config(dev, freq)` (clockevents.c:531-552): the
/// ONESHOT gate, the `sec` clamp and the `mult/shift` +
/// `min/max_delta_ns` derivation.
pub fn clockevents_config(dev: &mut ClockEventDevice, freq: u32) {
    if dev.features & feat::ONESHOT == 0 {
        return;
    }

    let mut sec = dev.max_delta_ticks / u64::from(freq);
    if sec == 0 {
        sec = 1;
    } else if sec > 600 && dev.max_delta_ticks > u32::MAX as u64 {
        sec = 600;
    }

    // `clockevents_calc_mult_shift(dev, freq, sec)`
    // (clockchips.h:198-202): `clocks_calc_mult_shift(&ce->mult,
    // &ce->shift, NSEC_PER_SEC, freq, maxsec)` — INVERTED from the
    // clocksource direction (ns → device ticks).
    let (mult, shift) = clocks_calc_mult_shift(NSEC_PER_SEC as u32, freq, sec as u32);
    dev.mult = mult;
    dev.shift = shift;
    dev.min_delta_ns = cev_delta2ns(dev.min_delta_ticks, dev, false);
    dev.max_delta_ns = cev_delta2ns(dev.max_delta_ticks, dev, true);
}

/// `clockevents_config_and_register(dev, freq, min_delta, max_delta)`
/// (clockevents.c:562-571) — core form (explicit globals).
#[allow(clippy::too_many_arguments)]
pub fn clockevents_config_and_register_core(
    dev: &mut ClockEventDevice,
    freq: u32,
    min_delta: u64,
    max_delta: u64,
    devices: &mut CeList,
    released: &mut CeList,
    tick: &mut dyn TickControl,
    cpu: usize,
    possible_cpus: usize,
    warn: &mut dyn FnMut(CeWarn),
) -> i32 {
    dev.min_delta_ticks = min_delta;
    dev.max_delta_ticks = max_delta;
    clockevents_config(dev, freq);
    clockevents_register_device_core(dev, devices, released, tick, cpu, possible_cpus, warn)
}

// ---------------------------------------------------------------------------
// The upstream file-scope globals for the payload (module docs):
// `static LIST_HEAD(clockevent_devices); static LIST_HEAD(clockevents_released);`
// ---------------------------------------------------------------------------

/// `clockevent_devices` — the payload registration era runs
/// single-threaded with interrupts disabled (`clockevents_lock` is
/// structural per module docs).
static mut CLOCKEVENT_DEVICES: CeList = CeList::new();
/// `clockevents_released`.
static mut CLOCKEVENTS_RELEASED: CeList = CeList::new();

/// Mutable access to the two upstream file-scope list heads for the
/// payload's `TickControl` glue (which forwards them to
/// `tick::tick_check_new_device_core` — the upstream `tick_check_new_device`
/// sees `clockevent_devices`/`clockevents_released` as the SAME
/// translation-unit globals). Same single-boot-CPU discipline as
/// [`clockevents_config_and_register`].
pub fn clockevent_lists() -> (&'static mut CeList, &'static mut CeList) {
    // SAFETY: file-scope list heads; the payload runs every era
    // touching them with interrupts disabled (module docs).
    unsafe {
        (
            &mut *core::ptr::addr_of_mut!(CLOCKEVENT_DEVICES),
            &mut *core::ptr::addr_of_mut!(CLOCKEVENTS_RELEASED),
        )
    }
}

/// `clockevents_config_and_register(&dev, freq, min_delta,
/// max_delta)` against the crate's upstream-global mirror.
#[allow(clippy::too_many_arguments)]
pub fn clockevents_config_and_register(
    dev: &mut ClockEventDevice,
    freq: u32,
    min_delta: u64,
    max_delta: u64,
    tick: &mut dyn TickControl,
    cpu: usize,
    possible_cpus: usize,
    warn: &mut dyn FnMut(CeWarn),
) -> i32 {
    // SAFETY: upstream file-scope list heads; single boot CPU with
    // interrupts disabled at every payload call site (module docs).
    // The `addr_of_mut!` raw-pointer pattern is the repo's established
    // static-mut access (no `static_mut_refs`).
    unsafe {
        let devices = &mut *core::ptr::addr_of_mut!(CLOCKEVENT_DEVICES);
        let released = &mut *core::ptr::addr_of_mut!(CLOCKEVENTS_RELEASED);
        clockevents_config_and_register_core(
            dev,
            freq,
            min_delta,
            max_delta,
            devices,
            released,
            tick,
            cpu,
            possible_cpus,
            warn,
        )
    }
}

/// `clockevents_exchange_device(old, new)` against the crate's
/// upstream-global list mirror (payload tick layer).
pub fn clockevents_exchange_device(
    old: Option<&mut ClockEventDevice>,
    new: Option<&mut ClockEventDevice>,
) {
    // SAFETY: as above.
    unsafe {
        let devices = &mut *core::ptr::addr_of_mut!(CLOCKEVENT_DEVICES);
        let released = &mut *core::ptr::addr_of_mut!(CLOCKEVENTS_RELEASED);
        clockevents_exchange_device_core(old, new, devices, released);
    }
}

/// `-ENOSYS` (include/uapi/asm-generic/errno.h) for the feature-gate
/// legs.
pub const ENOSYS: i32 = 38;
/// `-EINVAL`.
pub const EINVAL: i32 = 22;
/// `-ETIME` (uapi asm-generic/errno.h: `TIMER` 62).
pub const ETIME: i32 = 62;
