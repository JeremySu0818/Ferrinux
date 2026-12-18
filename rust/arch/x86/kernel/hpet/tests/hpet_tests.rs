//! Host cells for the F.7c HPET driver: the `hpet_enable` MMIO
//! sequence + outcome pins, the failure legs, the FULL periodic
//! program (both CMP writes), `hpet_clkevt_set_next_event`'s
//! wrap-aware decision, the ACPI table decode and the
//! `hpet_legacy_clockevent_setup` device shape (including the
//! unconditional PERIODIC FORCE leg).
use clockevents::{self, ClockEventDevice};
use x86_hpet::*;

/// QEMU q35 HPET: 3 channels, `ID` number field 2, LEGSUP set,
/// 100 MHz counter (PERIOD = 10_000_000 fs), legacy routing.
const QEMU_ID: u32 = 0x0000_8203;
const QEMU_PERIOD: u32 = 10_000_000;

struct MockHpet {
    id: u32,
    period: u32,
    cfg: u32,
    tn_cfg: [u32; 8],
    counter: u64,
    tsc: u64,
    /// Whether the counter advances while ENABLE is set.
    advancing: bool,
    /// `readl(HPET_CFG)` always returns all-ones (dead-controller
    /// leg).
    cfg_stuck_ones: bool,
    /// Ordered write log `(offset, value)`.
    writes: Vec<(u32, u32)>,
    /// `udelay` log.
    udelays: Vec<u32>,
    /// Counter movement applied after a Tn_CMP write (models the
    /// comparator arming and the counter racing).
    cmp_bump: u64,
    bump_pending: bool,
}

impl MockHpet {
    fn qemu() -> Self {
        Self {
            id: QEMU_ID,
            period: QEMU_PERIOD,
            cfg: HPET_CFG_ENABLE | HPET_CFG_LEGACY, // firmware-era state
            tn_cfg: [HPET_TN_PERIODIC_CAP; 8],
            counter: 0,
            tsc: 0,
            advancing: true,
            cfg_stuck_ones: false,
            writes: Vec::new(),
            udelays: Vec::new(),
            cmp_bump: 0,
            bump_pending: false,
        }
    }
    fn cfg_writes(&self) -> Vec<(u32, u32)> {
        self.writes.iter().copied().filter(|w| w.0 == HPET_CFG).collect()
    }
}

/// `Tn_CFG(n)` offset decode (`0x100 + 0x20n`, asm/hpet.h:20).
fn tn_cfg_idx(o: u32) -> Option<usize> {
    if (0x100..=0x140).contains(&o) && (o - 0x100).is_multiple_of(0x20) {
        Some(((o - 0x100) / 0x20) as usize)
    } else {
        None
    }
}
/// `Tn_CMP(n)` offset decode (`0x108 + 0x20n`, asm/hpet.h:21).
fn tn_cmp_idx(o: u32) -> Option<usize> {
    if (0x108..=0x148).contains(&o) && (o - 0x108).is_multiple_of(0x20) {
        Some(((o - 0x108) / 0x20) as usize)
    } else {
        None
    }
}

impl HpetAccess for MockHpet {
    fn readl(&mut self, offset: u32) -> u32 {
        if offset == HPET_CFG && self.cfg_stuck_ones {
            return 0xFFFF_FFFF;
        }
        if let Some(i) = tn_cfg_idx(offset) {
            return self.tn_cfg[i];
        }
        match offset {
            HPET_ID => self.id,
            HPET_PERIOD => self.period,
            HPET_CFG => self.cfg,
            HPET_COUNTER => {
                if self.bump_pending {
                    self.counter = self.counter.wrapping_add(self.cmp_bump);
                    self.bump_pending = false;
                } else if self.advancing && self.cfg & HPET_CFG_ENABLE != 0 {
                    self.counter = self.counter.wrapping_add(1);
                }
                self.counter as u32
            }
            HPET_STATUS => 0,
            _ => 0,
        }
    }
    fn writel(&mut self, value: u32, offset: u32) {
        self.writes.push((offset, value));
        if let Some(i) = tn_cfg_idx(offset) {
            self.tn_cfg[i] = value;
            return;
        }
        if tn_cmp_idx(offset).is_some() {
            // Tn_CMP write: arm the comparator (the counter
            // movement is modeled on the next read).
            self.bump_pending = true;
            return;
        }
        match offset {
            HPET_CFG => self.cfg = value,
            HPET_COUNTER => self.counter = (self.counter & 0xFFFF_FFFF_0000_0000) | u64::from(value),
            _ => {}
        }
    }
    fn udelay(&mut self, us: u32) {
        self.udelays.push(us);
    }
    fn rdtsc(&mut self) -> u64 {
        self.tsc = self.tsc.wrapping_add(1_000_000);
        self.tsc
    }
}

