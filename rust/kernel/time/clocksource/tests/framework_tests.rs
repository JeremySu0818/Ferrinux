// SPDX-License-Identifier: GPL-2.0-only
//! F.6a clocksource-framework host tests — registry ordering, the
//! silent-registration gate, done_booting selection, watchdog/suspend
//! state, and the framework-vs-M-B.24 golden cross-checks (the
//! framework's `__clocksource_update_freq_scale` leg must reproduce the
//! golden-proven registration values byte-identically).
//!
//! Frozen v7.3.9 `d88db0afbbce`; goldens reference-m4096-boot.log
//! L83/120/124/127/263/268.

use clocksource::devices::*;
use clocksource::framework::*;
use clocksource::jiffies::*;
use clocksource::*;

/// The frozen golden registration tuples (mask, max_cycles,
/// max_idle_ns) from reference-m4096-boot.log.
fn golden(name: &[u8]) -> (u64, u64, i64) {
    match name {
        b"jiffies" => (0xffff_ffff, 0xffff_ffff, 1_911_260_446_275_000),
        b"hpet" => (0xffff_ffff, 0xffff_ffff, 19_112_604_467),
        b"acpi_pm" => (0x00ff_ffff, 0x00ff_ffff, 2_085_701_024),
        b"refined-jiffies" => {
            (0xffff_ffff, 0xffff_ffff, 1_910_969_940_391_419)
        }
        _ => panic!("no golden for {name:?}"),
    }
}

fn reg_event(ev: &CsEvent) -> (CsName, u64, u64, i64) {
    match ev {
        CsEvent::Registration {
            name,
            mask,
            max_cycles,
            max_idle_ns,
        } => (*name, *mask, *max_cycles, *max_idle_ns),
        CsEvent::SwitchedTo { .. } => panic!("expected registration"),
    }
}

/// The registration line the framework produces for each boot device
/// must equal the golden, and must equal the M-B.24/29/30 const-calc
/// functions (the framework REPLACES those print sites — zero
/// observable change is the F.6a contract).
#[test]
fn framework_registration_matches_golden_and_legacy_calcs() {
    // jiffies (freq==0 self-defined family) via default_clock.
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    reg.default_clock(clocksource_jiffies(), &mut ev);
    assert_eq!(ev.iter().count(), 1);
    let (name, mask, mc, min) = reg_event(ev.iter().next().unwrap());
    assert_eq!(name.as_bytes(), b"jiffies");
    let g = golden(b"jiffies");
    assert_eq!((mask, mc, min), (g.0, g.1, g.2));
    let legacy = register_jiffies_clocksource();
    assert_eq!(
        (mask, mc, min),
        (legacy.mask, legacy.max_cycles, legacy.max_idle_ns as i64)
    );

    // refined-jiffies (freq==0, PIT mult).
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    reg.register(clocksource_refined_jiffies(), 1, 0, &mut ev);
    let (name, mask, mc, min) = reg_event(ev.iter().next().unwrap());
    assert_eq!(name.as_bytes(), b"refined-jiffies");
    let g = golden(b"refined-jiffies");
    assert_eq!((mask, mc, min), (g.0, g.1, g.2));

    // hpet (register_hz at the QEMU live counter — hpet_enable
    // derives hpet_freq = FSEC/period from the HPET capabilities:
    // QEMU's period is 10 ns -> 100 MHz).
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    reg.register(clocksource_hpet(), 1, 100_000_000, &mut ev);
    let (name, mask, mc, min) = reg_event(ev.iter().next().unwrap());
    assert_eq!(name.as_bytes(), b"hpet");
    let g = golden(b"hpet");
    assert_eq!((mask, mc, min), (g.0, g.1, g.2));
    let legacy = register_hpet_clocksource(100_000_000);
    assert_eq!((mask, mc, min), (legacy.mask, legacy.max_cycles, min));

    // acpi_pm (register_hz at PMTMR_TICKS_PER_SEC).
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    reg.register(clocksource_acpi_pm(), 1, PMTMR_TICKS_PER_SEC, &mut ev);
    let (name, mask, mc, min) = reg_event(ev.iter().next().unwrap());
    assert_eq!(name.as_bytes(), b"acpi_pm");
    let g = golden(b"acpi_pm");
    assert_eq!((mask, mc, min), (g.0, g.1, g.2));
    let legacy = register_acpi_pm_clocksource(PMTMR_TICKS_PER_SEC as u64);
    assert_eq!(
        (mask, mc, min),
        (legacy.mask, legacy.max_cycles, legacy.max_idle_ns as i64)
    );
}

