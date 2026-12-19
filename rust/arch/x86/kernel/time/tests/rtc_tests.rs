//! Host cells for the F.6c x86 CMOS/RTC wall-clock read: the
//! `mc146818_avoid_UIP` poll loop, the BCD/century decode,
//! `mktime64`, and the `mach_get_cmos_time` legs (module docs of
//! `x86_time::rtc` carry the line-by-line cites).
use x86_time::rtc::{
    bcd2bin, mach_get_cmos_time, mc146818_avoid_uip, mc146818_does_rtc_work, mc146818_get_time,
    mktime64, rtc_tm_to_time64, uip_recheck_loops_ms, MachGetCmosTime, RtcPio, RtcTime,
    RTC_ALWAYS_BCD, RTC_CONTROL, RTC_DAY_OF_MONTH, RTC_DM_BINARY, RTC_FREQ_SELECT, RTC_HOURS,
    RTC_MINUTES, RTC_MONTH, RTC_SECONDS, RTC_UIP, RTC_YEAR, UIP_RECHECK_DELAY,
};

/// Scripted CMOS: fixed register image + scripted REG_A/UIP and
/// seconds-reread glitches.
struct FakeCmos {
    regs: [u8; 128],
    /// `Some(n)`: the first `n` REG_A reads report UI_P (update in
    /// progress); `None`: REG_A is the stored value.
    uip_armed: Option<u32>,
    /// REG_A reads performed.
    reg_a_reads: u32,
    /// `Some(seq)`: the first N RTC_SECONDS reads return these
    /// values (glitch scripting), remaining reads use the stored
    /// register.
    sec_script: Option<std::vec::IntoIter<u8>>,
    sec_reads: u32,
    udelays: Vec<u32>,
    total_reads: u32,
}

impl FakeCmos {
    fn new(regs: [u8; 128]) -> Self {
        Self {
            regs,
            uip_armed: None,
            reg_a_reads: 0,
            sec_script: None,
            sec_reads: 0,
            udelays: Vec::new(),
            total_reads: 0,
        }
    }
    /// The golden-geometry image for 2023-11-14 22:13:20 (BCD).
    fn golden() -> Self {
        let mut regs = [0u8; 128];
        regs[RTC_SECONDS as usize] = 0x20;
        regs[RTC_MINUTES as usize] = 0x13;
        regs[RTC_HOURS as usize] = 0x22;
        regs[RTC_DAY_OF_MONTH as usize] = 0x14;
        regs[RTC_MONTH as usize] = 0x11;
        regs[RTC_YEAR as usize] = 0x23;
        regs[RTC_CONTROL as usize] = 0x02; // 24H set, DM_BINARY clear
        Self::new(regs)
    }
}

impl RtcPio for FakeCmos {
    fn cmos_read(&mut self, addr: u8) -> u8 {
        self.total_reads += 1;
        if addr == RTC_SECONDS {
            self.sec_reads += 1;
            if let Some(seq) = &mut self.sec_script {
                if let Some(v) = seq.next() {
                    return v;
                }
            }
        }
        if addr == RTC_FREQ_SELECT {
            self.reg_a_reads += 1;
            if let Some(n) = self.uip_armed {
                if self.reg_a_reads <= n {
                    return RTC_UIP;
                }
            }
        }
        self.regs[addr as usize]
    }
    fn cmos_write(&mut self, val: u8, addr: u8) {
        self.regs[addr as usize] = val;
    }
    fn udelay(&mut self, us: u32) {
        self.udelays.push(us);
    }
}

#[test]
fn bcd_and_loop_constants() {
    assert_eq!(bcd2bin(0x00), 0);
    assert_eq!(bcd2bin(0x23), 23);
    assert_eq!(bcd2bin(0x99), 99);
    // RTC_ALWAYS_BCD=1 (asm/mc146818rtc.h:13) — the decode leg is
    // unconditional.
    let always_bcd = RTC_ALWAYS_BCD;
    assert!(always_bcd);
    // UIP_RECHECK_DELAY_MS = 1000/100 = 10; LOOPS_MS(i) = i/10.
    assert_eq!(uip_recheck_loops_ms(0), 0);
    assert_eq!(uip_recheck_loops_ms(9), 0);
    assert_eq!(uip_recheck_loops_ms(10), 1);
    assert_eq!(uip_recheck_loops_ms(1000), 100);
}

#[test]
fn mktime64_known_epochs() {
    // kernel/time/time.c:461-480 spot values.
    assert_eq!(mktime64(1970, 1, 1, 0, 0, 0), 0);
    assert_eq!(mktime64(2001, 9, 9, 1, 46, 40), 1_000_000_000);
    assert_eq!(mktime64(2023, 11, 14, 22, 13, 20), 1_700_000_000);
    // The `mon -= 2` Jan/Feb leg (with the year back-one) and the
    // leap day:
    assert_eq!(mktime64(2000, 2, 29, 0, 0, 0), 951_782_400);
    assert_eq!(mktime64(2000, 3, 1, 0, 0, 0), 951_868_800);
    assert_eq!(mktime64(1999, 12, 31, 0, 0, 0), 946_598_400);
    assert_eq!(mktime64(2038, 1, 19, 3, 14, 7), i64::from(i32::MAX));
    assert_eq!(mktime64(2106, 2, 7, 6, 28, 15), i64::from(u32::MAX));
}

#[test]
fn rtc_tm_to_time64_leg() {
    // drivers/rtc/lib.c:180-185: +1900 year, +1 mon (0-based in).
    let tm = RtcTime {
        tm_sec: 20,
        tm_min: 13,
        tm_hour: 22,
        tm_mday: 14,
        tm_mon: 10, // November, 0-based
        tm_year: 123,
    };
    assert_eq!(rtc_tm_to_time64(&tm), 1_700_000_000);
}

