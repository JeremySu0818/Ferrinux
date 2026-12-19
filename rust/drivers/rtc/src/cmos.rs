//! `drivers/rtc/rtc-cmos.c` — the driver's DECISION legs, pinned
//! v7.3.9. The port sequences (mc146818_does_rtc_work, the REG_A
//! freq write, cmos_irq_disable, the control read, the alarm read)
//! run LIVE in the payload through the x86-time CMOS seam; the
//! ioport claim, the IRQ8 request, the fixed-event install and the
//! device-model legs run through the payload's live layers. This
//! module owns what the probe DECIDES from the FADT + the fixture.

use acpi_parse::fadt::Fadt;

/// `NVRAM_OFFSET (RTC_REG_D + 1)` (rtc-cmos.c:662;
/// RTC_REG_D = 13, include/linux/mc146818rtc.h:66): NVRAM starts
/// at register 14.
pub const NVRAM_OFFSET: u32 = 14;

/// `driver_name` ("rtc_cmos", rtc-cmos.c:~100) — the
/// request_region name BEFORE `rename_region(ports,
/// dev_name(&cmos_rtc.rtc->dev))` renames it to "rtc0" (:1064).
pub const DRIVER_NAME: &[u8] = b"rtc_cmos";

/// `acpi_cmos_rtc_ids[]` (rtc-cmos.c:1439-1441 = `ACPI_CMOS_RTC_IDS`,
/// include/linux/acpi.h:830-834): the platform driver's
/// `.driver.acpi_match_table` — matched against the PNP0B00:00
/// platform device's companion hid (F.10a default enumeration).
pub static CMOS_RTC_ACPI_IDS: [&[u8]; 3] = [b"PNP0B00", b"PNP0B01", b"PNP0B02"];

/// The file-static `cmos_rtc` singleton (rtc-cmos.c:~150-165) —
/// the subset the boot era populates. `usize::MAX` fields model the
/// C NULL members.
pub struct CmosDriver {
    /// `cmos_rtc.dev` — the "there can be only one ..." gate
    /// (:980-982 `if (cmos_rtc.dev) return -EBUSY`).
    pub dev: usize,
    /// `cmos_rtc.irq` (:1006, from `platform_get_irq_optional`).
    pub irq: i32,
    /// `cmos_rtc.iomem` — the claim's resource-tree id.
    pub iomem_rid: usize,
    /// The NVRAM address-space heuristic result (:1015-1028).
    pub address_space: u32,
    /// FADT-captured (wake_setup) AFTER the >= 128 clamps.
    pub day_alrm: u8,
    pub mon_alrm: u8,
    pub century: u8,
    /// `cmos_rtc.rtc` — index into the `RtcCore` device table.
    pub rtc_idx: usize,
    /// `hpet_registered` (local in cmos_do_probe :1001 but state
    /// the cleanup legs read — modeled for the endstate gate).
    pub hpet_registered: bool,
}

impl CmosDriver {
    pub const NULL: usize = usize::MAX;
    pub const NEW: CmosDriver = CmosDriver {
        dev: Self::NULL,
        irq: -1,
        iomem_rid: Self::NULL,
        address_space: 0,
        day_alrm: 0,
        mon_alrm: 0,
        century: 0,
        rtc_idx: Self::NULL,
        hpet_registered: false,
    };
}

/// `ACPI_FADT_S4_RTC_WAKE = (1<<7)` (actbl.h:283): the
/// acpi_cmos_wake_setup gate for the golden's
/// `RTC can wake from S4` line (rtc-cmos.c:893-894).
pub const ACPI_FADT_S4_RTC_WAKE: u32 = 1 << 7;

/// RTC_CONTROL (== RTC_REG_B == 11) bits (mc146818rtc.h:97-104):
/// SET 0x80, PIE 0x40, AIE 0x20, UIE 0x10.
pub const RTC_SET: u8 = 0x80;
pub const RTC_PIE: u8 = 0x40;
pub const RTC_AIE: u8 = 0x20;
pub const RTC_UIE: u8 = 0x10;
/// RTC_24H (mc146818rtc.h:103): the `only 24-hr supported` gate
/// (rtc-cmos.c:1103-1107).
pub const RTC_24H: u8 = 0x02;

