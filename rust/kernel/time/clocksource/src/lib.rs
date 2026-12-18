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

// F.6a — the clocksource FRAMEWORK (registry, selection, watchdog
// state) + the boot device clocksources. The M-B.24 calcs above are
// the golden-proven arithmetic layer the framework reuses.
pub mod devices;
pub mod framework;
pub mod jiffies;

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

/// The `(mult, shift)` pair of `clocks_calc_mult_shift()`
/// (clocksource.c:61-90): the `sftacc` conversion-range limit
/// (`tmp = (maxsec*from)>>32`, then `>>=1` down to 0) and the
/// sft=32..1 loop taking the first `round(to<<sft / from)` that fits
/// under `1<<sftacc`. The C loop-exhausts edge (no break down to
/// sft=1, leaving `shift = 0` with the sft=1 mult) is mirrored.
pub const fn clocks_calc_mult_shift(from: u32, to: u32, maxsec: u32) -> (u32, u32) {
    // tmp = ((u64)maxsec * from) >> 32; while (tmp) { tmp >>= 1; sftacc--; }
    let mut tmp = (maxsec as u64 * from as u64) >> 32;
    let mut sftacc: u32 = 32;
    while tmp != 0 {
        tmp >>= 1;
        sftacc -= 1;
    }
    // for (sft = 32; sft > 0; sft--) { tmp = (to << sft) + from/2; do_div(tmp, from); if ((tmp >> sftacc) == 0) break; }
    let mut sft: u32 = 32;
    let mut result: u64;
    loop {
        result = ((to as u64) << sft) + (from as u64) / 2;
        result /= from as u64;
        if (result >> sftacc) == 0 {
            break;
        }
        if sft == 1 {
            // The C loop exits with sft == 0 (the decrement fails the
            // sft > 0 condition); *mult keeps the sft=1 result.
            sft = 0;
            break;
        }
        sft -= 1;
    }
    (result as u32, sft)
}

/// The registration-initialized identity of a FREQ-REGISTERED
/// clocksource (the `clocksource_register_hz` path): the static
/// after `__clocksource_register_scale(cs, 1, freq)` →
/// `__clocksource_update_freq_scale` freq!=0 leg
/// (clocksource.c:1226-1281) → `clocksource_update_max_deferment`
/// (:1069-1073). The M-B.29 consumer is the hpet registration
/// (arch/x86/kernel/hpet.c:1085, static :852-857).
pub struct HpetClocksource {
    /// `.mask = CLOCKSOURCE_MASK(32)` (hpet.c:45,856).
    pub mask: u64,
    /// `cs->mult` from `clocks_calc_mult_shift` (below).
    pub mult: u32,
    /// `cs->shift` from `clocks_calc_mult_shift` (below).
    pub shift: u32,
    /// `cs->maxadj = clocksource_max_adjustment(cs)` (:1263).
    pub maxadj: u32,
    /// `cs->max_cycles` from `clocks_calc_max_nsecs` (:1071).
    pub max_cycles: u64,
    /// `cs->max_idle_ns` (:1071-1073).
    pub max_idle_ns: u64,
}

/// The `clocksource_register_hz(&clocksource_hpet, hpet_freq)` flow
/// at a given counter frequency (`hpet_enable`, hpet.c:1015-1021:
/// `hpet_freq = FSEC_PER_SEC / HPET_PERIOD` from the capability
/// register). Mirrors `__clocksource_update_freq_scale(cs, 1, freq)`:
/// the `sec` wrap-time derivation with the `sec > 600 && mask >
/// UINT_MAX` clamp, `clocks_calc_mult_shift(freq, NSEC_PER_SEC,
/// sec)`, the `maxadj` overflow while-loop (:1264-1270, u32 wrap
/// arithmetic) and `clocks_calc_max_nsecs` (:1034-1061 — the SAME
/// verified leg as the jiffies registration).
pub const fn register_hpet_clocksource(freq_hz: u64) -> HpetClocksource {
    let mask = clocksource_mask(32); // hpet.c:856
    // sec = cs->mask; do_div(sec, freq); do_div(sec, scale=1);
    let mut sec = mask / freq_hz; // :1244-1246
    if sec == 0 {
        sec = 1; // :1247-1248
    } else if sec > 600 && mask > u32::MAX as u64 {
        // :1249-1251 — mask == UINT_MAX fails the `>` test at 32-bit
        // masks (the exact C comparison preserved).
        sec = 600;
    }
    let (mut mult, mut shift) = clocks_calc_mult_shift(
        freq_hz as u32,
        NSEC_PER_SEC as u32,
        sec as u32, // clocks_calc_mult_shift(&cs->mult, &cs->shift, freq, NSEC_PER_SEC/scale, sec*scale) :1253-1254
    );
    let mut maxadj = clocksource_max_adjustment(mult); // :1263
    // :1264-1270 — the u32-wrap overflow loop (freq != 0 here).
    while mult.wrapping_add(maxadj) < mult || mult.wrapping_sub(maxadj) > mult {
        mult >>= 1;
        shift -= 1;
        maxadj = clocksource_max_adjustment(mult);
    }
    // clocksource_update_max_deferment (:1069-1073):
    // clocks_calc_max_nsecs(mult, shift, maxadj, cs->mask, &cs->max_cycles).
    // (The C `freq &&` conjunct is constant-true here — freq != 0 on
    // this registration leg by the caller's construction.)
    let (max_idle_ns, max_cycles) = clocks_calc_max_nsecs(mult, shift, maxadj, mask);
    HpetClocksource {
        mask,
        mult,
        shift,
        maxadj,
        max_cycles,
        max_idle_ns,
    }
}

