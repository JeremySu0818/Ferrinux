//! Host cells for F.14a: the rtc-core registry (ida naming +
//! defaults), `acpi_cmos_wake_setup`'s FADT legs, the probe clamps,
//! the address-space/NVRAM heuristic, the alarm classification and
//! the L344 print rendering, and `cmos_read_alarm`'s decode legs.
//! All fixtures mirror the LIVE q35 family (FADT rev 0x42,
//! century=50, day/mon alarm 0, flags bit7 set, IRQ 8).
use acpi_parse::fadt::Fadt;
use rtc_core::cmos::*;
use rtc_core::core::*;

/// Minimal synthetic FACP (>= 0x74 for Fadt::parse) carrying the
/// F.14 bytes.
fn fadt_with(rev: u8, len: usize, day: u8, mon: u8, century: u8, flags: u32) -> Fadt {
    let mut t = vec![0u8; len];
    t[..4].copy_from_slice(b"FACP");
    t[4..8].copy_from_slice(&(len as u32).to_le_bytes());
    t[8] = rev;
    t[0x6A] = day;
    t[0x6B] = mon;
    t[0x6C] = century;
    t[0x70..0x74].copy_from_slice(&flags.to_le_bytes());
    Fadt::parse(&t).expect("parse")
}

/// The LIVE q35 FADT legs: day/mon 0, century 50, S4_RTC_WAKE set.
#[test]
fn wake_setup_live_fixture() {
    let f = fadt_with(0x42, 0x114, 0, 0, 50, 0x84A5);
    assert_eq!(f.day_alarm, 0);
    assert_eq!(f.month_alarm, 0);
    assert_eq!(f.century, 50);
    assert_eq!(f.flags & ACPI_FADT_S4_RTC_WAKE, 1 << 7, "bit7 set");
    let w = wake_setup(&f);
    assert_eq!(
        w,
        WakeSetup {
            day_alrm: 0,
            mon_alrm: 0,
            century: 50,
            print_s4: true,
        }
    );
}

#[test]
fn wake_setup_s4_gate_and_month_workaround() {
    // flags bit7 CLEAR -> no print, fields still copied.
    let f = fadt_with(0x42, 0x74, 0x7F, 0x00, 127, 0x0000);
    let w = wake_setup(&f);
    assert!(!w.print_s4);
    assert_eq!((w.day_alrm, w.mon_alrm, w.century), (0x7F, 0, 127));

    // "ACPI tables bug workaround" (rtc-cmos.c:884-888):
    // month nonzero + day zero -> month 0 (dev_dbg only).
    let f = fadt_with(0x42, 0x74, 0, 0x0A, 0, 1 << 7);
    let w = wake_setup(&f);
    assert_eq!((w.day_alrm, w.mon_alrm), (0, 0));
    assert!(w.print_s4);

    // Both nonzero -> both kept.
    let f = fadt_with(0x42, 0x74, 0x01, 0x02, 0, 0);
    let w = wake_setup(&f);
    assert_eq!((w.day_alrm, w.mon_alrm), (1, 2));
}

/// Length gating: bytes at/after the table length read 0; the
/// century is RAW (the rev>=4 gate is the mc146818 consumer's).
#[test]
fn fadt_length_gating_raw() {
    let f = fadt_with(3, 0x74, 0, 0, 0, 0);
    assert_eq!(f.century, 0);
    // A rev-3 table still exposes a raw century when it is long
    // enough (ACPICA copies by LENGTH; no revision gate).
    let f = fadt_with(3, 0x74 + 8, 0xAB, 0xCD, 0x32, 0);
    assert_eq!((f.day_alarm, f.month_alarm, f.century), (0xAB, 0xCD, 0x32));
}

#[test]
fn clamps_and_address_space() {
    // rtc-cmos.c:1037-1047: >= 128 -> 0.
    assert_eq!(clamp_alarm(127), 127);
    assert_eq!(clamp_alarm(128), 0);
    assert_eq!(clamp_alarm(255), 0);

    // rtc-cmos.c:1027-1028: can_bank2 && end > start+1 -> 256.
    assert_eq!(address_space(0x70, 0x77), 256);
    assert_eq!(address_space(0x70, 0x71), 128); // end == start+1 -> 128
    assert_eq!(address_space(0x70, 0x70), 128);
    // The golden's "242 bytes nvram" = 256 - NVRAM_OFFSET(14).
    assert_eq!(nvram_size(address_space(0x70, 0x77)), 242);
}

