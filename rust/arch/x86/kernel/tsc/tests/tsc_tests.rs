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

// ===========================================================================
// F.6d — sched_clock / cyc2ns (tsc.c:44-52, 118-278, 1491-1501).
// ===========================================================================

const GOLDEN_KHZ: u64 = 3_686_233;

/// `mul_u64_u32_shr` (math64.h int128 form) == the generic split-half
/// form from the `#else` branch of the same header, for the boot-era
/// shift range (0..=32).
#[test]
fn mul_u64_u32_shr_matches_split_form() {
    fn split(a: u64, mul: u32, shift: u32) -> u64 {
        let ah = a >> 32;
        let al = a as u32 as u64;
        let mut ret = (al * mul as u64) >> shift;
        if ah != 0 {
            ret = ret.wrapping_add((ah * mul as u64) << (32 - shift));
        }
        ret
    }
    let cases: [(u64, u32); 6] = [
        (0, 1),
        (1, 582_552_093),
        (0x1_0000_0000, 582_552_093),
        (0xffff_ffff_ffff_ffff, 4_294_967_295),
        (7_372_466_000, 582_552_093),
        (3_686_233_000, 1),
    ];
    for (a, mul) in cases {
        for shift in 0..=32u32 {
            assert_eq!(tsc::mul_u64_u32_shr(a, mul, shift), split(a, mul, shift));
        }
    }
}

#[test]
fn initial_jiffies_is_the_u32_truncation_of_minus_300_hz() {
    // (-300 * 1000) as u32 as u64 (jiffies.h:316, 64-bit kernel).
    assert_eq!(tsc::INITIAL_JIFFIES, (0x1_0000_0000u64 - 300_000) as u32 as u64);
    assert_eq!(tsc::INITIAL_JIFFIES, 4_294_667_296);
}

#[test]
fn fallback_pre_tick_is_zero_and_ticks_are_hz_spaced() {
    let sc = tsc::SchedClock::new();
    assert!(!sc.use_tsc());
    // jiffies_64 statically = INITIAL_JIFFIES (timer.c:61): pre-tick 0.
    assert_eq!(
        sc.native_sched_clock(0xdead_beef, tsc::INITIAL_JIFFIES),
        0
    );
    // 5 ticks: (jiffies - INITIAL_JIFFIES) * (1e9 / HZ=1000) = 5e6.
    assert_eq!(
        sc.native_sched_clock(0, tsc::INITIAL_JIFFIES + 5),
        5_000_000
    );
}

#[test]
fn cyc2ns_boot_init_builds_the_golden_era_table() {
    let mut sc = tsc::SchedClock::new();
    // clocks_calc_mult_shift(3686233, 1000000, 0): the sft=32 entry
    // fits (mult 1165...< 2^32), so the tsc.c:169-172 clamp fires.
    let (m32, s32) =
        clocksource::clocks_calc_mult_shift(GOLDEN_KHZ as u32, tsc::NSEC_PER_MSEC, 0);
    assert_eq!(s32, 32);
    let expected = (m32 >> 1, 31u32);
    sc.cyc2ns_init_boot_cpu(GOLDEN_KHZ, 0);
    sc.enable_sched_clock_key();
    let d = sc.cyc2ns_read();
    assert_eq!((d.cyc2ns_mul, d.cyc2ns_shift), expected);
    // tsc_now 0 → offset 0 - 0 = 0: the epoch starts at rdtsc()==0.
    assert_eq!(d.cyc2ns_offset, 0);
}

#[test]
fn sched_clock_epoch_starts_at_enable_and_advances_in_ns() {
    let mut sc = tsc::SchedClock::new();
    let t0: u64 = 0x0000_5ee4_1234_9abc; // an arbitrary boot-time TSC
    sc.cyc2ns_init_boot_cpu(GOLDEN_KHZ, t0);
    sc.enable_sched_clock_key();
    // Exact zero at the enable sample (offset == -mul(t0), wrapping).
    assert_eq!(sc.native_sched_clock(t0, tsc::INITIAL_JIFFIES), 0);
    // One golden-second of TSCs ≈ 3686233*1000 cycles → ~1e9 ns.
    let one_sec_tsc = GOLDEN_KHZ * 1000;
    let ns = sc.native_sched_clock(t0.wrapping_add(one_sec_tsc), tsc::INITIAL_JIFFIES);
    let err = ns.abs_diff(1_000_000_000);
    assert!(err < 1000, "one-second conversion off by {err} ns");
    // Monotonic across 1µs steps (the mult is exact to far below a ns).
    let mut last = 0u64;
    for k in 1..=1000u64 {
        let v = sc.native_sched_clock(t0 + k * GOLDEN_KHZ / 1000, tsc::INITIAL_JIFFIES);
        assert!(v > last, "non-monotonic at {k}");
        last = v;
    }
    // The golden-era first non-zero boot ts (L33's 0.003766 order of
    // magnitude) is representable: 3.766 ms is 13,881,356 TSCs.
    let v = sc.native_sched_clock(t0 + 13_881_356, tsc::INITIAL_JIFFIES);
    assert!(v > 3_760_000 && v < 3_770_000, "3.766ms -> {v} ns");
}

#[test]
fn rescale_is_continuous_at_the_sample_point() {
    // The C continuity property (__set_cyc2ns_scale :155-190): the
    // new table maps tsc_now to exactly the old table's value.
    let mut sc = tsc::SchedClock::new();
    sc.cyc2ns_init_boot_cpu(GOLDEN_KHZ, 1_000_000);
    sc.enable_sched_clock_key();
    let t1: u64 = 9_876_543_210;
    let before = sc.cycles_2_ns(t1);
    sc.set_cyc2ns_scale(2_400_000, t1); // e.g. a PM frequency change
    assert_eq!(sc.cycles_2_ns(t1), before);
    // The NEW rate now applies: +2.4e9 cycles ≈ 1e9 ns under the
    // 2400000 kHz table.
    let after = sc.cycles_2_ns(t1 + 2_400_000_000);
    assert!(after.abs_diff(before + 1_000_000_000) < 1000);
}

#[test]
fn pre_enable_reads_see_the_zero_table() {
    // seqcount_latch_init's zero state: __cyc2ns_read copies zeros,
    // so __cycles_2_ns is 0 for any cycle count — but native_sched_
    // clock must not use it while __use_tsc is off (the golden's
    // L1-L32 all-zero ts are the jiffies fallback, not this path).
    let sc = tsc::SchedClock::new();
    assert_eq!(sc.cyc2ns_read(), tsc::Cyc2nsData::default());
    assert_eq!(sc.cycles_2_ns(0x7fff_ffff_ffff_ffff), 0);
}