fn st_periodic_cb(_dev: &mut ClockEventDevice) -> i32 {
    0
}

fn inputs() -> EnableInputs {
    EnableInputs {
        capable: true,
        pc10_damaged: false,
        mapped: true,
    }
}

fn nosink() -> impl FnMut(HpetWarn) {
    |_w| {}
}

/// The golden `hpet_enable` outcome + the MMIO sequence:
/// cfg sanity → global cfg sanitize WRITE (clearing ENABLE|LEGACY)
/// → per-channel sanitize WRITES → counter restart (start write
/// AFTER the sanitizes) → counting.
#[test]
fn hpet_enable_qemu_sequence() {
    let mut h = MockHpet::qemu();
    let r = hpet_enable(&mut h, &inputs(), &mut nosink()).expect("qemu enables");
    assert_eq!(r.freq, 100_000_000, "FSEC/10_000_000fs = 100 MHz");
    assert_eq!(r.id, QEMU_ID);
    assert_eq!(r.nr_channels, 3);
    assert_eq!(r.boot_cfg, HPET_CFG_ENABLE | HPET_CFG_LEGACY);
    assert!(r.legacy, "ID LEGSUP gate");
    assert_eq!(r.channels[0].num, 0);
    assert_eq!(r.channels[0].irq, 0, "Tn_INT_ROUTE field 0 (legacy pin2)");
    assert_eq!(r.channels[0].boot_cfg, HPET_TN_PERIODIC_CAP);

    // Global cfg writes: sanitize (0), stop (0), start (ENABLE).
    assert_eq!(
        h.cfg_writes(),
        vec![
            (HPET_CFG, 0), // sanitize: boot 0b11 minus ENABLE|LEGACY
            (HPET_CFG, 0), // hpet_restart_counter: stop
            (HPET_CFG, HPET_CFG_ENABLE), // start
        ]
    );
    // Channel sanitize writes happened BETWEEN the global sanitize
    // and the counter start (hpet.c:1058-1075 order).
    let first_start = h.writes.iter().position(|w| *w == (HPET_CFG, HPET_CFG_ENABLE)).unwrap();
    let chan_pos: Vec<usize> = h
        .writes
        .iter()
        .enumerate()
        .filter(|(_, w)| tn_cfg_idx(w.0).is_some())
        .map(|(i, _)| i)
        .collect();
    assert_eq!(chan_pos.len(), 3, "one sanitize write per channel");
    let global_pos = h.writes.iter().position(|w| w.0 == HPET_CFG && w.1 == 0).unwrap();
    assert!(chan_pos.iter().all(|p| *p > global_pos && *p < first_start));
    // Counter reset (two 32-bit zero writes) inside the restart.
    assert!(h.writes.contains(&(HPET_COUNTER, 0)));
    assert!(h.writes.contains(&(HPET_COUNTER + 4, 0)));
}

