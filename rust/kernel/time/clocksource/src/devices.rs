// SPDX-License-Identifier: GPL-2.0-only
//! F.6a — the x86 boot device clocksources.
//!
//! Frozen v7.3.9 `d88db0afbbce`:
//! - `clocksource_hpet` (arch/x86/kernel/hpet.c:852-859): rating 250,
//!   `.read = read_hpet` (the LIVE MMIO counter at
//!   `hpet_base.virt_addr00` — the payload supplies the mapped base;
//!   M-B.41f already reads the block), `.mask = HPET_MASK`
//!   (CLOCKSOURCE_MASK(32)), `.flags = IS_CONTINUOUS | CALIBRATED`;
//!   registered `clocksource_register_hz(&clocksource_hpet,
//!   (u32)hpet_freq)` (:1085) with hpet_freq set from the LIVE
//!   counter period (:1022 — the payload's `(10^15 + period/2) /
//!   period_fs` leg, the same value the "hpet0: ... MHz counter"
//!   line prints).
//! - `clocksource_acpi_pm` (drivers/clocksource/acpi_pm.c:96-104):
//!   rating 200, `.read = acpi_pm_read` (the LIVE pmtmr in — the
//!   M-B.41f-leg3 monotonicity walk reads it), `.mask =
//!   ACPI_PM_MASK` (0xffffff), `.flags = IS_CONTINUOUS | CALIBRATED`,
//!   `.suspend/.resume` present (the suspend-select pr_warn leg
//!   input — unreachable without SUSPEND_NONSTOP); registered
//!   `clocksource_register_hz(&clocksource_acpi_pm,
//!   PMTMR_TICKS_PER_SEC)` (:245; 3579545 — acpi_pmtmr.h).
//! - `clocksource_tsc_early` (arch/x86/kernel/tsc.c, F.6b): rating
//!   299, mask 64, flags IS_CONTINUOUS | MUST_VERIFY, vdso TSC.

use crate::framework::{
    Clocksource, CsName, CLOCK_SOURCE_CALIBRATED,
    CLOCK_SOURCE_IS_CONTINUOUS,
};

/// The `clocksource_hpet` static (the counter read lives at the
/// payload's mapped HPET base + HPET_COUNTER 0xf0 — the runtime read
/// leg is wired with the F.6c timekeeping era; the MMIO block is
/// already LIVE-read in the boot window).
pub const fn clocksource_hpet() -> Clocksource {
    Clocksource::new(
        CsName::new(b"hpet"),
        250,
        crate::clocksource_mask(32), // HPET_MASK (hpet.h)
        CLOCK_SOURCE_IS_CONTINUOUS | CLOCK_SOURCE_CALIBRATED,
    )
}

/// `PMTMR_TICKS_PER_SEC` (include/linux/acpi_pmtmr.h — 3579545).
pub const PMTMR_TICKS_PER_SEC: u32 = 3_579_545;

/// The `clocksource_acpi_pm` static.
pub const fn clocksource_acpi_pm() -> Clocksource {
    let mut cs = Clocksource::new(
        CsName::new(b"acpi_pm"),
        200,
        0x00ff_ffff, // ACPI_PM_MASK (acpi_pmtmr.h)
        CLOCK_SOURCE_IS_CONTINUOUS | CLOCK_SOURCE_CALIBRATED,
    );
    cs.has_suspend = true;
    cs.has_resume = true;
    cs
}