/// Register indices (mc146818rtc.h:49-66) — the x86
/// `rtc_cmos_read/write` passes these straight to the 0x70 index
/// port (`addr & ~RTC_VALID_MASK`): REG_A=10 (== RTC_FREQ_SELECT,
/// :74), REG_B=11 (== RTC_CONTROL, :95), REG_C=12; the alarm block
/// RTC_SECONDS_ALARM=1, RTC_MINUTES_ALARM=3, RTC_HOURS_ALARM=5,
/// and (day_alrm==0) RTC_DAY_OF_MONTH=7 / RTC_MONTH=8 carry the
/// alarm fields (cmos_read_alarm's selects, rtc-cmos.c:325-345).
pub const RTC_REG_A: u8 = 10;
pub const RTC_REG_B: u8 = 11;
pub const RTC_REG_C: u8 = 12;
pub const RTC_SECONDS_ALARM: u8 = 1;
pub const RTC_MINUTES_ALARM: u8 = 3;
pub const RTC_HOURS_ALARM: u8 = 5;
pub const RTC_DAY_OF_MONTH: u8 = 7;
pub const RTC_MONTH: u8 = 8;
/// `RTC_REF_CLCK_32KHZ` (mc146818rtc.h:83) = 0x20; the probe's
/// `CMOS_WRITE(RTC_REF_CLCK_32KHZ | 0x06, RTC_FREQ_SELECT)`
/// (rtc-cmos.c:1091 — divider reset bits 0x06) writes 0x26.
pub const RTC_REF_CLCK_32KHZ: u8 = 0x20;
pub const FREQ_WRITE_VAL: u8 = RTC_REF_CLCK_32KHZ | 0x06;
/// `RTC_RATE_SELECT` (mc146818rtc.h:89) — the freq-register mask.
pub const RTC_RATE_SELECT: u8 = 0x0F;

/// What `acpi_cmos_wake_setup` (rtc-cmos.c:873-899) computes from
/// the FADT (the `acpi_disabled` false leg runs;
/// `use_acpi_alarm_quirks()` is the DMI table — no fixture match,
/// recorded).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WakeSetup {
    /// `cmos_rtc.day_alrm = acpi_gbl_FADT.day_alarm` BEFORE the
    /// probe's `>= 128 → 0` clamp (rtc-cmos.c:1037-1039).
    pub day_alrm: u8,
    pub mon_alrm: u8,
    /// `cmos_rtc.century = acpi_gbl_FADT.century` BEFORE its clamp
    /// (:1045-1047). NONZERO is the golden's `, y3k` leg (LIVE
    /// fixture: 50 — QEMU's CMOS century register).
    pub century: u8,
    /// The S4 leg (`flags & ACPI_FADT_S4_RTC_WAKE` → the print).
    /// `device_init_wakeup(dev, true)` runs UNCONDITIONALLY
    /// (:895-897 "RTC always wakes from S1/S2/S3, and often
    /// S4/STD").
    pub print_s4: bool,
}

/// `acpi_cmos_wake_setup` legs (the "ACPI tables bug workaround"
/// `month_alarm && !day_alarm → month 0 + dev_dbg`, :884-888, is
/// applied first).
pub fn wake_setup(fadt: &Fadt) -> WakeSetup {
    let mut mon = fadt.month_alarm;
    let day = fadt.day_alarm;
    if mon != 0 && day == 0 {
        mon = 0; // dev_dbg "bogus FADT month_alarm" — debug-only.
    }
    WakeSetup {
        day_alrm: day,
        mon_alrm: mon,
        century: fadt.century,
        print_s4: fadt.flags & ACPI_FADT_S4_RTC_WAKE != 0,
    }
}

/// The probe's clamps (rtc-cmos.c:1037-1047): each of
/// day_alrm/mon_alrm/century `>= 128 → 0`.
pub fn clamp_alarm(v: u8) -> u8 {
    if v >= 128 {
        0
    } else {
        v
    }
}

/// The NVRAM address-space heuristic (rtc-cmos.c:1015-1027): x86
/// base 128; `can_bank2 && ports->end > ports->start + 1` ⇒ 256.
/// `RTC_PORT` is defined on x86 ⇒ `can_bank2 == true` (:209); the
/// fixture PNP0B00 _CRS span 0x70-0x77 ⇒ 256.
pub fn address_space(port_start: u64, port_end: u64) -> u32 {
    if port_end > port_start + 1 {
        256
    } else {
        128
    }
}

