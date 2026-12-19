//! Ferrinux RTC subsystem core — the pinned-v7.3.9 counterparts of
//! `drivers/rtc/{class.c,core.c,rtc-cmos.c}` decision legs (F.14a).
//!
//! Design role: the LIVE sequencing of `cmos_do_probe` (port I/O
//! through the payload's CMOS seam, the ioport claim, the IRQ8
//! request, the ACPI RTC fixed-event install, the base device-model
//! registration) lives in the payload era cells; THIS crate owns the
//! pure semantics that those cells decide from — the `rtc_class` +
//! `rtc_device` ida registry, `acpi_cmos_wake_setup`'s FADT
//! interpretation + clamps, the address-space/NVRAM arithmetic, the
//! alarm classification and the L344 print's parts. No allocation,
//! fixed capacity, `no_std`.
//!
//! Explicit OUT-OF-MODEL seams (fail-loud in the payload, never
//! silent here): the periodic/UIE/alarm IRQ RUNTIME, sysfs/procfs
//! (`/proc/driver/rtc`), nvmem provider registration (the SIZE
//! computation is modeled; the nvmem core is a later unit), hctosys
//! (its CONFIG gate + time-set are PM-era), suspend/resume/shutdown
//! ops bodies.

#![no_std]
#![warn(clippy::all)]

pub mod cmos;
pub mod core;