/// Every `hpet_enable` failure leg reports its honest cause (the
/// payload's PIT-fallback decision), never a silent pass.
#[test]
fn hpet_enable_failure_legs() {
    // `!is_hpet_capable()`.
    let mut h = MockHpet::qemu();
    let e = inputs();
    assert_eq!(
        hpet_enable(&mut h, &EnableInputs { capable: false, ..e }, &mut nosink()).err(),
        Some(HpetFail::NotCapable)
    );
    assert_eq!(
        hpet_enable(&mut h, &EnableInputs { pc10_damaged: true, ..e }, &mut nosink()).err(),
        Some(HpetFail::Pc10Damaged)
    );
    assert_eq!(
        hpet_enable(&mut h, &EnableInputs { mapped: false, ..e }, &mut nosink()).err(),
        Some(HpetFail::NoMapping)
    );

    // Dead config register: 1000 all-ones reads → the CfgInvalid
    // warning + no further MMIO.
    let mut h = MockHpet::qemu();
    h.cfg_stuck_ones = true;
    let mut warns = Vec::new();
    assert_eq!(
        hpet_enable(&mut h, &inputs(), &mut |w| warns.push(w)).err(),
        Some(HpetFail::CfgNotWorking)
    );
    assert_eq!(warns, vec![HpetWarn::CfgInvalid]);
    assert!(h.writes.is_empty());

    // Out-of-range period.
    let mut h = MockHpet::qemu();
    h.period = 50_000; // below HPET_MIN_PERIOD (100_000 fs)
    assert_eq!(
        hpet_enable(&mut h, &inputs(), &mut nosink()).err(),
        Some(HpetFail::BadPeriod)
    );

    // CONFIG_HPET_EMULATE_RTC=y gate: fewer than 2 channels.
    let mut h = MockHpet::qemu();
    h.id = 0x0000_8003; // number field 0 → 1 channel
    assert_eq!(
        hpet_enable(&mut h, &inputs(), &mut nosink()).err(),
        Some(HpetFail::TooFewChannels)
    );

    // Counter not counting: the 200000-TSC window expires → the
    // NotCounting warning + failure.
    let mut h = MockHpet::qemu();
    h.advancing = false;
    let mut warns = Vec::new();
    assert_eq!(
        hpet_enable(&mut h, &inputs(), &mut |w| warns.push(w)).err(),
        Some(HpetFail::NotCounting)
    );
    assert_eq!(warns, vec![HpetWarn::NotCounting]);

    // Unknown global config bits survive the sanitize → warning,
    // but the raw bit is still WRITTEN BACK (upstream preserves it).
    let mut h = MockHpet::qemu();
    h.cfg = HPET_CFG_ENABLE | HPET_CFG_LEGACY | 0x8000_0000;
    let mut warns = Vec::new();
    let r = hpet_enable(&mut h, &inputs(), &mut |w| warns.push(w)).expect("still works");
    assert_eq!(warns, vec![HpetWarn::GlobalUnknownBits(0x8000_0000)]);
    assert_eq!(r.boot_cfg, HPET_CFG_ENABLE | HPET_CFG_LEGACY | 0x8000_0000);
    assert!(h.writes.contains(&(HPET_CFG, 0x8000_0000)));

    // Unknown per-channel bits: channel index + residual reported.
    let mut h = MockHpet::qemu();
    h.tn_cfg[1] |= 0x0000_0001; // not a defined Tn_CFG bit
    let mut warns = Vec::new();
    hpet_enable(&mut h, &inputs(), &mut |w| warns.push(w)).expect("warn only");
    assert!(warns.contains(&HpetWarn::ChannelUnknownBits(1, 0x0000_0001)));
}

/// `hpet_clkevt_set_state_periodic` (hpet.c:299-330): the FULL
/// program at the pinned 100 MHz — delta = 1e6 ns × mult/shift →
/// 100_000 cycles — stop, cfg |= ENABLE|PERIODIC|SETVAL|32BIT,
/// FIRST CMP write (`counter + delta`), udelay(1), SECOND CMP write
/// (`delta`, the AMD 81xx period), start.
#[test]
fn periodic_program_both_cmp_writes() {
    let mut h = MockHpet::qemu();
    // Post-sanitize shape: cfg 0, channel cfg retains PERIODIC_CAP;
    // counter at a fixed epoch.
    h.cfg = 0;
    h.counter = 5000;
    h.advancing = false; // freeze for deterministic CMP pins
    let r = clkevt_set_state_periodic(&mut h, 0, 429_496_730, 32);
    assert_eq!(r, 0);

    let delta: u32 = 100_000; // 1 ms @ 100 MHz at the pinned mult/shift
    let cfg_after = h.tn_cfg[0];
    assert_eq!(
        cfg_after
            & (HPET_TN_ENABLE | HPET_TN_PERIODIC | HPET_TN_SETVAL | HPET_TN_32BIT),
        HPET_TN_ENABLE | HPET_TN_PERIODIC | HPET_TN_SETVAL | HPET_TN_32BIT
    );

    // Ordered write sequence.
    let seq: Vec<(u32, u32)> = h.writes.clone();
    assert_eq!(
        seq,
        vec![
            (HPET_CFG, 0),                    // stop counter
            (0x100, cfg_after),               // Tn_CFG0 |= ENABLE|PERIODIC|SETVAL|32BIT
            (0x108, 5000 + delta),            // FIRST CMP: now + delta
            (0x108, delta),                   // SECOND CMP: the period
            (HPET_CFG, HPET_CFG_ENABLE),      // start counter
        ],
        "the AMD-81xx double-CMP contract"
    );
    assert_eq!(h.udelays, vec![1], "udelay(1) between the CMP writes");
}

