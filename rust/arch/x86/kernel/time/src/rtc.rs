// SPDX-License-Identifier: GPL-2.0
//! Ferrinux x86 CMOS/RTC wall-clock read — the boot-relevant slice of
//! `arch/x86/kernel/rtc.c` + `drivers/rtc/rtc-mc146818-lib.c` +
//! `kernel/time/time.c:461` (mktime64) + `drivers/rtc/lib.c:180`
//! (rtc_tm_to_time64), pinned v7.3.9.
//!
//! The F.6c consumer chain is
//! `timekeeping_init` → `read_persistent_wall_and_boot_offset`
//! (timekeeping.c:2018-2025, the weak default) →
//! `read_persistent_clock64` (rtc.c:108-111) →
//! `x86_platform.get_wallclock` = `mach_get_cmos_time`
//! (x86_init.c:152) → `mc146818_get_time` (rtc-mc146818-lib.c:156)
//! → `mc146818_avoid_UIP` (:24) → `rtc_cmos_read` (rtc.c:80-90)
//! → the 0x70/0x71 index/data port pair
//! (`RTC_PORT(x) (0x70 + (x))`, arch/x86/include/asm/mc146818rtc.h:12).
//!
//! # Scope at F.6c
//!
//! Only the READ direction lands: `mach_set_cmos_time` (rtc.c:35-54)
//! / `mc146818_set_time` / `update_persistent_clock64` are reached
//! only from the `sync_hw_clock` GENERIC_CMOS_UPDATE work leg,
//! RECORDED out-of-era in the timekeeping crate's ntp module docs —
//! honest absence, never a fake write path.
//! `mc146818_does_rtc_work` (:86-89) ports as a wrapper.
//!
//! # Representation deviations (recorded)
//!
//! * `spin_lock_irqsave(&rtc_lock)` / `spin_unlock_irqrestore` in
//!   `mc146818_avoid_UIP` are no-ops here: the boot-era caller runs
//!   on the single boot CPU with the serial model; the `rtc_lock`
//!   spinlock itself is irq-core-era state.
//! * `lock_cmos_prefix/lock_cmos_suffix` (rtc.c:84-87) compile to
//!   nothing on CONFIG_X86_64 (`cmos_lock` is the X86_32 leg,
//!   rtc.c:15-23) — not modeled.
//! * `pm_trace_rtc_valid()` (include/linux/pm-trace.h): the pinned
//!   config has CONFIG_PM_TRACE unset → the `return true` stub
//!   (:34); the payload still supplies the boolean so the FALSE leg
//!   (zeroed timespec, rtc.c:64-67) is a live parameter, not dead.
//! * The ACPI century leg's FADT decode (`header.revision >=
//!   FADT2_REVISION_ID && acpi_gbl_FADT.century`,
//!   rtc-mc146818-lib.c:131-133) is the payload's (ACPI state); it
//!   hands the century CMOS register address (the LIVE q35 fixture
//!   carries 50 = QEMU's CMOS_CENTURY register — the F.14 finding:
//!   an early model misread the CENTURY at the ACPI-spec offset
//!   instead of the kernel packed struct's @108; the golden's
//!   rtc_cmos `y3k` leg proves it nonzero) and the CMOS READ itself
//!   happens inside the callback exactly like the C.
//! * `udelay(UIP_RECHECK_DELAY)` runs through the injected
//!   [`RtcPio::udelay`] (the payload's PIT-derived delay).
//! * The `pr_warn` slow-read leg (rtc-mc146818-lib.c:77-79) is
//!   reported via [`AvoidUipReport::slow_warn_ms`] for the payload
//!   renderer (boot-unreachable: the golden RTC answers on the
//!   first poll).
//! * CONFIG_MACH_DECSTATION (the `real_year` leg, :112/:135-137/
//!   :176-178) is not the pinned x86-64 family — honest absence.
//! * The C callback signature `void (*)(unsigned char, void *)`
//!   reaches `CMOS_READ` through file-scope ports; the Rust callback
//!   receives the injected `&mut IO` — same observation set, no
//!   hidden global.
#![allow(clippy::module_name_repetitions)]

