//! The `timer_list` wheel core — `kernel/time/timer.c` (pinned
//! v7.3.9): `timer_setup`, `add_timer`, `del_timer`,
//! `del_timer_sync`, `mod_timer`, `run_timer_softirq`,
//! `timer_pending`.
//!
//! Model shape (single boot CPU, allocation-free): the wheel is
//! a fixed-capacity registry of `Timer` handles keyed by a
//! monotonic id; `now` is supplied by the caller (the payload
//! passes `JIFFIES_64`; upstream `run_timer_softirq` reads the
//! live `jiffies` under `jiffies_lock`). Expiry is the
//! wrap-safe `time_after_eq(now, expires)` test, and firing
//! order is by `expires` (ties: registration order — the
//! upstream hash wheel is order-unspecified within a slot).
//!
//! Recorded absences: the per-CPU `timer_base` hash wheel
//! (`TIMER_VEC_SIZE` 256-slot `timer_vec`, `next_expiry`
//! maintenance, `timer_stats`/`timer_base_list`), the
//! IRQ-context `del_timer_sync` wait (single-threaded: the
//! callback cannot run concurrently), and the softirq dispatch
//! (`run_timer_softirq` is called directly by the exercise;
//! `__do_softirq` TIMER_SOFTIRQ integration is the next leg).
//! `TIMER_IRQSAFE`/`TIMER_DEFERRED_OK` state bits are carried
//! verbatim; their dispatch consequences are recorded.

use crate::{time_after_eq, JIFFIES_64};

/// `TIMER_IRQSAFE` (include/linux/timer.h:39).
pub const TIMER_IRQSAFE: u32 = 1 << 1;
/// `TIMER_DEFERRED_OK` (include/linux/timer.h:42).
pub const TIMER_DEFERRED_OK: u32 = 1 << 2;
/// `TIMER_INACTIVE` (timer.h:45).
pub const TIMER_INACTIVE: u32 = 0;
/// `TIMER_PENDING` (timer.h:48).
pub const TIMER_PENDING: u32 = 1 << 0;

/// Capacity of the static timer registry (the fixture's boot
/// era arms a handful of timers; overflow refuses with
/// `Err(())` — the C `AE_NO_MEMORY`-class exhaustion, never a
/// silent drop).
pub const TIMER_MAX: usize = 64;

/// The timer callback (C: `void (*function)(struct timer_list *)`
/// — the `data` field carries the timer's identity here).
pub type TimerFn = fn(u64);

/// `struct timer_list` (include/linux/timer.h:100-118) minus
/// the `entry` list node (the registry array is the list).
#[derive(Clone, Copy, Debug)]
pub struct Timer {
    /// `expires` — the jiffies tick at which the timer fires.
    pub expires: u64,
    /// `function` — the callback.
    pub function: Option<TimerFn>,
    /// `data` — the opaque cookie passed to the callback.
    pub data: u64,
    /// `state` — TIMER_INACTIVE / TIMER_PENDING + the
    /// IRQSAFE / DEFERRED_OK flag bits.
    pub state: u32,
    /// Registry slot id (the upstream `timer->entry` identity).
    pub id: u32,
}

impl Timer {
    /// The all-inactive zero state (C's `DEFINE_TIMER` with no
    /// function yet).
    pub const fn new() -> Self {
        Timer {
            expires: 0,
            function: None,
            data: 0,
            state: TIMER_INACTIVE,
            id: u32::MAX,
        }
    }
}

impl Default for Timer {
    fn default() -> Self {
        Self::new()
    }
}

/// Why `add_timer` / `mod_timer` refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelErr {
    /// No callback installed (`timer_setup` never ran).
    NoFunction,
    /// Already pending in the registry (the C `WARN_ON` leg).
    AlreadyPending,
    /// The registry is at `TIMER_MAX` capacity.
    Full,
}

/// `timer_setup(timer, function, flags)` (timer.h:158-166):
/// store the callback + data and initialize `state` from the
/// flag bits (IRQSAFE / DEFERRED_OK only; PENDING is set by
/// `add_timer`).
pub fn timer_setup(timer: &mut Timer, function: TimerFn, flags: u32) {
    timer.function = Some(function);
    timer.state = flags & (TIMER_IRQSAFE | TIMER_DEFERRED_OK);
}

/// `timer_pending(timer)` (timer.h:137-139): the handle's
/// state mirror. The registry is the source of truth for
/// pendingness; every wheel op on a handle re-syncs its
/// mirror, so this is accurate immediately after any
/// `add_timer`/`del_timer`/`mod_timer` on the handle. A
/// handle whose timer just fired reads stale-true until the
/// next op (the C object is the same storage; here the
/// registry owns the entry).
#[must_use]
pub const fn timer_pending(timer: &Timer) -> bool {
    timer.state & TIMER_PENDING != 0
}

/// The wheel: the registry + the current jiffies snapshot the
/// last `run_timer_softirq` used + fire statistics.
#[derive(Clone, Copy, Debug)]
pub struct TimerWheel {
    pub timers: [Option<Timer>; TIMER_MAX],
    /// `jiffies` as of the last softirq run.
    pub now: u64,
    /// Total callbacks fired (the `timer_stats` expiry count).
    pub fired: u64,
}