/// `hpet_clkevt_set_state_oneshot`/`shutdown` config-bit legs.
#[test]
fn oneshot_shutdown_state_writes() {
    let mut h = MockHpet::qemu();
    h.cfg = 0;
    h.tn_cfg[0] = HPET_TN_PERIODIC | HPET_TN_ENABLE;
    assert_eq!(clkevt_set_state_oneshot(&mut h, 0), 0);
    assert_eq!(h.tn_cfg[0], HPET_TN_ENABLE | HPET_TN_32BIT, "PERIODIC cleared, 32BIT set");

    assert_eq!(clkevt_set_state_shutdown(&mut h, 0), 0);
    assert_eq!(h.tn_cfg[0] & HPET_TN_ENABLE, 0, "ENABLE cleared");

    // Legacy resume re-routes via the legacy bit.
    let before = h.cfg;
    assert_eq!(clkevt_legacy_resume(&mut h), 0);
    assert_eq!(h.cfg, before | HPET_CFG_LEGACY);
}

/// `hpet_clkevt_set_next_event` (hpet.c:365-405): the read-back
/// `-ETIME` decision `res = (s32)(cnt - counter_after) <
/// HPET_MIN_CYCLES`.
#[test]
fn set_next_event_etime_legs() {
    let mut h = MockHpet::qemu();
    h.cfg = HPET_CFG_ENABLE;
    h.counter = 1000;
    h.advancing = false;
    // Comparator armed 100002 ticks ago-ish: the deadline already
    // passed by 1 → -ETIME (chipset comparator-delay model).
    h.cmp_bump = 100_002;
    assert_eq!(clkevt_set_next_event(&mut h, 0, 100_001), -ETIME);

    // Healthy arm: the counter barely moved → res = the full delta.
    let mut h = MockHpet::qemu();
    h.cfg = HPET_CFG_ENABLE;
    h.counter = 1000;
    h.advancing = false;
    h.cmp_bump = 1;
    assert_eq!(clkevt_set_next_event(&mut h, 0, 100_001), 0);

    // Wrap-around arithmetic: counter near u32::MAX, the deadline
    // wraps but is still 1000 ticks away → 0 (the `s32` difference
    // survives the wrap).
    let mut h = MockHpet::qemu();
    h.cfg = HPET_CFG_ENABLE;
    h.counter = u32::MAX as u64 - 10;
    h.advancing = false;
    h.cmp_bump = 0;
    assert_eq!(clkevt_set_next_event(&mut h, 0, 1000), 0);
}

/// `struct acpi_table_hpet` decode: id @36, generic address
/// (space_id @40, address @44), sequence @52, minimum_tick @53,
/// flags @55 — the QEMU HPET table shape.
#[test]
fn acpi_hpet_table_decode() {
    let mut t = vec![0u8; 56];
    t[0..4].copy_from_slice(b"HPET");
    t[4..8].copy_from_slice(&56u32.to_le_bytes());
    t[36..40].copy_from_slice(&1u32.to_le_bytes()); // id
    t[40] = 0; // ACPI_ADR_SPACE_MEMORY
    t[44..52].copy_from_slice(&0xFED0_0000u64.to_le_bytes());
    t[52] = 0x42; // sequence
    t[53..55].copy_from_slice(&1u16.to_le_bytes()); // minimum_tick
    t[55] = 1; // flags
    let tbl = AcpiHpetTable::parse(&t).expect("56-byte table parses");
    assert_eq!(tbl.id, 1);
    assert_eq!(tbl.space_id, ACPI_SPACE_MEM);
    assert_eq!(tbl.address, 0xFED0_0000);
    assert_eq!(tbl.sequence, 0x42);
    assert_eq!(tbl.minimum_tick, 1);
    assert_eq!(tbl.flags, 1);

    // A short table is a loud None (the payload sentinels it; never
    // a defaulted success).
    assert!(AcpiHpetTable::parse(&t[..55]).is_none());
    assert!(AcpiHpetTable::parse(&[]).is_none());
}

