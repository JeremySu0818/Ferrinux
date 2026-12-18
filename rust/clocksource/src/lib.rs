// SPDX-License-Identifier: GPL-2.0-only
//! M-B.24: the kernel/time CLOCKSOURCE registration arithmetic — the
//! Ferrinux Rust mirror of the registration-time computations of
//! kernel/time/clocksource.c (the `__clocksource_update_freq_scale`
//! freq==0 leg — `clocksource_max_adjustment` :1009-1017 +
//! `clocksource_update_max_deferment` :1069-1073 +
//! `clocks_calc_max_nsecs` :1034-1061) and the jiffies clocksource
//! constants (kernel/time/jiffies.c:32-40, include/vdso/jiffies.h:9,
//! kernel/time/tick-internal.h:203-213). The consumer is the M-B.24
//! start_kernel mid-window emission ("clocksource: jiffies: mask: ..."
//! — the `time_init` → `timekeeping_init` → `clocksource_default_clock`
//! registration, timekeeping.c:2081, jiffies.c:63-70, whose pr_info is
//! clocksource.c:1280-1281).
//!
//! The defconfig reduction (all pinned to the baseline config,
//! `CONFIG_HZ=1000`): the freq!=0 scaling legs (`cs->freq_khz`, the
//! while-shift overflow loop of :1307-1313) never run for the jiffies
//! registration — `__clocksource_register` passes scale=1 freq=0 (the
//! self-defined mult/shift leg, clocksource.c:1251-1257 `if (freq)` NOT
//! taken); cs->id/flags/vdso legs produce no output. This crate is the
//! seed of the later clocksource slice (the golden continues with
//! "clocksource: hpet:" — a later window).

#![forbid(unsafe_code)]
#![no_std]

/// `CONFIG_HZ` (pinned reference .config: CONFIG_HZ=1000).
pub const CONFIG_HZ: u32 = 1000;

/// `NSEC_PER_SEC` (include/vdso/time64.h — 1_000_000_000).
pub const NSEC_PER_SEC: u64 = 1_000_000_000;

/// `CLOCKSOURCE_MASK(n)` (include/linux/clocksource.h: `(1ULL << n) - 1`
/// shape — here the generic (1<<n)-1 computation, n < 64).
pub const fn clocksource_mask(bits: u32) -> u64 {
    (1u64 << bits) - 1
}

/// `JIFFIES_SHIFT` (kernel/time/tick-internal.h:208-213):
/// HZ<34 → 6, HZ<67 → 7, else 8.
pub const fn jiffies_shift(hz: u32) -> u32 {
    if hz < 34 {
        6
    } else if hz < 67 {
        7
    } else {
        8
    }
}

/// `TICK_NSEC` (include/vdso/jiffies.h:9 — `((NSEC_PER_SEC+HZ/2)/HZ)`).
pub const fn tick_nsec(hz: u32) -> u64 {
    (NSEC_PER_SEC + (hz as u64) / 2) / hz as u64
}

/// `clocksource_max_adjustment()` (clocksource.c:1009-1017):
/// `ret = mult * 11; do_div(ret, 100); return (u32)ret` — the "won't try
/// to correct for more than 11%" bound (the (u32) truncation kept — a
/// faithful mirror of the C cast).
pub const fn clocksource_max_adjustment(mult: u32) -> u32 {
    ((mult as u64 * 11) / 100) as u32
}

/// `clocksource_cyc2ns()` (clocksource.h: the `mul_u64_u32_shr` leg,
/// clocksource.c:28-34 non-small-delta path): `(cycles * mult) >> shift`
/// in exact 128-bit intermediate arithmetic (the C 64×32→shr helper).
const fn clocksource_cyc2ns(cycles: u64, mult: u32, shift: u32) -> u64 {
    ((cycles as u128 * mult as u128) >> shift) as u64
}

/// The `(max_nsecs, max_cycles)` pair of `clocks_calc_max_nsecs()`
/// (clocksource.c:1034-1061): the `ULLONG_MAX/(mult+maxadj)` overflow
/// bound, the `min(bound, mask)` selection, the `cyc2ns(max_cycles,
/// mult-maxadj, shift)` conversion and the 50% safety-margin `>>1`.
/// `max_cyc` is always requested (the registration passes
/// `&cs->max_cycles`).
pub const fn clocks_calc_max_nsecs(
    mult: u32,
    shift: u32,
    maxadj: u32,
    mask: u64,
) -> (u64, u64) {
    // max_cycles = ULLONG_MAX; do_div(max_cycles, mult+maxadj);
    let mut max_cycles = u64::MAX / (mult as u64 + maxadj as u64);
    // max_cycles = min(max_cycles, mask);
    if mask < max_cycles {
        max_cycles = mask;
    }
    // max_nsecs = clocksource_cyc2ns(max_cycles, mult - maxadj, shift);
    let mut max_nsecs = clocksource_cyc2ns(max_cycles, mult - maxadj, shift);
    // Return 50% of the actual maximum (:1059-1060).
    max_nsecs >>= 1;
    (max_nsecs, max_cycles)
}

/// The registration-initialized identity of the jiffies clocksource:
/// the `clocksource_jiffies` static (jiffies.c:32-40 — name/read/rating
/// legs produce no output) after `__clocksource_register` →
/// `__clocksource_update_freq_scale(cs, 1, 0)` (the freq==0 leg leaves
/// mult/shift as defined, sets maxadj — :1297-1305) →
/// `clocksource_update_max_deferment` (:1069-1073).
pub struct JiffiesClocksource {
    /// `.mask = CLOCKSOURCE_MASK(32)` (jiffies.c:36).
    pub mask: u64,
    /// `.mult = TICK_NSEC << JIFFIES_SHIFT` (jiffies.c:37).
    pub mult: u32,
    /// `.shift = JIFFIES_SHIFT` (jiffies.c:38).
    pub shift: u32,
    /// `.maxadj = clocksource_max_adjustment(cs)` (:1306 region —
    /// unconditional after the freq==0 branch).
    pub maxadj: u32,
    /// `cs->max_cycles` (`.max_cycles = 10` from the static is
    /// OVERWRITTEN by clocksource_update_max_deferment — the static
    /// value is only the clocksource_delta() pre-registration
    /// placeholder).
    pub max_cycles: u64,
    /// `cs->max_idle_ns` (:1071-1073).
    pub max_idle_ns: u64,
}

/// The registration flow (`clocksource_default_clock()` →
/// `__clocksource_register(&clocksource_jiffies)` — jiffies.c:63-70,
/// timekeeping.c:2081) at the pinned `CONFIG_HZ`.
pub const fn register_jiffies_clocksource() -> JiffiesClocksource {
    let shift = jiffies_shift(CONFIG_HZ);
    let mult = (tick_nsec(CONFIG_HZ) << shift) as u32; // :37 (fits u32 at HZ>=100)
    let mask = clocksource_mask(32); // :36
    let maxadj = clocksource_max_adjustment(mult);
    let (max_idle_ns, max_cycles) = clocks_calc_max_nsecs(mult, shift, maxadj, mask);
    JiffiesClocksource {
        mask,
        mult,
        shift,
        maxadj,
        max_cycles,
        max_idle_ns,
    }
}