/// `nvmem_cfg.size = address_space - NVRAM_OFFSET` (:1147) — the
/// golden's `242 bytes nvram` = 256 - 14.
pub fn nvram_size(address_space: u32) -> u32 {
    address_space - NVRAM_OFFSET
}

/// `is_valid_irq(n)` — rtc-cmos.c's OWN macro (:117):
/// `((n) > 0)`.
pub fn is_valid_irq(irq: i32) -> bool {
    irq > 0
}

/// `cmos_no_alarm` (rtc-cmos.c:240-243). The fixture carries IRQ 8
/// ⇒ false with any acpi-alarm value; `use_acpi_alarm` is the
/// module param + DMI quirks (never engage on this family —
/// recorded).
pub fn cmos_no_alarm(irq_valid: bool, use_acpi_alarm: bool) -> bool {
    !irq_valid && !use_acpi_alarm
}

/// The `alarm_offset_max` select (rtc-cmos.c:1057-1062, applied by
/// devm_rtc_allocate_device's caller).
pub fn alarm_offset_max(mon_alrm: u8, day_alrm: u8) -> u64 {
    if mon_alrm != 0 {
        crate::core::SECS_PER_YEAR - 1
    } else if day_alrm != 0 {
        crate::core::SECS_PER_MONTH - 1
    } else {
        crate::core::SECS_PER_DAY - 1
    }
}

/// `RTC_DM_BINARY` (mc146818rtc.h:101) + `RTC_ALWAYS_BCD` (x86
/// asm/mc146818rtc.h:13 == 1 ⇒ the read-alarm decode gate
/// `!(ctrl & RTC_DM_BINARY) || RTC_ALWAYS_BCD` is ALWAYS true on
/// this architecture (rtc-cmos.c:367).
pub const RTC_DM_BINARY: u8 = 0x04;
pub const RTC_ALWAYS_BCD: bool = true;

/// `bcd2bin` (include/linux/bcd.h:20 `const_bcd2bin`).
pub fn bcd2bin(v: u8) -> u8 {
    (v & 0x0f) + (v >> 4) * 10
}

/// Post-`mc146818_avoid_UIP` state of `cmos_read_alarm`
/// (rtc-cmos.c:325-402): the callback captured raw alarm-register
/// bytes + `rtc_control`; this is the BCD decode (with the
/// range-gated `-1` legs) + the `enabled` flag. Day/month inputs
/// are `Option` — with `day_alrm == 0` (the LIVE fixture) the
/// callback never reads them and the decode leaves them at -1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlarmState {
    pub sec: i32,
    pub min: i32,
    pub hour: i32,
    pub mday: i32,
    pub mon: i32,
    /// `t->enabled = !!(rtc_control & RTC_AIE)`; `pending` is
    /// hardcoded 0 (:401).
    pub enabled: bool,
}

/// `cmos_read_alarm`'s decode legs given the callback captures.
/// `Err(-ETIMEDOUT)` models the early `cmos_no_alarm` leg; the
/// avoid_UIP timeout `-EIO` leg is the caller's (the LIVE seam in
/// x86-time reports it).
#[allow(clippy::too_many_arguments)]
pub fn read_alarm_decode(
    no_alarm: bool,
    rtc_control: u8,
    day_alrm: u8,
    mon_alrm: u8,
    raw_sec: u8,
    raw_min: u8,
    raw_hour: u8,
    raw_mday: Option<u8>,
    raw_mon: Option<u8>,
) -> Result<AlarmState, i32> {
    if no_alarm {
        return Err(-110); // -ETIMEDOUT (:334)
    }
    let decode = RTC_ALWAYS_BCD || (rtc_control & RTC_DM_BINARY == 0);
    let (mut sec, mut min, mut hour, mut mday, mut mon) = (
        raw_sec as i32,
        raw_min as i32,
        raw_hour as i32,
        raw_mday.map_or(-1i32, |v| (v & 0x3f) as i32),
        raw_mon.map_or(-1i32, |v| v as i32),
    );
    // Callback legs already applied for day/month: `& 0x3f`, `0 ->
    // -1` (only when day_alrm/mon_alrm nonzero — else not read).
    if day_alrm != 0 && mday == 0 {
        mday = -1;
    }
    if day_alrm != 0 && mon_alrm != 0 && mon == 0 {
        mon = -1;
    }
    if decode {
        sec = if (sec as u32) < 0x60 {
            bcd2bin(sec as u8) as i32
        } else {
            -1
        };
        min = if (min as u32) < 0x60 {
            bcd2bin(min as u8) as i32
        } else {
            -1
        };
        hour = if (hour as u32) < 0x24 {
            bcd2bin(hour as u8) as i32
        } else {
            -1
        };
        if day_alrm != 0 {
            mday = if mday >= 0 && (mday as u32) <= 0x31 {
                bcd2bin(mday as u8) as i32
            } else {
                -1
            };
            if mon_alrm != 0 {
                mon = if mon >= 0 && (mon as u32) <= 0x12 {
                    bcd2bin(mon as u8) as i32 - 1
                } else {
                    -1
                };
            }
        }
    }
    Ok(AlarmState {
        sec,
        min,
        hour,
        mday,
        mon,
        enabled: rtc_control & RTC_AIE != 0,
    })
}