/// `RTC_PORT(0)` — the index port (arch/x86/include/asm/
/// mc146818rtc.h:12 `#define RTC_PORT(x) (0x70 + (x))`).
pub const RTC_PORT_INDEX: u16 = 0x70;
/// `RTC_PORT(1)` — the data port.
pub const RTC_PORT_DATA: u16 = 0x71;

/// `RTC_SECONDS` (include/linux/mc146818rtc.h:50).
pub const RTC_SECONDS: u8 = 0;
/// `RTC_MINUTES` (:52).
pub const RTC_MINUTES: u8 = 2;
/// `RTC_HOURS` (:54).
pub const RTC_HOURS: u8 = 4;
/// `RTC_DAY_OF_MONTH` (:60).
pub const RTC_DAY_OF_MONTH: u8 = 7;
/// `RTC_MONTH` (:61).
pub const RTC_MONTH: u8 = 8;
/// `RTC_YEAR` (:62).
pub const RTC_YEAR: u8 = 9;
/// `RTC_REG_A` / `RTC_FREQ_SELECT` (:66,:74) — update-in-progress.
pub const RTC_FREQ_SELECT: u8 = 10;
/// `RTC_REG_B` / `RTC_CONTROL` (:67,:95).
pub const RTC_CONTROL: u8 = 11;
/// `RTC_UIP` (:80) — update-in-progress bit of REG_A.
pub const RTC_UIP: u8 = 0x80;
/// `RTC_DM_BINARY` (:101) — REG_B: 0 ⇒ BCD encoding.
pub const RTC_DM_BINARY: u8 = 0x04;

/// `RTC_ALWAYS_BCD` (arch/x86/include/asm/mc146818rtc.h:13) — 1 on
/// x86: `mc146818_get_time`'s decode condition
/// `(!(ctrl & RTC_DM_BINARY) || RTC_ALWAYS_BCD)` is ALWAYS true.
pub const RTC_ALWAYS_BCD: bool = true;

/// `UIP_RECHECK_DELAY 100 /* usec */` (rtc-mc146818-lib.c:12).
pub const UIP_RECHECK_DELAY: u32 = 100;
/// `USEC_PER_MSEC` (include/linux/time64.h).
pub const USEC_PER_MSEC: u32 = 1000;
/// `UIP_RECHECK_DELAY_MS (USEC_PER_MSEC / UIP_RECHECK_DELAY)` (:13).
pub const UIP_RECHECK_DELAY_MS: u32 = USEC_PER_MSEC / UIP_RECHECK_DELAY;

/// `UIP_RECHECK_LOOPS_MS(x) (x / UIP_RECHECK_DELAY_MS)` (:14).
#[must_use]
pub const fn uip_recheck_loops_ms(i: u32) -> u32 {
    i / UIP_RECHECK_DELAY_MS
}

/// `-ETIMEDOUT` (include/uapi/asm-generic/errno-base.h:24, 110) —
/// the `mc146818_get_time` timeout return (rtc-mc146818-lib.c:163).
pub const ETIMEDOUT: i32 = 110;

/// The 0x70/0x71 port pair + the UIP recheck delay, injected (the
/// payload implements with its `outb`/`inb` + PIT-derived `udelay`).
pub trait RtcPio {
    /// `rtc_cmos_read(addr)` (arch/x86/kernel/rtc.c:80-90):
    /// `outb(addr, RTC_PORT(0)); val = inb(RTC_PORT(1));` (the
    /// 32-bit-only `lock_cmos_prefix/suffix` are no-ops on x86-64).
    fn cmos_read(&mut self, addr: u8) -> u8;
    /// `rtc_cmos_write(val, addr)` (:92-101): `outb(addr,
    /// RTC_PORT(0)); outb(val, RTC_PORT(1));` — the rtc_cmos probe's
    /// REG_A/REG_B write legs (F.14a).
    fn cmos_write(&mut self, val: u8, addr: u8);
    /// `udelay(us)` — the payload's PIT channel-0-derived delay.
    fn udelay(&mut self, us: u32);
}