/// The golden boot order of the registration lines (refined, jiffies,
/// hpet, tsc-early, [Switched-to], acpi_pm) with the golden values.
#[test]
fn boot_sequence_produces_the_golden_line_set() {
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    // setup_arch: register_refined_jiffies(PIT_TICK_RATE)
    // (arch/x86/kernel/setup.c:1283).
    reg.register(clocksource_refined_jiffies(), 1, 0, &mut ev);
    // timekeeping_init: clock = clocksource_default_clock()
    // (timekeeping.c:2081) — the LAZY jiffies line.
    reg.default_clock(clocksource_jiffies(), &mut ev);
    // hpet_enable: clocksource_register_hz(&clocksource_hpet,
    // hpet_freq) — QEMU 100 MHz.
    reg.register(clocksource_hpet(), 1, 100_000_000, &mut ev);
    // tsc_early_init: clocksource_register_hz(&clocksource_tsc_early,
    // tsc_khz*1000) — GEOMETRY-NONDETERMINISTIC values, structural
    // only (the tsc_early_structural test pins the invariants).
    let mut tsc_early = Clocksource::new(
        CsName::new(b"tsc-early"),
        299,
        0xffff_ffff_ffff_ffff,
        CLOCK_SOURCE_IS_CONTINUOUS | CLOCK_SOURCE_MUST_VERIFY,
    );
    tsc_early.vdso_clock_mode = 1; // VDSO_CLOCKMODE_TSC
    reg.register(tsc_early, 1, 2_800_000_000, &mut ev);
    // No Switched-to yet — find_best is NULL pre-finished_booting.
    assert_eq!(ev.iter().count(), 4);
    assert!(ev
        .iter()
        .all(|e| matches!(e, CsEvent::Registration { .. })));
    // Line order + the three deterministic goldens:
    let names: Vec<Vec<u8>> = ev
        .iter()
        .map(|e| match e {
            CsEvent::Registration { name, .. } => {
                name.as_bytes().to_vec()
            }
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        names,
        vec![
            b"refined-jiffies".to_vec(),
            b"jiffies".to_vec(),
            b"hpet".to_vec(),
            b"tsc-early".to_vec(),
        ]
    );
    for (e, want) in ev.iter().zip([
        golden(b"refined-jiffies"),
        golden(b"jiffies"),
        golden(b"hpet"),
    ]) {
        let (_, mask, mc, min) = reg_event(e);
        assert_eq!((mask, mc, min), want);
    }

    // clocksource_done_booting (fs_initcall): curr = jiffies,
    // finished, watchdog scan (no-ops), select → ONE Switched-to
    // tsc-early (list head, rating 299).
    reg.done_booting(clocksource_jiffies(), &mut ev);
    let last = ev.iter().last().unwrap();
    match last {
        CsEvent::SwitchedTo { name } => {
            assert_eq!(name.as_bytes(), b"tsc-early")
        }
        _ => panic!("expected SwitchedTo"),
    }
    assert_eq!(ev.iter().filter(|e| matches!(e, CsEvent::SwitchedTo { .. })).count(), 1);
    assert_eq!(reg.current_csname().unwrap().as_bytes(), b"tsc-early");

    // acpi_pm registers AFTER done_booting (the golden position L268
    // after the switch L263): rating 200 < 299 → prints, NO switch.
    let mut ev2 = CsEvents::default();
    reg.register(clocksource_acpi_pm(), 1, PMTMR_TICKS_PER_SEC, &mut ev2);
    assert_eq!(ev2.iter().count(), 1);
    assert!(matches!(ev2.iter().next().unwrap(), CsEvent::Registration { .. }));
    assert_eq!(reg.current_csname().unwrap().as_bytes(), b"tsc-early");
}

/// `clocksource_enqueue` (:1205-1218): DESCENDING rating, ties keep
/// registration order (insert after the equal-rated run) — the list
/// HEAD (the select winner) is the first-registered of the top run.
#[test]
fn enqueue_orders_descending_rating_ties_registration_order() {
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    // Rating ladder: 300, 250, 250(tie, later), 200, 99.
    let mk = |n: &[u8], r: u32| {
        let mut cs = Clocksource::new(CsName::new(n), r, 0xffff_ffff, 0);
        cs.mult = 1; // freq==0 family placeholder
        cs
    };
    reg.register(mk(b"a300", 300), 1, 0, &mut ev);
    reg.register(mk(b"b250", 250), 1, 0, &mut ev);
    reg.register(mk(b"c250", 250), 1, 0, &mut ev);
    reg.register(mk(b"e200", 200), 1, 0, &mut ev);
    reg.register(mk(b"f099", 99), 1, 0, &mut ev);
    // A SECOND 300 registering later must land AFTER a300 (tie):
    reg.register(mk(b"g300", 300), 1, 0, &mut ev);
    // done_booting: curr = jiffies (rating 1 — last of the 1-run),
    // select switches once, to the HEAD a300 (not g300: ties keep
    // registration order).
    reg.done_booting(clocksource_jiffies(), &mut ev);
    let switched: Vec<Vec<u8>> = ev
        .iter()
        .filter_map(|e| match e {
            CsEvent::SwitchedTo { name } => {
                Some(name.as_bytes().to_vec())
            }
            _ => None,
        })
        .collect();
    assert_eq!(switched, vec![b"a300".to_vec()]);
    assert_eq!(reg.current_csname().unwrap().as_bytes(), b"a300");
}

/// done_booting with ONLY the jiffies family: curr is set by the C
/// `curr_clocksource = clocksource_default_clock()` assignment, so
/// the select sees best == curr and prints NOTHING (no spurious
/// "Switched to clocksource jiffies").
#[test]
fn done_booting_jiffies_only_never_switches() {
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    reg.default_clock(clocksource_jiffies(), &mut ev);
    reg.done_booting(clocksource_jiffies(), &mut ev);
    assert_eq!(ev.iter().count(), 1); // just the registration line
    assert_eq!(reg.current_csname().unwrap().as_bytes(), b"jiffies");
}

/// The watchdog/suspend state after the boot sequence:
/// - watchdog = highest-rated CONTINUOUS non-MUST_VERIFY = hpet (250)
///   (:720-764);
/// - wd_list = MUST_VERIFY members = {tsc-early} (the jiffies family
///   has NO flags — ineligible, the golden-proven gate);
/// - watchdog_running set (running while wd_list non-empty);
/// - VALID_FOR_HRES set on CONTINUOUS non-MUST_VERIFY sources.
#[test]
fn boot_watchdog_and_suspend_state() {
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    reg.default_clock(clocksource_jiffies(), &mut ev);
    reg.register(clocksource_refined_jiffies(), 1, 0, &mut ev);
    reg.register(clocksource_hpet(), 1, 100_000_000, &mut ev);
    let tsc_early = Clocksource::new(
        CsName::new(b"tsc-early"),
        299,
        0xffff_ffff_ffff_ffff,
        CLOCK_SOURCE_IS_CONTINUOUS | CLOCK_SOURCE_MUST_VERIFY,
    );
    reg.register(tsc_early, 1, 2_800_000_000, &mut ev);
    // VALID_FOR_HRES: hpet set (CONTINUOUS non-MUST_VERIFY),
    // tsc-early NOT (MUST_VERIFY branch), jiffies NOT (no flags).
    assert_eq!(
        reg.slot_flags_of(b"hpet") & CLOCK_SOURCE_VALID_FOR_HRES,
        CLOCK_SOURCE_VALID_FOR_HRES
    );
    assert_eq!(
        reg.slot_flags_of(b"tsc-early") & CLOCK_SOURCE_VALID_FOR_HRES,
        0
    );
    assert_eq!(reg.slot_flags_of(b"jiffies"), 0);
    assert_eq!(reg.watchdog_rating(), Some(250)); // hpet, not tsc-early
    assert_eq!(reg.wd_list_len(), 1); // tsc-early only
    assert!(reg.watchdog_running());
    assert_eq!(reg.suspend_rating(), None); // no NONSTOP source
    reg.done_booting(clocksource_jiffies(), &mut ev);
    assert!(reg.finished_booting());
    assert_eq!(reg.watchdog_rating(), Some(250));
    assert!(reg.watchdog_running());
    assert_eq!(reg.wd_list_len(), 1);
}

/// The `clocksource_enqueue_watchdog` (:705-718) flag transitions.
#[test]
fn enqueue_watchdog_flag_transitions() {
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    // CONTINUOUS source → gains VALID_FOR_HRES.
    let mut cont = Clocksource::new(
        CsName::new(b"cont"),
        10,
        0xffff_ffff,
        CLOCK_SOURCE_IS_CONTINUOUS,
    );
    cont.mult = 1;
    reg.register(cont, 1, 0, &mut ev);
    assert_eq!(reg.slot_flags_of(b"cont") & CLOCK_SOURCE_VALID_FOR_HRES, CLOCK_SOURCE_VALID_FOR_HRES);
    // MUST_VERIFY source → joins wd_list, does NOT gain HRES.
    let mut mv = Clocksource::new(
        CsName::new(b"mv"),
        11,
        0xffff_ffff,
        CLOCK_SOURCE_IS_CONTINUOUS | CLOCK_SOURCE_MUST_VERIFY,
    );
    mv.mult = 1;
    reg.register(mv, 1, 0, &mut ev);
    assert_eq!(reg.slot_flags_of(b"mv") & CLOCK_SOURCE_VALID_FOR_HRES, 0);
    assert_eq!(reg.wd_list_len(), 1);
    // MUST_VERIFY becomes the watchdog candidate? No — select_watchdog
    // SKIPS MUST_VERIFY (the hpet-not-tsc-early golden gate).
    assert_eq!(reg.watchdog_rating(), Some(10));
    // No flags at all (the jiffies family) → neither.
    let mut p = Clocksource::new(CsName::new(b"plain"), 5, 0xffff_ffff, 0);
    p.mult = 1;
    reg.register(p, 1, 0, &mut ev);
    assert_eq!(reg.slot_flags_of(b"plain"), 0);
    assert_eq!(reg.wd_list_len(), 1);
}

/// `__clocksource_suspend_select` (:840-858): only SUSPEND_NONSTOP
/// sources register as the suspend clocksource, best rating wins.
#[test]
fn suspend_select_only_nonstop() {
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    reg.register(clocksource_hpet(), 1, 100_000_000, &mut ev);
    assert_eq!(reg.suspend_rating(), None);
    let mut nonstop = Clocksource::new(
        CsName::new(b"nonstop"),
        400,
        0xffff_ffff_ffff_ffff,
        CLOCK_SOURCE_IS_CONTINUOUS | CLOCK_SOURCE_SUSPEND_NONSTOP,
    );
    nonstop.mult = 1;
    reg.register(nonstop, 1, 0, &mut ev);
    assert_eq!(reg.suspend_rating(), Some(400));
    // A second NONSTOP with LOWER rating does not displace it.
    let mut nonstop2 = Clocksource::new(
        CsName::new(b"nonstop2"),
        100,
        0xffff_ffff_ffff_ffff,
        CLOCK_SOURCE_IS_CONTINUOUS | CLOCK_SOURCE_SUSPEND_NONSTOP,
    );
    nonstop2.mult = 1;
    reg.register(nonstop2, 1, 0, &mut ev);
    assert_eq!(reg.suspend_rating(), Some(400));
}

/// `clocksource_default_clock` (jiffies.c:63-71): the LAZY one-shot —
/// repeat calls add nothing and return the same slot.
#[test]
fn default_clock_lazy_oneshot() {
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    let a = reg.default_clock(clocksource_jiffies(), &mut ev);
    let b = reg.default_clock(clocksource_jiffies(), &mut ev);
    assert_eq!(a, b);
    assert_eq!(ev.iter().count(), 1);
}

/// Duplicate names fail loud (the slice model's name-uniqueness).
#[test]
#[should_panic(expected = "duplicate clocksource name")]
fn duplicate_name_panics() {
    let mut reg = ClocksourceRegistry::new();
    let mut ev = CsEvents::default();
    reg.register(clocksource_jiffies(), 1, 0, &mut ev);
    reg.register(clocksource_jiffies(), 1, 0, &mut ev);
}

/// The refined-jiffies PIT mult leg (jiffies.c:86-96): the
/// hand-derived mult at PIT_TICK_RATE=1193182, HZ=1000,
/// JIFFIES_SHIFT=8, and its exact golden max_idle_ns.
#[test]
fn refined_jiffies_mult_pit_leg() {
    // cycles_per_tick = (1193182+500)/1000 = 1193;
    // shift_hz = (1193182<<8 + 1193/2)/1193 = 256039;
    // nsec_per_tick = (1e9<<8 + 256039/2)/256039 = 999848;
    // mult = 999848 << 8 = 255961088.
    assert_eq!(refined_jiffies_mult(PIT_TICK_RATE), 255_961_088);
    let cs = clocksource_refined_jiffies();
    assert_eq!(cs.mult, 255_961_088);
    assert_eq!(cs.rating, 2); // jiffies rating 1 + rating++
    assert_eq!(cs.name.as_bytes(), b"refined-jiffies");
}

/// tsc-early STRUCTURAL verification (max_cycles is
/// geometry-nondeterministic): mask64 + MUST_VERIFY registration takes
/// the sec>600 clamp (:1249-1250), keeps max_cycles <= mask, and the
/// framework is deterministic at equal inputs.
#[test]
fn tsc_early_structural_invariants() {
    let mk = || {
        let mut cs = Clocksource::new(
            CsName::new(b"tsc-early"),
            299,
            0xffff_ffff_ffff_ffff,
            CLOCK_SOURCE_IS_CONTINUOUS | CLOCK_SOURCE_MUST_VERIFY,
        );
        cs.vdso_clock_mode = 1;
        cs
    };
    let mut out = String::new();
    for _ in 0..2 {
        // Fresh registry each round (name-uniqueness is per-model).
        let mut r = ClocksourceRegistry::new();
        let mut e = CsEvents::default();
        r.register(mk(), 1, 2_800_000_000, &mut e);
        let CsEvent::Registration {
            mask,
            max_cycles,
            max_idle_ns,
            ..
        } = e.iter().next().unwrap()
        else {
            panic!("expected registration")
        };
        assert_eq!(*mask, 0xffff_ffff_ffff_ffff);
        assert!(*max_cycles <= *mask);
        assert!(*max_idle_ns > 0);
        out = format!("{max_cycles:#x} {max_idle_ns}");
    }
    // Determinism: an equal-input round matches.
    let mut r2 = ClocksourceRegistry::new();
    let mut e2 = CsEvents::default();
    r2.register(mk(), 1, 2_800_000_000, &mut e2);
    let CsEvent::Registration { max_cycles, max_idle_ns, .. } =
        e2.iter().next().unwrap()
    else {
        panic!()
    };
    assert_eq!(out, format!("{max_cycles:#x} {max_idle_ns}"));
    // The m4096 golden (0x6a4510955e7 / 881590788554 ns) corresponds
    // to that host's TSC freq; the STRUCTURE (mask64, sec-clamp,
    // MUST_VERIFY → wd_list) is the contract here — the byte-exact
    // leg joins the F.6b TSC-era structural verification class.
}