/// `is_valid_irq` is rtc-cmos.c's OWN macro (:117) — `> 0`, NOT the
/// mc146818 header's range check.
#[test]
fn is_valid_irq_macro() {
    assert!(is_valid_irq(8));
    assert!(is_valid_irq(1));
    assert!(!is_valid_irq(0));
    assert!(!is_valid_irq(-1));
    // cmos_no_alarm (rtc-cmos.c:240-243).
    assert!(!cmos_no_alarm(true, false)); // LIVE: irq 8 valid
    assert!(cmos_no_alarm(false, false));
    assert!(!cmos_no_alarm(false, true)); // acpi-alarm keeps alarms
}

#[test]
fn alarm_offset_max_selects() {
    // rtc-cmos.c:1057-1062 with the :1036-1038 macros (MONTH = 28
    // DAYS, YEAR = 365 DAYS).
    assert_eq!(alarm_offset_max(0, 0), SECS_PER_DAY - 1);
    assert_eq!(alarm_offset_max(0, 1), SECS_PER_MONTH - 1);
    assert_eq!(alarm_offset_max(1, 1), SECS_PER_YEAR - 1);
    assert_eq!(alarm_offset_max(1, 0), SECS_PER_YEAR - 1);
    assert_eq!(SECS_PER_MONTH, 28 * 86_400);
}

/// use_hpet_alarm: the fixture is HPET-enabled + no acpi alarm.
#[test]
fn hpet_alarm_leg() {
    assert!(use_hpet_alarm(true, false)); // LIVE
    assert!(!use_hpet_alarm(false, false));
    assert!(!use_hpet_alarm(true, true));
}

/// The golden L344 body rendered byte-exactly from model state.
#[test]
fn alarm_print_byte_exact() {
    // LIVE q35: "alarms up to one day, y3k, 242 bytes nvram, hpet irqs"
    let p = AlarmPrint {
        no_alarm: false,
        mon_alrm: 0,
        day_alrm: 0,
        century: 50,
        nvram_bytes: 242,
        hpet: true,
    };
    let mut buf = [0u8; 128];
    let n = p.write(&mut buf);
    assert_eq!(
        &buf[..n],
        b"alarms up to one day, y3k, 242 bytes nvram, hpet irqs"
    );

    // No y3k, no hpet: "no alarms, 114 bytes nvram"
    let p = AlarmPrint {
        no_alarm: true,
        mon_alrm: 0,
        day_alrm: 0,
        century: 0,
        nvram_bytes: 128 - NVRAM_OFFSET,
        hpet: false,
    };
    let n = p.write(&mut buf);
    assert_eq!(&buf[..n], b"no alarms, 114 bytes nvram");

    // month/day selects for the first %s.
    let p = AlarmPrint {
        no_alarm: false,
        mon_alrm: 0x08,
        day_alrm: 0x07,
        century: 0,
        nvram_bytes: 242,
        hpet: false,
    };
    assert_eq!(p.alarm_part(), b"alarms up to one year");
    let p2 = AlarmPrint {
        mon_alrm: 0,
        day_alrm: 0x07,
        ..p
    };
    assert_eq!(p2.alarm_part(), b"alarms up to one month");
}