/// `bcd2bin(val)` (include/linux/bcd.h:9-12):
/// `(val & 0x0f) + (val >> 4) * 10`.
#[must_use]
pub const fn bcd2bin(val: u8) -> u8 {
    (val & 0x0f) + (val >> 4) * 10
}

/// `struct rtc_time` (include/uapi/linux/rtc.h:25-35) — the fields
/// the mc146818 read touches (tm_wday/tm_yday/tm_isdst are explicitly
/// left untouched by `mc146818_get_time_callback`,
/// rtc-mc146818-lib.c:110-138).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RtcTime {
    /// `tm_sec`.
    pub tm_sec: i32,
    /// `tm_min`.
    pub tm_min: i32,
    /// `tm_hour`.
    pub tm_hour: i32,
    /// `tm_mday`.
    pub tm_mday: i32,
    /// `tm_mon` (0-based after `mc146818_get_time`'s `tm_mon--`).
    pub tm_mon: i32,
    /// `tm_year` (years since 1900, with the ≤69→+100 leg applied).
    pub tm_year: i32,
}

/// `struct mc146818_get_time_callback_param` (:101-107, the
/// CONFIG_ACPI `century` leg; here `century` starts as the FADT
/// century register ADDRESS (`Option<u8>`, the payload's ACPI
/// decode) and the callback's CMOS READ fills the low byte slot
/// through `century_addr` + `century`).
#[derive(Clone, Copy, Default)]
struct GetTimeCallbackParam {
    time: RtcTime,
    ctrl: u8,
    century_addr: Option<u8>,
    century: u8,
}

/// Outcome of `mc146818_avoid_UIP` (the bool return plus the slow
/// `pr_warn` leg at :77-79 surfaced for the payload renderer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvoidUipReport {
    /// The loop found a UIP-free window (`true` return).
    pub found: bool,
    /// `Some(ms)` when `UIP_RECHECK_LOOPS_MS(i) >= 100` fired at
    /// success — upstream's
    /// `"Reading current time from RTC took around %li ms\n"`.
    pub slow_warn_ms: Option<u32>,
}

/// `mc146818_avoid_UIP(callback, timeout, param)`
/// (drivers/rtc/rtc-mc146818-lib.c:24-82) — poll the CMOS seconds
/// register in a stable, UIP-free window, revalidating after the
/// callback; `timeout` in ms. The `spin_lock_irqsave(&rtc_lock)`
/// pair is the recorded boot-era no-op (module docs).
pub fn mc146818_avoid_uip<IO: RtcPio + ?Sized, P, F>(
    pio: &mut IO,
    mut callback: F,
    timeout_ms: i32,
    param: &mut P,
) -> AvoidUipReport
where
    F: FnMut(&mut IO, u8, &mut P),
{
    let mut i: u32 = 0;
    while uip_recheck_loops_ms(i) < timeout_ms.max(0) as u32 {
        // Store the second value BEFORE the UIP check (:39-42 — a
        // long NMI cannot make an update cycle invisible).
        let seconds = pio.cmos_read(RTC_SECONDS);
        if pio.cmos_read(RTC_FREQ_SELECT) & RTC_UIP != 0 {
            pio.udelay(UIP_RECHECK_DELAY);
            i += 1;
            continue;
        }
        // Revalidate the above readout (:51-56).
        if seconds != pio.cmos_read(RTC_SECONDS) {
            i += 1;
            continue;
        }
        callback(pio, seconds, param);
        // The callback's own values may be garbage if UIP set
        // meanwhile (:58-66).
        if pio.cmos_read(RTC_FREQ_SELECT) & RTC_UIP != 0 {
            pio.udelay(UIP_RECHECK_DELAY);
            i += 1;
            continue;
        }
        // An NMI may have spanned the whole sequence (:67-73).
        if seconds != pio.cmos_read(RTC_SECONDS) {
            i += 1;
            continue;
        }
        let slow = if uip_recheck_loops_ms(i) >= 100 {
            Some(uip_recheck_loops_ms(i))
        } else {
            None
        };
        return AvoidUipReport {
            found: true,
            slow_warn_ms: slow,
        };
    }
    AvoidUipReport {
        found: false,
        slow_warn_ms: None,
    }
}