/// `use_hpet_alarm()` (rtc-cmos.c:196-199):
/// `is_hpet_enabled() && !cmos_use_acpi_alarm()` — the fixture:
/// HPET enabled (the F.6 era's hpet clockevent), acpi-alarm off ⇒
/// TRUE: the handler is `hpet_rtc_interrupt` (not the raw CMOS
/// one), `hpet_rtc_timer_init()` runs (:1110) and the print gains
/// `, hpet irqs`.
pub fn use_hpet_alarm(hpet_enabled: bool, use_acpi_alarm: bool) -> bool {
    hpet_enabled && !use_acpi_alarm
}

/// The `cmos_rtc_ops` feature legs: `__devm_rtc_register_device`
/// (class.c:404-409) clears RTC_FEATURE_ALARM iff `!ops->set_alarm`
/// (the cmos ops HAVE it); the CORRECTION feature needs
/// `ops->set_offset` (the cmos ops do NOT).
pub const OPS_HAS_SET_ALARM: bool = true;
pub const OPS_HAS_SET_OFFSET: bool = false;

/// The L344 `dev_info` format `"%s%s, %d bytes nvram%s\n"`
/// (rtc-cmos.c:1153-1161) rendered from model state.
pub struct AlarmPrint {
    pub no_alarm: bool,
    pub mon_alrm: u8,
    pub day_alrm: u8,
    pub century: u8,
    pub nvram_bytes: u32,
    pub hpet: bool,
}

impl AlarmPrint {
    /// `cmos_no_alarm → "no alarms" : mon → "alarms up to one
    /// year" : day → "alarms up to one month" : "alarms up to one
    /// day"` (the printf's first %s).
    pub fn alarm_part(&self) -> &'static [u8] {
        if self.no_alarm {
            b"no alarms"
        } else if self.mon_alrm != 0 {
            b"alarms up to one year"
        } else if self.day_alrm != 0 {
            b"alarms up to one month"
        } else {
            b"alarms up to one day"
        }
    }

    /// The exact bytes between the dev_info prefix and the newline
    /// (golden: `alarms up to one day, y3k, 242 bytes nvram, hpet
    /// irqs`); returns the count written.
    pub fn write(&self, buf: &mut [u8]) -> usize {
        let mut n = 0usize;
        {
            let mut put = |s: &[u8]| {
                let k = s.len().min(buf.len() - n);
                buf[n..n + k].copy_from_slice(&s[..k]);
                n += k;
            };
            put(self.alarm_part());
            if self.century != 0 {
                put(b", y3k");
            }
            put(b", ");
        }
        let mut tmp = [0u8; 10];
        let mut v = self.nvram_bytes;
        let mut i = tmp.len();
        loop {
            i -= 1;
            tmp[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        {
            let mut put = |s: &[u8]| {
                let k = s.len().min(buf.len() - n);
                buf[n..n + k].copy_from_slice(&s[..k]);
                n += k;
            };
            put(&tmp[i..]);
            put(b" bytes nvram");
            if self.hpet {
                put(b", hpet irqs");
            }
        }
        n
    }
}
