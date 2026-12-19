//! Host cells for the F.14a HPET RTC emulation
//! (arch/x86/kernel/hpet.c CONFIG_HPET_EMULATE_RTC, modeled by
//! `x86_hpet::rtc_emul`): the register handler slot legs, the lazy
//! default-delta + one-shot arm sequence, the freq select, the
//! mask/disable chain, and the boot-critical single-firing
//! semantics of `hpet_rtc_interrupt` (flags==0 -> channel disabled,
//! silent IRQ_HANDLED).
use x86_hpet::rtc_emul::*;
use x86_hpet::{
    HpetAccess, HPET_COUNTER, HPET_T1_CFG, HPET_T1_CMP, HPET_TN_32BIT, HPET_TN_ENABLE,
    HPET_TN_PERIODIC,
};

struct MockHpet {
    counter: u32,
    t1_cfg: u32,
    t1_cmp: u32,
    writes: Vec<(u32, u32)>,
}

impl MockHpet {
    fn new(counter: u32) -> Self {
        MockHpet {
            counter,
            t1_cfg: 0,
            t1_cmp: 0xFFFF_FFFF, // reset default
            writes: Vec::new(),
        }
    }
}

impl HpetAccess for MockHpet {
    fn readl(&mut self, offset: u32) -> u32 {
        match offset {
            HPET_COUNTER => self.counter,
            HPET_T1_CFG => self.t1_cfg,
            HPET_T1_CMP => self.t1_cmp,
            _ => 0,
        }
    }
    fn writel(&mut self, value: u32, offset: u32) {
        self.writes.push((offset, value));
        match offset {
            HPET_T1_CMP => self.t1_cmp = value,
            HPET_T1_CFG => self.t1_cfg = value,
            _ => {}
        }
    }
    fn udelay(&mut self, _us: u32) {}
    fn rdtsc(&mut self) -> u64 {
        0
    }
}

// QEMU q35: 100 MHz counter; the hpet clockevent's mult/shift the
// payload supplies live. Synthetic pair here: mult 262144, shift 18
// (mult/2^shift = 1 tick = 10 ns).
const MULT: u32 = 262_144;
const SHIFT: u32 = 18;

fn expected_default_delta() -> u32 {
    (((MULT as u64) * 1_000_000_000) >> (SHIFT + DEFAULT_RTC_SHIFT)) as u32
}

#[test]
fn register_slot_legs() {
    let mut e = HpetRtcEmul::NEW;
    assert_eq!(
        e.register_irq_handler(false, RtcIrqHandler::CmosInterrupt),
        -19
    );
    assert_eq!(
        e.register_irq_handler(true, RtcIrqHandler::CmosInterrupt),
        0
    );
    assert_eq!(e.irq_handler, Some(RtcIrqHandler::CmosInterrupt));
    assert_eq!(
        e.register_irq_handler(true, RtcIrqHandler::CmosInterrupt),
        -16
    );
    e.unregister_irq_handler(true);
    assert_eq!(e.irq_handler, None);
}

#[test]
fn timer_init_lazy_delta_and_oneshot_arm() {
    let mut e = HpetRtcEmul::NEW;
    let mut m = MockHpet::new(1000);
    // HPET disabled: C returns 0, touches nothing.
    assert_eq!(e.timer_init(false, &mut m, MULT, SHIFT), Ok(0));
    assert!(m.writes.is_empty());
    assert_eq!(e.default_delta, 0);

    assert_eq!(e.timer_init(true, &mut m, MULT, SHIFT), Ok(1));
    let d = expected_default_delta();
    assert_ne!(d, 0);
    assert_eq!(e.default_delta, d);
    // C's exact sequence: read COUNTER, write CMP(cnt+d), read CFG,
    // write CFG with PERIODIC cleared + ENABLE|32BIT set.
    assert_eq!(
        m.writes,
        vec![
            (HPET_T1_CMP, 1000u32.wrapping_add(d)),
            (HPET_T1_CFG, HPET_TN_ENABLE | HPET_TN_32BIT),
        ]
    );
    assert_eq!(e.t1_cmp, 1000u32.wrapping_add(d));

    // A pre-set periodic config gets PERIODIC cleared; the delta
    // select uses pie_delta ONLY with PIE set AND pie_limit == 0
    // (the C condition `!(flags & PIE) || pie_limit`).
    let mut e2 = HpetRtcEmul::NEW;
    e2.flags = RTC_PIE;
    e2.pie_limit = 0;
    e2.pie_delta = 12345;
    let mut m2 = MockHpet::new(7);
    m2.t1_cfg = HPET_TN_PERIODIC | HPET_TN_ENABLE;
    assert_eq!(e2.timer_init(true, &mut m2, MULT, SHIFT), Ok(1));
    assert_eq!(m2.writes[0], (HPET_T1_CMP, 7 + 12345));
    assert_eq!(m2.writes[1], (HPET_T1_CFG, HPET_TN_ENABLE | HPET_TN_32BIT));
    // the lazy default delta was still COMPUTED (even though
    // pie_delta got selected):
    assert_eq!(e2.default_delta, d);
}