/// The registration-initialized identity of the ACPI PM timer
/// clocksource: the `clocksource_acpi_pm` static (acpi_pm.c:95-104,
/// `.mask = (u64)ACPI_PM_MASK` = `CLOCKSOURCE_MASK(24)` per
/// include/linux/acpi_pmtmr.h:11) after
/// `clocksource_register_hz(&clocksource_acpi_pm, PMTMR_TICKS_PER_SEC)`
/// (acpi_pm.c:245; `PMTMR_TICKS_PER_SEC = 3579545` per
/// include/linux/acpi_pmtmr.h:8). The mult/shift from the static are
/// overwritten by the registration scale path.
pub struct AcpiPmClocksource {
    /// `.mask = ACPI_PM_MASK = CLOCKSOURCE_MASK(24)` (acpi_pm.c:100).
    pub mask: u64,
    /// `cs->mult` from `clocks_calc_mult_shift`.
    pub mult: u32,
    /// `cs->shift` from `clocks_calc_mult_shift`.
    pub shift: u32,
    /// `cs->maxadj = clocksource_max_adjustment(cs)`.
    pub maxadj: u32,
    /// `cs->max_cycles` from `clocks_calc_max_nsecs`.
    pub max_cycles: u64,
    /// `cs->max_idle_ns` (`2085701024` on the pinned baseline boot).
    pub max_idle_ns: u64,
}

/// The `clocksource_register_hz(&clocksource_acpi_pm,
/// PMTMR_TICKS_PER_SEC)` flow. Identical core to
/// `register_hpet_clocksource` (same `__clocksource_update_freq_scale`
/// freq!=0 leg) — the only difference is the 24-bit
/// `ACPI_PM_MASK`; the `sec > 600 && mask > UINT_MAX` clamp leg is
/// unreachable at a 24-bit mask (`0xffffff < UINT_MAX`), so
/// `sec = mask / 3579545 = 4` drives `clocks_calc_mult_shift`'s
/// `maxsec` argument.
pub const fn register_acpi_pm_clocksource(freq_hz: u64) -> AcpiPmClocksource {
    let mask = clocksource_mask(24); // acpi_pmtmr.h:11
    let mut sec = mask / freq_hz; // clocksource.c:1244-1246
    if sec == 0 {
        sec = 1; // :1247-1248
    } else if sec > 600 && mask > u32::MAX as u64 {
        sec = 600; // :1249-1251 (unreachable with the 24-bit mask)
    }
    let (mut mult, mut shift) =
        clocks_calc_mult_shift(freq_hz as u32, NSEC_PER_SEC as u32, sec as u32);
    let mut maxadj = clocksource_max_adjustment(mult); // :1263
    while mult.wrapping_add(maxadj) < mult || mult.wrapping_sub(maxadj) > mult {
        mult >>= 1; // :1264-1270
        shift -= 1;
        maxadj = clocksource_max_adjustment(mult);
    }
    let (max_idle_ns, max_cycles) = clocks_calc_max_nsecs(mult, shift, maxadj, mask);
    AcpiPmClocksource {
        mask,
        mult,
        shift,
        maxadj,
        max_cycles,
        max_idle_ns,
    }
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