/// `hpet_legacy_clockevent_register` device shape (hpet.c:430-471)
/// and the unconditional `CLOCK_EVT_FEAT_PERIODIC` FORCE leg: even a
/// channel whose `boot_cfg` does NOT advertise PERIODIC capability
/// gets the periodic callback (the QEMU/failing-hardware note).
#[test]
fn legacy_clockevent_shape_force_leg() {
    let mut evt = ClockEventDevice::new();
    legacy_clockevent_setup(
        &mut evt,
        0,
        0, // irq: the sanitized legacy route 0 (hpet.c:1063 for chan 0)
        0, // boot_cfg WITHOUT HPET_TN_PERIODIC — QEMU's sin
        7, // backend slot
        None,
        None,
        None,
        None,
    );
    assert_eq!(evt.rating, 50, "legacy rating");
    assert_eq!(evt.name, b"hpet");
    assert_eq!(evt.irq, 0);
    assert_eq!(evt.cpumask, clockevents::cpumask_of(0), "starts on the boot cpu");
    assert_eq!(evt.backend_idx, 7);
    assert_ne!(
        evt.features & clockevents::feat::ONESHOT,
        0,
        "hpet_init_clockevent's ONESHOT base"
    );
    assert_ne!(
        evt.features & clockevents::feat::PERIODIC,
        0,
        "the FORCE leg adds PERIODIC despite the boot_cfg"
    );

    // And the plain `hpet_init_clockevent` path keeps the capability
    // honest: no FORCE there.
    let mut evt = ClockEventDevice::new();
    init_clockevent(&mut evt, 50, 0, b"hpet", 0, 0, 1, None, None, None, None);
    assert_eq!(
        evt.features & clockevents::feat::PERIODIC,
        0,
        "init_clockevent alone gates on boot_cfg & HPET_TN_PERIODIC"
    );
    // The capability test is `boot_cfg & HPET_TN_PERIODIC` (the
    // mode bit, hpet.c:417) — QEMU's channel reports neither it nor
    // the CAP, which is exactly why the FORCE leg exists.
    let mut evt = ClockEventDevice::new();
    init_clockevent(
        &mut evt,
        50,
        1,
        b"hpet1",
        0,
        HPET_TN_PERIODIC,
        1,
        Some(st_periodic_cb),
        None,
        None,
        None,
    );
    assert_ne!(
        evt.features & clockevents::feat::PERIODIC,
        0,
        "advertising channel gets the periodic callback"
    );
    assert!(evt.set_state_periodic.is_some());
}

/// The counter control legs (stop/reset/start/restart) and the
/// legacy-int enable.
#[test]
fn counter_and_legacy_control() {
    let mut h = MockHpet::qemu();
    enable_legacy_int(&mut h);
    assert_ne!(h.cfg & HPET_CFG_LEGACY, 0);

    h.cfg = HPET_CFG_ENABLE | HPET_CFG_LEGACY;
    stop_counter(&mut h);
    assert_eq!(h.cfg, HPET_CFG_LEGACY, "ENABLE cleared, LEGACY kept");
    h.counter = 0xDEAD_BEEF;
    reset_counter(&mut h);
    assert_eq!(h.counter & 0xFFFF_FFFF, 0);
    start_counter(&mut h);
    assert_ne!(h.cfg & HPET_CFG_ENABLE, 0);

    // The enable inputs shape gate: the caller's capability inputs
    // decide before ANY MMIO (already covered in failure legs — pin
    // the no-writes condition once more explicitly).
    let mut h = MockHpet::qemu();
    let e = EnableInputs {
        capable: false,
        pc10_damaged: false,
        mapped: false,
    };
    assert_eq!(
        hpet_enable(&mut h, &e, &mut nosink()).err(),
        Some(HpetFail::NotCapable)
    );
    assert!(h.writes.is_empty(), "no MMIO before the capability gates");
}