impl TimerWheel {
    /// The empty wheel (no timers, `now` at `INITIAL_JIFFIES`
    /// via the payload's `JIFFIES_64` once it is initialized;
    /// host cells seed it explicitly).
    pub const fn new() -> Self {
        TimerWheel {
            timers: [None; TIMER_MAX],
            now: 0,
            fired: 0,
        }
    }
}

impl Default for TimerWheel {
    fn default() -> Self {
        Self::new()
    }
}

impl TimerWheel {
    fn slot_of(&self, id: u32) -> Option<usize> {
        self.timers
            .iter()
            .position(|t| t.as_ref().is_some_and(|t| t.id == id))
    }

    /// `add_timer(timer)` (timer.c:1632-1642): insert into the
    /// registry and mark PENDING. Adding an already-pending
    /// timer is the C `WARN_ON` leg — modeled as a refusal
    /// (`Err(())`, never a double-insert). Pendingness is
    /// judged from the registry (the source of truth).
    pub fn add_timer(&mut self, timer: &mut Timer) -> Result<(), WheelErr> {
        if timer.function.is_none() {
            return Err(WheelErr::NoFunction);
        }
        if self.slot_of(timer.id).is_some() {
            return Err(WheelErr::AlreadyPending);
        }
        let slot = self.timers.iter().position(Option::is_none).ok_or(WheelErr::Full)?;
        if timer.id == u32::MAX {
            timer.id = slot as u32;
        }
        timer.state |= TIMER_PENDING;
        self.timers[slot] = Some(*timer);
        Ok(())
    }

    /// `del_timer(timer)` (timer.c:1651-1667): remove from the
    /// registry and clear PENDING. Returns true if the timer
    /// was pending (C's `int` return). The registry decides;
    /// the handle mirror is synced either way (a fired
    /// handle's stale bit is cleared here).
    pub fn del_timer(&mut self, timer: &mut Timer) -> bool {
        let was = self.slot_of(timer.id).is_some();
        if let Some(slot) = self.slot_of(timer.id) {
            self.timers[slot] = None;
        }
        timer.state &= !TIMER_PENDING;
        was
    }

    /// `del_timer_sync(timer)` (timer.c:1670-1700): the
    /// IRQ-safe removal. Single-threaded model: no callback
    /// can be running concurrently, so this is `del_timer`
    /// (the C wait loop is the recorded absence).
    pub fn del_timer_sync(&mut self, timer: &mut Timer) -> bool {
        self.del_timer(timer)
    }

    /// `mod_timer(timer, expires)` (timer.c:1723-1747): if
    /// pending, remove and re-insert at the new expiry; else
    /// insert. Returns true if the timer was already pending
    /// (registry truth).
    pub fn mod_timer(&mut self, timer: &mut Timer, expires: u64) -> Result<bool, WheelErr> {
        let was_pending = self.slot_of(timer.id).is_some();
        if was_pending {
            self.del_timer(timer);
        }
        timer.expires = expires;
        self.add_timer(timer)?;
        Ok(was_pending)
    }

    /// `run_timer_softirq()` (timer.c:2500-2520 `__run_timers`
    /// core): expire every pending timer whose `expires` is
    /// due at `now` (wrap-safe), in expiry order. A timer
    /// whose callback re-arms itself is fired again only if
    /// the new expiry is also due (the C re-scan).
    pub fn run_timer_softirq(&mut self, now: u64) {
        self.now = now;
        loop {
            // Find the earliest due timer (ties: lowest slot).
            let mut best: Option<usize> = None;
            for (slot, t) in self.timers.iter().enumerate() {
                let Some(t) = t else { continue };
                if !timer_pending(t) || !time_after_eq(now as i64, t.expires as i64) {
                    continue;
                }
                match best {
                    None => best = Some(slot),
                    Some(b) => {
                        let bexp = self.timers[b].unwrap().expires;
                        if (t.expires as i64).wrapping_sub(bexp as i64) < 0 {
                            best = Some(slot);
                        }
                    }
                }
            }
            let Some(slot) = best else { break };
            let timer = self.timers[slot].take().expect("due timer");
            let mut fired = timer;
            fired.state &= !TIMER_PENDING;
            // The registry copy is gone (PENDING cleared) BEFORE
            // the callback, matching `__run_timers`' dequeue
            // order — a re-arm from the callback is a fresh add.
            self.fired += 1;
            if let Some(f) = fired.function {
                f(fired.data);
            }
        }
    }

    /// `timer_base`'s `next_expiry` (the earliest pending
    /// expiry, or `None` when nothing is armed).
    #[must_use]
    pub fn next_expiry(&self) -> Option<u64> {
        self.timers
            .iter()
            .flatten()
            .filter(|t| timer_pending(t))
            .map(|t| t.expires)
            .min()
    }

    /// The pending-timer census.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.timers.iter().flatten().filter(|t| timer_pending(t)).count()
    }
}

/// The live `jiffies_64` snapshot (the softirq entry's clock).
#[must_use]
pub fn jiffies_now() -> u64 {
    // SAFETY: lockless era read, as `delay_with_tsc` does.
    unsafe { core::ptr::read_volatile(core::ptr::addr_of!(JIFFIES_64)) }
}