/// `mc146818_does_rtc_work()` (:86-89): a NULL-callback probe with
/// the 1000 ms timeout — apparently-broken RTC detection.
pub fn mc146818_does_rtc_work(pio: &mut impl RtcPio) -> bool {
    mc146818_avoid_uip(pio, |_pio: &mut _, _seconds, _p: &mut ()| (), 1000, &mut ()).found
}

/// `mktime64(year0, mon0, day, hour, min, sec)`
/// (kernel/time/time.c:461-480) — seconds since 01-01-1970,
/// 1..12 months. The C's unsigned `mon -= 2` / `year -= 1` wrap
/// semantics are mirrored with `wrapping_*` on u32.
#[must_use]
pub fn mktime64(year0: u32, mon0: u32, day: u32, hour: u32, min: u32, sec: u32) -> i64 {
    let mut mon = mon0.wrapping_sub(2);
    let mut year = year0;
    // `if (0 >= (int)(mon -= 2))` — Jan/Feb → 11/12, year back one.
    if (mon as i32) <= 0 {
        mon = mon.wrapping_add(12); // Puts Feb last since it has leap day
        year = year.wrapping_sub(1);
    }
    // The C accumulates the day count in `unsigned int` (mod 2^32);
    // the time64_t cast happens only on the first parenthesized
    // term, `year*365` promotes separately.
    let yday = year / 4;
    let yday = yday.wrapping_sub(year / 100);
    let yday = yday.wrapping_add(year / 400);
    let yday = yday.wrapping_add(367 * mon / 12);
    let yday = yday.wrapping_add(day);
    let days = i64::from(yday) + i64::from(year.wrapping_mul(365)) - 719_499;
    ((days * 24 + i64::from(hour)) * 60 + i64::from(min)) * 60 + i64::from(sec)
}

/// `rtc_tm_to_time64(tm)` (drivers/rtc/lib.c:180-185):
/// `mktime64(tm->tm_year + 1900, tm->tm_mon + 1, tm->tm_mday,
/// tm->tm_hour, tm->tm_min, tm->tm_sec)`.
#[must_use]
pub fn rtc_tm_to_time64(tm: &RtcTime) -> i64 {
    mktime64(
        (tm.tm_year + 1900) as u32,
        (tm.tm_mon + 1) as u32,
        tm.tm_mday as u32,
        tm.tm_hour as u32,
        tm.tm_min as u32,
        tm.tm_sec as u32,
    )
}

/// `mc146818_get_time(time, timeout)`
/// (drivers/rtc/rtc-mc146818-lib.c:156-196) with the
/// `mc146818_get_time_callback` register capture (:110-138).
/// `fadt_century_addr` is the century CMOS register address the
/// payload decoded from the FADT (`None` iff the FADT revision < 4
/// or the byte is 0; the LIVE q35 fixture decodes 50 — F.14).
pub fn mc146818_get_time(
    pio: &mut impl RtcPio,
    timeout_ms: i32,
    fadt_century_addr: Option<u8>,
) -> (Result<RtcTime, i32>, AvoidUipReport) {
    let mut p = GetTimeCallbackParam {
        century_addr: fadt_century_addr,
        ..GetTimeCallbackParam::default()
    };
    let report = mc146818_avoid_uip(
        pio,
        |pio: &mut _, seconds, p: &mut GetTimeCallbackParam| {
            p.time.tm_sec = i32::from(seconds);
            p.time.tm_min = i32::from(pio.cmos_read(RTC_MINUTES));
            p.time.tm_hour = i32::from(pio.cmos_read(RTC_HOURS));
            p.time.tm_mday = i32::from(pio.cmos_read(RTC_DAY_OF_MONTH));
            p.time.tm_mon = i32::from(pio.cmos_read(RTC_MONTH));
            p.time.tm_year = i32::from(pio.cmos_read(RTC_YEAR));
            p.century = p.century_addr.map_or(0, |addr| pio.cmos_read(addr));
            p.ctrl = pio.cmos_read(RTC_CONTROL);
        },
        timeout_ms,
        &mut p,
    );
    if !report.found {
        // `memset(time, 0, sizeof(*time)); return -ETIMEDOUT;`
        // (:161-165) — the Err value is the literal C return.
        return (Err(-ETIMEDOUT), report);
    }
    // BCD decode (:167-175): `(!(ctrl & RTC_DM_BINARY) ||
    // RTC_ALWAYS_BCD)` — RTC_ALWAYS_BCD is 1 on x86, so ALWAYS.
    let mut time = p.time;
    if (p.ctrl & RTC_DM_BINARY) == 0 || RTC_ALWAYS_BCD {
        time.tm_sec = i32::from(bcd2bin(time.tm_sec as u8));
        time.tm_min = i32::from(bcd2bin(time.tm_min as u8));
        time.tm_hour = i32::from(bcd2bin(time.tm_hour as u8));
        time.tm_mday = i32::from(bcd2bin(time.tm_mday as u8));
        time.tm_mon = i32::from(bcd2bin(time.tm_mon as u8));
        time.tm_year = i32::from(bcd2bin(time.tm_year as u8));
        p.century = bcd2bin(p.century);
    }
    // ACPI century correction (:182-184).
    if p.century > 19 {
        time.tm_year += i32::from(p.century - 19) * 100;
    }
    // Account for differences between how the RTC uses the values
    // and how they are defined in struct rtc_time (:186-195):
    if time.tm_year <= 69 {
        time.tm_year += 100;
    }
    time.tm_mon -= 1;
    (Ok(time), report)
}