#[test]
fn set_periodic_freq_selects() {
    let mut e = HpetRtcEmul::NEW;
    assert_eq!(e.set_periodic_freq(false, 1024, MULT, SHIFT), Ok(0));
    // freq > 64 (the probe's 1024): live delta from mult/shift,
    // limit 0.
    assert_eq!(e.set_periodic_freq(true, 1024, MULT, SHIFT), Ok(1));
    let want = (((MULT as u64) * 1_000_000_000 / 1024) >> SHIFT) as u32;
    assert_eq!(e.pie_delta, want);
    assert_eq!(e.pie_limit, 0);
    // freq <= 64: limit = 64/freq.
    assert_eq!(e.set_periodic_freq(true, 32, MULT, SHIFT), Ok(1));
    assert_eq!(e.pie_limit, 2);
    assert_eq!(e.pie_delta, want, "delta untouched on the limit leg");
}

#[test]
fn mask_set_and_disable_chain() {
    let mut e = HpetRtcEmul::NEW;
    let mut m = MockHpet::new(0);
    m.t1_cfg = HPET_TN_ENABLE;
    // cmos_irq_disable(PIE|AIE|UIE) on a fresh emul: flags stay 0,
    // and the flags==0 check still DISABLES the channel (:1322).
    assert_eq!(e.mask_rtc_irq_bit(true, &mut m, 0x70), 1);
    assert_eq!(m.t1_cfg & HPET_TN_ENABLE, 0);
    assert_eq!(e.flags, 0);
    // partial mask keeps the channel enabled while bits remain.
    let mut e = HpetRtcEmul::NEW;
    e.flags = RTC_PIE | RTC_UIE;
    m.t1_cfg = HPET_TN_ENABLE;
    assert_eq!(e.mask_rtc_irq_bit(true, &mut m, RTC_UIE), 1);
    assert_eq!(e.flags, RTC_PIE);
    assert_ne!(m.t1_cfg & HPET_TN_ENABLE, 0);
    // set_rtc_irq_bit UIE-first arms prev_update_sec = -1 and
    // re-inits on the 0 -> nonzero transition.
    let mut e = HpetRtcEmul::NEW;
    e.default_delta = 100;
    let mut m = MockHpet::new(50);
    assert_eq!(e.set_rtc_irq_bit(true, &mut m, RTC_UIE, MULT, SHIFT), Ok(1));
    assert_eq!(e.prev_update_sec, -1);
    assert_eq!(e.flags, RTC_UIE);
    assert_eq!(m.t1_cmp, 150, "re-armed via timer_init");
}

/// The boot-critical sequence: probe arms T1 (one-shot, ~16 ms
/// ahead); the single firing sees flags==0, DISABLES the channel,
/// advances the comparator once (lost 0) and returns IRQ_HANDLED.
#[test]
fn boot_single_firing_semantics() {
    let mut e = HpetRtcEmul::NEW;
    let mut m = MockHpet::new(10_000);
    assert_eq!(e.timer_init(true, &mut m, MULT, SHIFT), Ok(1));
    let armed = e.t1_cmp;
    let d = e.default_delta;
    assert!(hpet_cnt_ahead(armed, 10_000));

    // Time passes: the counter reaches the comparator (the firing).
    m.counter = armed;
    m.writes.clear();
    assert_eq!(e.rtc_interrupt(&mut m), Ok(IRQ_HANDLED));
    // reinit FIRST disabled the channel (flags==0), then the
    // catch-up loop advanced CMP exactly once (cnt_ahead now true)
    // with lost_ints 0.
    assert_eq!(e.lost_ints_total, 0);
    assert_eq!(m.t1_cfg & HPET_TN_ENABLE, 0, "channel disabled");
    assert_eq!(e.t1_cmp, armed.wrapping_add(d));
    // No further firing is possible (channel disabled) — the
    // reference boot's single silent IRQ8.

    // A LOST-firing case (counter raced far ahead): the loop
    // iterates until ahead; the excess counts land in
    // lost_ints_total.
    let mut m2 = MockHpet::new(armed.wrapping_add(d).wrapping_add(d));
    m2.t1_cfg = HPET_TN_ENABLE;
    assert_eq!(e.rtc_interrupt(&mut m2), Ok(IRQ_HANDLED));
    assert_eq!(e.t1_cmp, armed.wrapping_add(2 * d).wrapping_add(d));
    assert_eq!(e.lost_ints_total, 1);
}

/// The ioctl-era seam: any enable flag set at handler time is
/// OUT-OF-MODEL (needs the RTC-core dispatch) — Err, never a fake.
#[test]
fn flags_set_is_out_of_model() {
    let mut e = HpetRtcEmul::NEW;
    e.default_delta = 10;
    let mut m = MockHpet::new(0);
    e.flags = RTC_PIE;
    e.pie_limit = 0;
    e.pie_delta = 5;
    assert_eq!(e.rtc_interrupt(&mut m), Err(()));
    // (the reinit still ran first, faithfully: PIE set AND
    // pie_limit==0 selects pie_delta per the C condition
    // `!(flags & PIE) || pie_limit` being false, and the channel
    // stays enabled since flags != 0.)
    assert_eq!(e.t1_cmp, 5, "pie_delta (PIE set, limit 0)");
    assert_eq!(
        m.writes,
        vec![(HPET_T1_CMP, 5u32)],
        "no CFG write: channel kept"
    );
}

#[test]
fn cnt_ahead_wrap() {
    assert!(hpet_cnt_ahead(5, 4));
    assert!(!hpet_cnt_ahead(5, 5));
    assert!(!hpet_cnt_ahead(5, 6));
    // wrap window: cmp just ahead of a near-max counter.
    assert!(hpet_cnt_ahead(0x0000_0005, 0xFFFF_FFFF));
    assert!(!hpet_cnt_ahead(0xFFFF_FFFF, 0x0000_0005));
}