/// `rtc_allocate_device` + `dev_set_name("rtc%d")` at ALLOCATE time
/// (why rename_region already sees "rtc0") + the upstream defaults
/// (core.c:224-231) + ida exhaustion.
#[test]
fn rtc_core_ida_naming_and_defaults() {
    let mut core = RtcCore::NEW;
    assert!(!core.class_registered);
    assert_eq!(core.allocate(false), Err(-6)); // no parent device
    assert_eq!(core.allocate(true), Ok(0));
    assert_eq!(core.name(0), b"rtc0");
    {
        let d = &core.devices[0];
        assert!(d.used && d.initialized);
        assert_eq!(d.irq_freq, ALLOC_IRQ_FREQ);
        assert_eq!(d.max_user_freq, ALLOC_MAX_USER_FREQ);
        assert_eq!(d.set_offset_nsec, ALLOC_SET_OFFSET_NSEC);
        assert_eq!(d.set_offset_nsec, 1_000_000_000 + 5_000_000);
        assert!(d.feature_alarm); // set until a clear_bit leg
        assert!(!d.registered);
    }
    assert_eq!(core.allocate(true), Ok(1));
    assert_eq!(core.name(1), b"rtc1");
    for i in 2..RTC_DEV_MAX - 1 {
        assert_eq!(core.allocate(true), Ok(i));
    }
    // two-digit dev_set_name render (RTC_DEV_MAX 16 ⇒ id 15):
    assert_eq!(core.allocate(true), Ok(15));
    assert_eq!(core.name(15), b"rtc15");
    assert_eq!(core.allocate(true), Err(-28)); // ida -ENOSPC stand-in
    core.mark_registered(0);
    assert!(core.devices[0].registered);
    assert!(core.devices[0].cdev_added);
}

/// `cmos_read_alarm` decode legs (rtc-cmos.c:325-402) on the LIVE
/// fixture shape: day_alrm/mon_alrm 0 (alarm regs zeroed by QEMU),
/// REG_B with AIE clear -> enabled false; BCD mode (DM_BINARY
/// clear, and x86 RTC_ALWAYS_BCD anyway).
#[test]
fn read_alarm_decode_legs() {
    // BCD raw 0x12/0x34/0x15 -> 12:34:15.
    let a = read_alarm_decode(false, 0x02, 0, 0, 0x12, 0x34, 0x15, None, None).unwrap();
    assert_eq!((a.sec, a.min, a.hour), (12, 34, 15));
    assert_eq!((a.mday, a.mon), (-1, -1)); // day_alrm == 0: never read
    assert!(!a.enabled);
    // AIE set -> enabled.
    let a = read_alarm_decode(false, 0x22, 0, 0, 0, 0, 0, None, None).unwrap();
    assert!(a.enabled);
    assert_eq!((a.sec, a.min, a.hour), (0, 0, 0));
    // Out-of-range raws -> -1 legs (0x99 > 0x60 BCD-invalid).
    let a = read_alarm_decode(false, 0x02, 0, 0, 0x99, 0x77, 0x55, None, None).unwrap();
    assert_eq!((a.sec, a.min, a.hour), (-1, -1, -1));
    // With day/month registers (day_alrm=7, mon_alrm=8): BCD 0x15
    // -> 15; month 0x07 -> 7-1 = 6; callback 0 -> -1 legs.
    let a = read_alarm_decode(false, 0x02, 7, 8, 0x00, 0x00, 0x00, Some(0x15), Some(0x07)).unwrap();
    assert_eq!((a.mday, a.mon), (15, 6));
    let a = read_alarm_decode(false, 0x02, 7, 8, 0x00, 0x00, 0x00, Some(0x00), Some(0x00)).unwrap();
    assert_eq!((a.mday, a.mon), (-1, -1));
    // `& 0x3f` mask from the callback: DONT_CARE 0x40 -> 0 -> -1.
    let a = read_alarm_decode(false, 0x02, 7, 0, 0x00, 0x00, 0x00, Some(0x40), None).unwrap();
    assert_eq!(a.mday, -1);
    // cmos_no_alarm -> -ETIMEDOUT before any read.
    assert_eq!(
        read_alarm_decode(true, 0x02, 0, 0, 0, 0, 0, None, None),
        Err(-110)
    );
}

/// The ops-table feature legs (class.c:404-409 + cmos ops):
/// set_alarm present keeps RTC_FEATURE_ALARM; set_offset absent
/// keeps CORRECTION cleared.
#[test]
fn ops_feature_legs() {
    // cmos_rtc_ops has set_alarm and NO set_offset (rtc-cmos.c's
    // ops table): the pins match, class.c:404-409 select legs.
    let has_set_alarm = OPS_HAS_SET_ALARM;
    let has_set_offset = OPS_HAS_SET_OFFSET;
    assert!(has_set_alarm);
    assert!(!has_set_offset);
}