/// The `mach_get_cmos_time` (arch/x86/kernel/rtc.c:56-77) result for
/// the payload renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MachGetCmosTime {
    /// `now->tv_sec` (0 on either unusable leg).
    pub sec: i64,
    /// `now->tv_nsec` (always 0 on the RTC path).
    pub nsec: i64,
    /// The `!pm_trace_rtc_valid()` leg fired (rtc.c:64-67).
    pub pm_trace_abused: bool,
    /// The `mc146818_get_time` failure leg fired — upstream's
    /// `pr_err("Unable to read current time from RTC\n")` (:70) is
    /// the payload's to render from this flag.
    pub read_failed: bool,
    /// The slow-read `pr_warn` leg from [`AvoidUipReport`].
    pub slow_warn_ms: Option<u32>,
}

/// `mach_get_cmos_time(now)` (arch/x86/kernel/rtc.c:56-77).
/// `pm_trace_valid` is `pm_trace_rtc_valid()` (true on the pinned
/// CONFIG_PM_TRACE=n config, pm-trace.h:34).
pub fn mach_get_cmos_time(
    pio: &mut impl RtcPio,
    pm_trace_valid: bool,
    fadt_century_addr: Option<u8>,
) -> MachGetCmosTime {
    if !pm_trace_valid {
        // pm_trace abused the RTC as storage: zeros tell the caller
        // this RTC value is unusable.
        return MachGetCmosTime {
            sec: 0,
            nsec: 0,
            pm_trace_abused: true,
            read_failed: false,
            slow_warn_ms: None,
        };
    }
    let (res, report) = mc146818_get_time(pio, 1000, fadt_century_addr);
    match res {
        Ok(tm) => MachGetCmosTime {
            sec: rtc_tm_to_time64(&tm),
            nsec: 0,
            pm_trace_abused: false,
            read_failed: false,
            slow_warn_ms: report.slow_warn_ms,
        },
        Err(_) => MachGetCmosTime {
            sec: 0,
            nsec: 0,
            pm_trace_abused: false,
            read_failed: true,
            slow_warn_ms: report.slow_warn_ms,
        },
    }
}

/// `read_persistent_clock64(ts)` (arch/x86/kernel/rtc.c:108-111):
/// `x86_platform.get_wallclock(ts)` — the pinned x86-64 default is
/// `mach_get_cmos_time` (x86_init.c:152).
pub fn read_persistent_clock64(
    pio: &mut impl RtcPio,
    pm_trace_valid: bool,
    fadt_century_addr: Option<u8>,
) -> MachGetCmosTime {
    mach_get_cmos_time(pio, pm_trace_valid, fadt_century_addr)
}
