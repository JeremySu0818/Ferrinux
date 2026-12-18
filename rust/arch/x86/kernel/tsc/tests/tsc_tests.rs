// SPDX-License-Identifier: GPL-2.0-only
//! F.6b tsc-crate host tests — the quick PIT calibration protocol
//! over a synthetic PIT/TSC model, the CPUID/MSR frequency-leg
//! gates, the frequency sanity block, the BogoMIPS split (golden
//! L128), the tsc_init decision tables, and the golden L127
//! registration cross-check (framework register_khz at the golden's
//! 3686.233 MHz must reproduce max_cycles 0x6a4510955e7 /
//! max_idle_ns 881590788554 exactly).

use clocksource::framework::{
    ClocksourceRegistry, CsEvent, CsEvents, CLOCK_SOURCE_IS_CONTINUOUS,
    CLOCK_SOURCE_MUST_VERIFY,
};
use tsc::*;

/// A synthetic PIT channel-2 counting at PIT_TICK_RATE against a
/// TSC running at `tsc_hz`; each port access advances the TSC by
/// `cost` ticks (the zero-cost leg keeps the transition granularity
/// far below the MSB window so the C quality gates converge).
struct SimPit {
    tsc_hz: u64,
    cost: u64,
    now: u64,
    load_hi: Option<u64>,
    loaded: Option<u64>,
    load_tsc: u64,
    running: bool,
}

impl SimPit {
    fn new(tsc_hz: u64) -> Self {
        SimPit {
            tsc_hz,
            cost: 1,
            now: 0,
            load_hi: None,
            loaded: None,
            load_tsc: 0,
            running: false,
        }
    }
    fn count(&self) -> u64 {
        if !self.running {
            return 0;
        }
        let ticks =
            (self.now - self.load_tsc) * PIT_TICK_RATE / self.tsc_hz;
        self.loaded.unwrap().saturating_sub(ticks)
    }
}

impl PitAccess for SimPit {
    fn inb(&mut self, port: u16) -> u8 {
        self.now += self.cost;
        match port {
            PIT_GATE_PORT => 0x00,
            // The C reads LSB then MSB and compares the SECOND read
            // — return the MSB for both (harmless for the gate).
            PIT2_PORT => (self.count() >> 8) as u8,
            _ => 0,
        }
    }
    fn outb(&mut self, port: u16, val: u8) {
        self.now += self.cost;
        if port == PIT2_PORT {
            match self.load_hi {
                None => self.load_hi = Some(val as u64),
                Some(hi) => {
                    self.loaded = Some((hi << 8) | val as u64);
                    self.running = true;
                    self.load_tsc = self.now;
                }
            }
        }
    }
    fn tsc(&mut self) -> u64 {
        self.now += self.cost;
        self.now
    }
}

/// The calibration recovers the true frequency through the gates
/// (a 100 MHz TSC: one MSB window = 256 PIT ticks = 214.5 PIT-µs =
/// 21450 TSC ticks — 21450/3 spins, well inside the 50000 bound,
/// with ~1-spin transition granularity).
#[test]
fn quick_pit_recovers_the_true_frequency() {
    let mut sim = SimPit::new(100_000_000);
    match quick_pit_calibrate(&mut sim) {
        QuickPit::Calibrated(khz) => {
            assert!(khz.abs_diff(100_000) <= 200, "khz {khz}");
        }
        QuickPit::Failed => panic!("sim PIT must calibrate"),
    }
}

/// A PIT whose MSB never moves (stuck) with a stuck TSC: the
/// serialization recheck `break`s → Failed (never a bogus khz).
#[test]
fn stuck_pit_fails() {
    struct Stuck;
    impl PitAccess for Stuck {
        fn inb(&mut self, port: u16) -> u8 {
            if port == PIT2_PORT {
                0xff // MSB never leaves 0xff
            } else {
                0x00
            }
        }
        fn outb(&mut self, _p: u16, _v: u8) {}
        fn tsc(&mut self) -> u64 {
            0
        }
    }
    match quick_pit_calibrate(&mut Stuck) {
        QuickPit::Failed => {}
        QuickPit::Calibrated(khz) => {
            panic!("stuck PIT must fail, got khz {khz}")
        }
    }
}

/// A PIT too slow for the 50000-spin bound (2 GHz TSC, cost 1:
/// one MSB window = 458k TSC ticks = 153k spins > 50000) → the
/// `pit_expect_msb` readings pair off as junk and the serialization
/// recheck fails → Failed.
#[test]
fn too_slow_pit_fails() {
    let mut sim = SimPit::new(2_000_000_000);
    match quick_pit_calibrate(&mut sim) {
        QuickPit::Failed => {}
        QuickPit::Calibrated(khz) => {
            panic!("impossible window must fail, got khz {khz}")
        }
    }
}