#[test]
fn get_time_happy_bcd_decode() {
    // 2023-11-14 22:13:20 BCD, no UIP, no century → the full decode
    // chain: year 23 → ≤69 → +100 = 123; mon 11 → mon-- = 10.
    let mut cmos = FakeCmos::golden();
    let (res, rep) = mc146818_get_time(&mut cmos, 1000, None);
    let tm = res.expect("first-poll window");
    assert!(rep.found && rep.slow_warn_ms.is_none());
    assert_eq!(
        tm,
        RtcTime {
            tm_sec: 20,
            tm_min: 13,
            tm_hour: 22,
            tm_mday: 14,
            tm_mon: 10,
            tm_year: 123
        }
    );
    assert_eq!(rtc_tm_to_time64(&tm), 1_700_000_000);
    assert!(cmos.udelays.is_empty());
    // 1 pre-UIP sec + REG_A + revalidate sec + callback 6 reads (no
    // century) + post REG_A + final sec = 11.
    assert_eq!(cmos.total_reads, 11);
}

#[test]
fn get_time_uip_retry_and_glitch_legs() {
    // Two initial UIP-set polls → two udelay(100)s, then success.
    let mut cmos = FakeCmos::golden();
    cmos.uip_armed = Some(2);
    let (res, rep) = mc146818_get_time(&mut cmos, 1000, None);
    assert!(res.is_ok());
    assert!(rep.found);
    assert_eq!(cmos.udelays, vec![UIP_RECHECK_DELAY; 2]);

    // Seconds-change revalidation glitch (no udelay on this leg):
    // the hardware seconds advanced 0x20 → 0x21 mid-sequence; the
    // first read grabs the stale 0x20, the revalidate reads the
    // live 0x21 → mismatch, retry lands on the stable 0x21.
    let mut cmos = FakeCmos::golden();
    cmos.regs[RTC_SECONDS as usize] = 0x21;
    cmos.sec_script = Some(vec![0x20].into_iter());
    let (res, _rep) = mc146818_get_time(&mut cmos, 1000, None);
    // The callback captured the STABLE read (0x21 → 21 s).
    assert_eq!(res.expect("second window").tm_sec, 21);
    assert!(cmos.udelays.is_empty(), "mismatch leg has no udelay");
}

#[test]
fn get_time_timeout_and_work_probe() {
    // Always-UIP: the 1000 ms timeout = 10_000 loop passes, each
    // with a udelay(100); found=false → -ETIMEDOUT.
    let mut cmos = FakeCmos::golden();
    cmos.uip_armed = Some(u32::MAX);
    let rep = mc146818_avoid_uip(&mut cmos, |_pio: &mut _, _s, _p: &mut ()| (), 1000, &mut ());
    assert!(!rep.found);
    assert_eq!(rep.slow_warn_ms, None);
    assert_eq!(uip_recheck_loops_ms(cmos.reg_a_reads), 1000);
    let (res, rep) = mc146818_get_time(&mut cmos, 1000, None);
    assert_eq!(res, Err(-110)); // -ETIMEDOUT
    assert!(!rep.found);

    // mc146818_does_rtc_work: false for an always-busy RTC, true
    // for a healthy one.
    let mut dead = FakeCmos::golden();
    dead.regs[RTC_FREQ_SELECT as usize] = RTC_UIP;
    assert!(!mc146818_does_rtc_work(&mut dead));
    assert!(mc146818_does_rtc_work(&mut FakeCmos::golden()));
}

#[test]
fn get_time_century_leg() {
    // FADT century at CMOS 0x32 = BCD 0x20 (=20): year reg 0x05 →
    // bin 5, century 20 > 19 → +100 → 105 (2005); the ≤69 leg is
    // NOT re-applied after the century fold.
    let mut cmos = FakeCmos::golden();
    cmos.regs[RTC_YEAR as usize] = 0x05;
    cmos.regs[0x32] = 0x20;
    let (res, _rep) = mc146818_get_time(&mut cmos, 1000, Some(0x32));
    assert_eq!(res.expect("century window").tm_year, 105);
    // ctrl DM_BINARY SET with RTC_ALWAYS_BCD=1 still decodes BCD.
    let mut cmos = FakeCmos::golden();
    cmos.regs[RTC_CONTROL as usize] = RTC_DM_BINARY;
    let (res, _rep) = mc146818_get_time(&mut cmos, 1000, None);
    assert_eq!(res.expect("forced BCD").tm_year, 123);
}

#[test]
fn mach_get_cmos_time_legs() {
    // Healthy path: wall = the epoch seconds, nsec 0.
    let mut cmos = FakeCmos::golden();
    let got = mach_get_cmos_time(&mut cmos, true, None);
    assert_eq!(
        got,
        MachGetCmosTime {
            sec: 1_700_000_000,
            nsec: 0,
            pm_trace_abused: false,
            read_failed: false,
            slow_warn_ms: None
        }
    );

    // pm_trace_abused (rtc.c:64-67): zeros, and NO port traffic.
    let mut cmos = FakeCmos::golden();
    let got = mach_get_cmos_time(&mut cmos, false, None);
    assert!(got.pm_trace_abused);
    assert_eq!(got.sec, 0);
    assert_eq!(cmos.total_reads, 0, "the abusable RTC is never touched");

    // Read failure (rtc.c:69-73): zeros + the pr_err flag.
    let mut cmos = FakeCmos::golden();
    cmos.uip_armed = Some(u32::MAX);
    let got = mach_get_cmos_time(&mut cmos, true, None);
    assert!(got.read_failed);
    assert_eq!((got.sec, got.nsec), (0, 0));
}
