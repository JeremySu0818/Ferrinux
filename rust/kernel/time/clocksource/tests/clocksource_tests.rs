// SPDX-License-Identifier: GPL-2.0-only
//! M-B.24 clocksource-crate host tests — the hand-derived pins (all
//! values re-derived by hand from the frozen baseline v7.3.9
//! kernel/time/{jiffies.c,clocksource.c,tick-internal.h} +
//! include/vdso/jiffies.h at CONFIG_HZ=1000), including the golden
//! "clocksource: jiffies:" line constants (reference-defconfig-boot.log
//! L115 + all 4 goldens, byte-identical).

use clocksource::*;

#[test]
fn jiffies_constants() {
    // include/vdso/jiffies.h:9 — TICK_NSEC = (1e9 + 500)/1000.
    assert_eq!(tick_nsec(1000), 1_000_000);
    // tick-internal.h:208-213 branch table.
    assert_eq!(jiffies_shift(33), 6);
    assert_eq!(jiffies_shift(34), 7);
    assert_eq!(jiffies_shift(66), 7);
    assert_eq!(jiffies_shift(67), 8);
    assert_eq!(jiffies_shift(1000), 8);
    // CLOCKSOURCE_MASK(32) (jiffies.c:36) — the golden "mask: 0xffffffff".
    assert_eq!(clocksource_mask(32), 0xffff_ffff);
}

#[test]
fn max_adjustment() {
    // clocksource.c:1009-1017 — mult*11/100 (the ~11% bound).
    assert_eq!(clocksource_max_adjustment(256_000_000), 28_160_000);
    assert_eq!(clocksource_max_adjustment(1), 0); // integer floor
    assert_eq!(clocksource_max_adjustment(100), 11);
}

#[test]
fn max_nsecs_jiffies_golden() {
    // The registration inputs at HZ=1000: mult = 1_000_000 << 8 =
    // 256_000_000, shift 8, maxadj 28_160_000, mask 0xffffffff.
    let (nsecs, cycles) = clocks_calc_max_nsecs(256_000_000, 8, 28_160_000, 0xffff_ffff);
    // ULLONG_MAX/(mult+maxadj) = 18446744073709551615/284160000 =
    // 64916751385 > mask → min selects the mask.
    assert_eq!(u64::MAX / 284_160_000, 64_916_751_385);
    assert_eq!(cycles, 0xffff_ffff, "golden max_cycles: 0xffffffff");
    // cyc2ns: 0xffffffff * (256000000-28160000=227840000) >> 8 =
    // 4294967295 * 890000 = 3822520892550000; the 50% margin:
    assert_eq!(
        nsecs, 1_911_260_446_275_000,
        "golden max_idle_ns: 1911260446275000 ns"
    );
}

#[test]
fn max_nsecs_bound_leg() {
    // The min()'s OTHER leg: a huge mult makes ULLONG_MAX/(mult+maxadj)
    // the selector (not the mask) — exercises the clamp asymmetry.
    let mult = 4_000_000_000u32;
    let maxadj = clocksource_max_adjustment(mult); // 440_000_000
    let (nsecs, cycles) = clocks_calc_max_nsecs(mult, 8, maxadj, 0xffff_ffff);
    assert_eq!(cycles, u64::MAX / (mult as u64 + maxadj as u64));
    assert!(cycles < 0xffff_ffff, "the bound leg won the min()");
    assert_eq!(nsecs, (((cycles as u128 * (mult - maxadj) as u128) >> 8) / 2) as u64);
}

#[test]
fn register_jiffies_full_identity() {
    // The complete registration product consumed by the payload's L115
    // emission (golden pins on every boot-verified field).
    let cs = register_jiffies_clocksource();
    assert_eq!(cs.mask, 0xffff_ffff);
    assert_eq!(cs.mult, 256_000_000);
    assert_eq!(cs.shift, 8);
    assert_eq!(cs.maxadj, 28_160_000);
    assert_eq!(cs.max_cycles, 0xffff_ffff);
    assert_eq!(cs.max_idle_ns, 1_911_260_446_275_000);
}

#[test]
fn calc_mult_shift() {
    // clocksource.c:61-90 — hand-traced legs: (10^8 -> 10^9, maxsec 42):
    // sftacc = 32 ((42*10^8)>>32 == 0); round(10^9<<28/10^8) =
    // 2684354560 < 2^32 (sft 29: 5368709120 >= 2^32) -> break at 28.
    assert_eq!(clocks_calc_mult_shift(100_000_000, 1_000_000_000, 42), (2_684_354_560, 28));
    // (10^7, maxsec 429): (429*10^7)>>32 == 0 -> sftacc 32; break at 25.
    assert_eq!(clocks_calc_mult_shift(10_000_000, 1_000_000_000, 429), (3_355_443_200, 25));
    // sftacc leg engaged: maxsec*from >= 2^32 (3600*10^7 = 3.6e10 ->
    // tmp 8 -> 4 >> steps -> sftacc 28); round(10^9<<s/10^7) < 2^28:
    // 100*2^21 = 209715200 (s=21), 100*2^22 = 419430400 >= 2^28 -> sft 21.
    assert_eq!(clocks_calc_mult_shift(10_000_000, 1_000_000_000, 3600), (209_715_200, 21));
}

#[test]
fn register_acpi_pm_golden() {
    // The M-B.42 golden pins (reference-*.boot.log "clocksource:
    // acpi_pm:" line, all four goldens): freq = PMTMR_TICKS_PER_SEC =
    // 3579545 (include/linux/acpi_pmtmr.h:8), 24-bit ACPI_PM_MASK.
    let cs = register_acpi_pm_clocksource(3_579_545);
    assert_eq!(cs.mask, 0x00ff_ffff, "golden mask: 0xffffff");
    assert_eq!(cs.mult, 2_343_484_437);
    assert_eq!(cs.shift, 23);
    assert_eq!(cs.maxadj, 257_783_288);
    assert_eq!(cs.max_cycles, 0x00ff_ffff, "golden max_cycles: 0xffffff");
    assert_eq!(
        cs.max_idle_ns, 2_085_701_024,
        "golden max_idle_ns: 2085701024 ns"
    );
}

#[test]
fn register_hpet_golden() {
    // The M-B.29 golden pins (reference-*.boot.log L119, all four
    // goldens): freq = FSEC_PER_SEC(10^15)/HPET_PERIOD(10^7 fs, the
    // QEMU HPET_CLK_PERIOD 10ns pin) = 100 MHz.
    assert_eq!(1_000_000_000_000_000u64 / 10_000_000, 100_000_000);
    let cs = register_hpet_clocksource(100_000_000);
    assert_eq!(cs.mask, 0xffff_ffff);
    assert_eq!(cs.mult, 2_684_354_560);
    assert_eq!(cs.shift, 28);
    assert_eq!(cs.maxadj, 295_279_001);
    assert_eq!(cs.max_cycles, 0xffff_ffff);
    assert_eq!(cs.max_idle_ns, 19_112_604_467);
}