#[test]
fn max_quick_pit_iterations() {
    // 50 * 1193182 / 1000 / 256 = 233 (:553-554).
    assert_eq!(MAX_QUICK_PIT_ITERATIONS, 233);
}

#[test]
fn cpuid_freq_legs_gates() {
    // Intel + level >= 0x16 → base MHz * 1000.
    assert_eq!(cpu_khz_from_cpuid(true, 0x16, 3700), 3_700_000);
    // AMD (the matrix/golden VM): 0 (the golden PIT proof).
    assert_eq!(cpu_khz_from_cpuid(false, 0x20, 3700), 0);
    // low level: 0.
    assert_eq!(cpu_khz_from_cpuid(true, 0x15, 3700), 0);

    // native_calibrate_tsc: Intel leaf 0x15 ratio: crystal 100 MHz,
    // ratio 81/4 → TSC 2_025_000 kHz.
    assert_eq!(
        native_calibrate_tsc(true, 0x16, 4, 81, 100_000_000, 0, false),
        2_025_000
    );
    // AMD: 0.
    assert_eq!(
        native_calibrate_tsc(false, 0x20, 4, 81, 100_000_000, 0, false),
        0
    );
    // zero numerator/denominator: 0.
    assert_eq!(native_calibrate_tsc(true, 0x16, 0, 0, 0, 0, false), 0);
    // low level: 0.
    assert_eq!(native_calibrate_tsc(true, 0x14, 4, 81, 1e8 as u32, 0, false), 0);
    // Denverton pin: ecx 0 + goldmont-d → crystal 25 MHz.
    assert_eq!(
        native_calibrate_tsc(true, 0x16, 2, 74, 0, 0, true),
        25_000 * 74 / 2
    );
    // SKL fallback: ecx 0, leaf 0x16 = 800 MHz, ratio 4/96.
    assert_eq!(
        native_calibrate_tsc(true, 0x16, 4, 96, 0, 800, false),
        (800 * 1000 * 4 / 96) * 96 / 4
    );

    // The MSR table: the seven Atoms match, the qemu64 AMD does not.
    assert!(tsc_msr_vfm_match(0x00_06_27));
    assert!(tsc_msr_vfm_match(0x00_06_75));
    assert!(!tsc_msr_vfm_match(0x01_0f_6b)); // AMD QEMU Virtual CPU
    assert!(!tsc_msr_vfm_match(0x00_06_0d));
}

#[test]
fn frequency_sanity_block() {
    // PIT-calibrated cpu, no CPUID tsc → tsc := cpu.
    assert_eq!(
        determine_cpu_tsc_frequencies(3_686_233, 0, 0),
        Some((3_686_233, 3_686_233))
    );
    // >10% divergence → cpu := tsc (authoritative).
    assert_eq!(
        determine_cpu_tsc_frequencies(1_000, 2_000, 0),
        Some((2_000, 2_000))
    );
    // ≤10% divergence keeps both (the second-line leg — payload
    // sentinel).
    assert_eq!(
        determine_cpu_tsc_frequencies(3_700_000, 3_686_233, 0),
        Some((3_700_000, 3_686_233))
    );
    // total failure → None (no prints).
    assert_eq!(determine_cpu_tsc_frequencies(0, 0, 0), None);
    // tsc_early_khz override (:1449-1452).
    assert_eq!(
        determine_cpu_tsc_frequencies(1000, 0, 2_500_000),
        Some((2_500_000, 2_500_000))
    );
}

#[test]
fn bogo_and_lpj_golden_leg() {
    // get_loops_per_jiffy(tsc_khz) = tsc_khz*1000/HZ (:1486-1492).
    assert_eq!(get_loops_per_jiffy(3_686_233), 3_686_233);
    // The golden L128 (m4096): lpj 3686233 → "7372.46 BogoMIPS".
    assert_eq!(bogo_split(3_686_233), (7372, 46));
    // The m256 golden: 3686202 → 7372.40.
    assert_eq!(bogo_split(3_686_202), (7372, 40));
    // Round case.
    assert_eq!(bogo_split(1_000_000), (2000, 0));
}

#[test]
fn tsc_init_decision_tables() {
    // unsynchronized_tsc: no TSC → 1; tsc_unstable → 1.
    assert!(unsynchronized_tsc(false, false, 0, false, true, 1));
    assert!(unsynchronized_tsc(true, true, 0, false, true, 1));
    // CONSTANT_TSC → synchronized.
    assert!(!unsynchronized_tsc(
        true, false, FEAT_CONSTANT_TSC, false, false, 8
    ));
    // reliable → 0.
    assert!(!unsynchronized_tsc(true, false, 0, true, false, 8));
    // AMD single package, no constant_tsc → 0 (the golden VM).
    assert!(!unsynchronized_tsc(true, false, 0, false, false, 1));
    // AMD multi-package → 1.
    assert!(unsynchronized_tsc(true, false, 0, false, false, 2));
    // Intel multi-package → 0 (the C's Intel assumption).
    assert!(!unsynchronized_tsc(true, false, 0, false, true, 4));

    // check_system_tsc_reliable: TSC_RELIABLE bit only.
    let r = check_system_tsc_reliable(FEAT_TSC_RELIABLE, 0, 1);
    assert!(r.clocksource_reliable && !r.watchdog_disabled);
    // The constant+nonstop+adjust+packages≤4 QUAD: calls
    // tsc_disable_clocksource_watchdog (flag-clear) but does NOT set
    // tsc_clocksource_reliable (v7.3.9 tsc.c:1244-1247 + :1210-1216).
    let r = check_system_tsc_reliable(
        FEAT_CONSTANT_TSC | FEAT_NONSTOP_TSC,
        FEAT_TSC_ADJUST,
        1,
    );
    assert!(!r.clocksource_reliable && r.watchdog_disabled);
    // The registration-time flag-clear condition (tsc_init :1556 +
    // the quad's direct :1247 call): quad || reliable.
    assert_eq!(
        tsc_early_flags(r.watchdog_disabled || r.clocksource_reliable),
        CLOCK_SOURCE_IS_CONTINUOUS
    );
    // packages > 4 breaks the quad.
    let r = check_system_tsc_reliable(
        FEAT_CONSTANT_TSC | FEAT_NONSTOP_TSC,
        FEAT_TSC_ADJUST,
        8,
    );
    assert!(!r.clocksource_reliable && !r.watchdog_disabled);
    // none → neither (the qemu64 AMD boot).
    let r = check_system_tsc_reliable(0, 0, 1);
    assert!(!r.clocksource_reliable && !r.watchdog_disabled);

    // tsc-early flags: MUST_VERIFY present unless the watchdog was
    // disabled (:1557-1559).
    assert_eq!(
        tsc_early_flags(false),
        CLOCK_SOURCE_IS_CONTINUOUS | CLOCK_SOURCE_MUST_VERIFY
    );
    assert_eq!(tsc_early_flags(true), CLOCK_SOURCE_IS_CONTINUOUS);
}

/// The golden L127 registration: the framework's register_khz leg
/// (scale 1000) at the golden host's 3686.233 MHz reproduces the
/// frozen max_cycles/max_idle_ns EXACTLY (exercising the mask64
/// sec-600 clamp, the maxadj overflow loop and the
/// clocks_calc_max_nsecs OVERFLOW-bound branch for the first time).
#[test]
fn tsc_early_registration_matches_golden_l127() {
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    reg.register(clocksource_tsc_early(false), 1000, 3_686_233, &mut ev);
    let CsEvent::Registration {
        name,
        mask,
        max_cycles,
        max_idle_ns,
    } = ev.iter().next().unwrap()
    else {
        panic!("expected registration")
    };
    assert_eq!(name.as_bytes(), b"tsc-early");
    assert_eq!(*mask, 0xffff_ffff_ffff_ffff);
    assert_eq!(*max_cycles, 0x06a4_5109_55e7, "golden L127 max_cycles");
    assert_eq!(
        *max_idle_ns, 881_590_788_554,
        "golden L127 max_idle_ns"
    );
    // The state: MUST_VERIFY → wd_list; watchdog unset (nothing
    // else registered here); VALID_FOR_HRES NOT set; freq_khz =
    // khz*1000/1000.
    assert_eq!(reg.wd_list_len(), 1);
    assert_eq!(
        reg.slot_flags_of(b"tsc-early") & CLOCK_SOURCE_MUST_VERIFY,
        CLOCK_SOURCE_MUST_VERIFY
    );
    assert_eq!(
        reg.slot_flags_of(b"tsc-early") & CLOCK_SOURCE_IS_CONTINUOUS,
        CLOCK_SOURCE_IS_CONTINUOUS
    );
    let cs = reg.slot_view(b"tsc-early").unwrap();
    assert_eq!(cs.freq_khz, 3_686_233);
    assert!(cs.maxadj > 0);
}

/// The tsc-early identity (tsc.c:1155-1168).
#[test]
fn tsc_early_static_identity() {
    let cs = clocksource_tsc_early(false);
    assert_eq!(cs.rating, 299);
    assert_eq!(cs.mask, 0xffff_ffff_ffff_ffff);
    assert_eq!(cs.vdso_clock_mode, 1);
    assert_eq!(cs.mult, 0); // freq-path-derived (no self-defined)
}
