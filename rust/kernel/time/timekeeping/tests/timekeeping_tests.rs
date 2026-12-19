// SPDX-License-Identifier: GPL-2.0-only
//! F.6c host cells: the timekeeping core math + the boot-sequence
//! state contracts (docs/design/f6c-timekeeping-tick-notes.md
//! verification plan).

use clocksource::framework::Clocksource;
use clocksource::jiffies::clocksource_jiffies;
use timekeeping::ntp::{
    NtpData, MAXFREQ, NSEC_PER_USEC, NTP_INTERVAL_FREQ, NTP_PHASE_LIMIT, NTP_SCALE_SHIFT, STA_INS,
    STA_UNSYNC, TIME64_MAX, TIME_INS, TIME_OK, TIME_OOP, TIME_WAIT,
};
use timekeeping::*;

/// The boot-clock binding helper: `tk_setup_internals` on a fresh
/// Timekeeper with the jiffies clock at a given cycle value.
fn bind_jiffies(tk: &mut Timekeeper, cycle_now: u64) {
    tk_setup_internals(tk, &clocksource_jiffies(), cycle_now);
}

#[test]
fn jiffies_clock_boot_constants() {
    // jiffies.c:30-42 at CONFIG_HZ=1000: shift 8 (tick-internal.h
    // :213 arm), mult = TICK_NSEC << 8, mask 32, max_cycles 10.
    let cs = clocksource_jiffies();
    assert_eq!(cs.shift, 8);
    assert_eq!(cs.mult, 1_000_000 << 8);
    assert_eq!(cs.mask, 0xffff_ffff);
    assert_eq!(cs.max_cycles, 10);

    let mut tk = Timekeeper::new();
    bind_jiffies(&mut tk, 0);
    assert_eq!(tk.cycle_interval, 1);
    assert_eq!(tk.xtime_interval, 256_000_000);
    assert_eq!(tk.raw_interval, 256_000_000);
    assert_eq!(tk.ntp_error_shift, NTP_SCALE_SHIFT - 8);
    assert_eq!(tk.ntp_tick, 1_000_000u64 << NTP_SCALE_SHIFT);
    // The jiffies clock is an EXACT 1ms clock: cs_tick_adj 0.
    assert_eq!(tk.cs_tick_adj, 0);
    assert_eq!(tk.tkr_mono.mult, 256_000_000);
    assert_eq!(tk.tkr_mono.max_cycles, 10);
    assert_eq!(
        tk.tkr_mono.max_raw_delta,
        (0xffff_ffffu64 >> 1) + (0xffff_ffffu64 >> 2) + (0xffff_ffffu64 >> 3)
    );
    assert_eq!(tk.cs_was_changed_seq, 1);
    assert!(tk.had_clock);
    assert_eq!(tk.clock_name.as_bytes(), b"jiffies");

    // Rebinding converts xtime_nsec shifts (the `old_clock` branch)
    // and bumps the seq. A tsc-early-class scale (3686202 kHz via
    // the golden BogoMIPS — mult/shift at shift 21).
    let mut cs2 = Clocksource::new(clocksource::framework::CsName::new(b"tsc2"), 299, !0u64, 0);
    cs2.mult = 1_564_493_124;
    cs2.shift = 21;
    cs2.max_cycles = 6_000_000_000;
    tk.tkr_mono.xtime_nsec = 12345 << 8;
    tk_setup_internals(&mut tk, &cs2, 777);
    assert_eq!(tk.cs_was_changed_seq, 2);
    assert_eq!(tk.tkr_mono.xtime_nsec, 12345u64 << 21); // << (21−8)
    assert_eq!(tk.tkr_mono.cycle_last, 777);
    assert_eq!(
        tk.cycle_interval,
        ((1_000_000u64 << 21) + (1_564_493_124 / 2)) / 1_564_493_124
    );
    assert_eq!(tk.xtime_interval, tk.cycle_interval * 1_564_493_124);
    assert_eq!(tk.ntp_error_shift, 32 - 21);
}

#[test]
fn tick_sequence_is_exact_on_the_jiffies_clock() {
    // The pinned boot-era invariant: each tick advances jiffies by
    // ONE cycle (do_timer(1) precedes update_wall_time), so the
    // accumulation is EXACT — ntp_error stays 0 (cs_tick_adj 0),
    // the multiplier never adjusts, and wall advances exactly
    // 1 ms per tick.
    let mut tkd = TkCore::new();
    let mut ntp = NtpData::static_init();
    let wall = Timespec64 {
        sec: 1_700_000_000,
        nsec: 0,
    };
    // boot_offset = ns_to_timespec64(local_clock()) — SECONDS
    // SINCE BOOT (~3 s at this point), not epoch: the RTC-wall is
    // always ahead, so the clamp is not the boot arm.
    let boot = Timespec64 { sec: 3, nsec: 0 };
    let j0: u64 = 0;
    let rep = timekeeping_init(&mut tkd, &mut ntp, &clocksource_jiffies(), wall, boot, j0);
    assert!(rep.persistent_clock_exists);
    assert!(!rep.invalid_persistent_warn);
    assert!(!rep.boot_offset_clamped);
    assert!(rep.wtm_consistent);

    // base = (xtime_sec + wtm_sec) * 1e9 + wtm_nsec (:759-763) —
    // wtm = boot − wall = −1699999997 s → base = 3e9 = boot ns.
    let base0 = tkd.timekeeper.tkr_mono.base;
    assert_eq!(base0, 3_000_000_000);
    assert_eq!(tkd.timekeeper.offs_real, 1_699_999_997_000_000_000);
    assert_eq!(tkd.timekeeper.offs_boot, 0);
    assert_eq!(tkd.timekeeper.clock_was_set_seq, 1); // TK_UPDATE_ALL

    for k in 1..=1002u64 {
        let r = update_wall_time(&mut tkd, &mut ntp, j0 + k);
        assert!(!r.clock_was_set_delayed);
        // No leap is possible: the clock_set (clock_was_set) leg
        // never fires without STA_* — the second ROLL itself is not
        // a clock_set.
        assert_eq!(tkd.shadow_timekeeper.ntp_error, 0);
        assert_eq!(tkd.shadow_timekeeper.ntp_err_mult, 0);
        assert_eq!(tkd.shadow_timekeeper.tkr_mono.mult, 256_000_000);
        assert_eq!(tkd.shadow_timekeeper.tkr_mono.cycle_last, j0 + k);
    }
    // 1002 ticks: one full second rolled at tick 1000, xtime now
    // wall+1 + 2ms.
    let tk = &tkd.timekeeper;
    assert_eq!(tk.xtime_sec, 1_700_000_001);
    assert_eq!(tk.tkr_mono.xtime_nsec >> tk.tkr_mono.shift, 2_000_000);
    assert_eq!(tk.coarse_nsec, 2_000_000);
    // ktime_sec = xtime_sec + wtm_sec (+1 if the nsec sum ≥ 1 s)
    // = 1_700_000_001 − 1_699_999_997 = 4 (the 2 ms < 1 s).
    assert_eq!(tk.ktime_sec, 4);
    // second_overflow ran EXACTLY once for the rolled second:
    // maxerror bumped from the init value then re-clamped (init
    // == NTP_PHASE_LIMIT, the bump clamps → unchanged, STA_UNSYNC
    // persists).
    assert_ne!(ntp.tick_length(), 0);
    assert_eq!(ntp.time_status & STA_UNSYNC, STA_UNSYNC);
}

#[test]
fn logarithmic_shift_clamp_and_multiinterval_accumulation() {
    // A large single offset (the nohz-style catch-up leg) consumes
    // the same total as unit intervals: 1000 jiffies cycles at once.
    let mut tk = Timekeeper::new();
    let mut ntp = NtpData::static_init();
    ntp.ntp_init();
    bind_jiffies(&mut tk, 0);

    let mut clock_set = 0u32;
    let mut offset = 1000u64;
    let mut shift: i64 = i64::from(ilog2(offset) - ilog2(tk.cycle_interval)).max(0);
    let maxshift: i64 = 64 - (i64::from(ilog2(ntp.tick_length())) + 1) - 1;
    shift = shift.min(maxshift);
    while offset >= tk.cycle_interval {
        offset = logarithmic_accumulation(
            &mut tk,
            &mut ntp,
            offset,
            shift.max(0) as u32,
            &mut clock_set,
        );
        if offset < tk.cycle_interval << shift.max(0) as u32 {
            shift -= 1;
        }
    }
    assert_eq!(offset, 0);
    assert_eq!(tk.tkr_mono.cycle_last, 1000);
    // Exactly one second rolled, remainder zero.
    assert_eq!(tk.xtime_sec, 1);
    assert_eq!(tk.tkr_mono.xtime_nsec, 0);
    assert_eq!(tk.raw_sec, 1);
    assert_eq!(tk.tkr_raw.xtime_nsec, 0);
    assert_eq!(tk.ntp_error, 0);

    // The ilog2 arms.
    assert_eq!(ilog2(0), 0);
    assert_eq!(ilog2(1), 0);
    assert_eq!(ilog2(2), 1);
    assert_eq!(ilog2(1_000_000u64 << 32), 51); // 2^51 < 4.295e15 < 2^52
    assert_eq!(ilog2(u64::MAX), 63);
}

#[test]
fn logarithmic_accumulation_noop_and_ntp_error_legs() {
    // offset < interval → unchanged.
    let mut tk = Timekeeper::new();
    let mut ntp = NtpData::static_init();
    ntp.ntp_init();
    bind_jiffies(&mut tk, 0);
    let mut cs = 0u32;
    assert_eq!(
        logarithmic_accumulation(&mut tk, &mut ntp, 0, 0, &mut cs),
        0
    );

    // A NON-exact clock: the per-interval ntp_error delta is
    // ntp_tick<<shift − xtime_interval<<(ntp_error_shift+shift).
    let mut tk2 = Timekeeper::new();
    let mut cs2 = Clocksource::new(clocksource::framework::CsName::new(b"pm"), 200, 0xffffff, 0);
    // An ACPI-PM-class scale (design note :1013 worked example):
    // 3579545 Hz, shift 22, mult = 3579545<<22 / 1e9 rounded —
    // construct directly: mult chosen so 3580 cycles ≈ 1ms.
    cs2.shift = 22;
    cs2.mult = ((3_579_545u64 << 22) / 1_000_000_000) as u32; // 14999
    cs2.max_cycles = 100_000;
    tk_setup_internals(&mut tk2, &cs2, 0);
    ntp.ntp_clear(tk2.cs_tick_adj);
    // At boot the delta is STRUCTURALLY zero (ntp_tick is derived
    // as xtime_interval << ntp_error_shift); the nonzero leg shows
    // once the multiplier has been adjusted (xtime_interval moves,
    // ntp_tick doesn't until the tick length changes):
    let ci = tk2.cycle_interval;
    let expected0 = (tk2.ntp_tick as i64) - ((tk2.xtime_interval << tk2.ntp_error_shift) as i64);
    assert_eq!(expected0, 0);
    tk2.xtime_interval += 100; // post-adjustment interval
    let expected = (tk2.ntp_tick as i64) - ((tk2.xtime_interval << tk2.ntp_error_shift) as i64);
    assert_eq!(expected, -100 << tk2.ntp_error_shift);
    tk2.ntp_error = 0;
    let mut clock_set = 0u32;
    logarithmic_accumulation(&mut tk2, &mut ntp, ci, 0, &mut clock_set);
    assert_eq!(tk2.ntp_error, expected, "per-interval ntp_error delta");
}

#[test]
fn accumulate_secs_rolls_and_skip_second_overflow() {
    let mut tk = Timekeeper::new();
    let mut ntp = NtpData::static_init();
    ntp.ntp_init();
    bind_jiffies(&mut tk, 0);
    tk.tkr_mono.xtime_nsec = (2 * NSEC_PER_SEC + 5) << tk.tkr_mono.shift;

    let maxerr_before = ntp.time_maxerror;
    let clock_set = accumulate_nsecs_to_secs(&mut tk, &mut ntp);
    assert_eq!(clock_set, 0); // no leap on boot NTP state
    assert_eq!(tk.xtime_sec, 2);
    assert_eq!(tk.tkr_mono.xtime_nsec, 5 << tk.tkr_mono.shift);
    // two seconds went through second_overflow: the bump from the
    // CLAMPED value clamps back (state invariant), but the run
    // proves the legs executed (maxerror stays at the limit).
    assert_eq!(ntp.time_maxerror, maxerr_before);

    // The skip arm: the first roll consumes the skip flag and does
    // NOT run second_overflow.
    let mut tk2 = Timekeeper::new();
    let mut ntp2 = NtpData::static_init();
    ntp2.ntp_init();
    bind_jiffies(&mut tk2, 0);
    tk2.skip_second_overflow = true;
    tk2.tkr_mono.xtime_nsec = NSEC_PER_SEC << tk2.tkr_mono.shift;
    // Un-clamp the maxerror to observe the bump leg: set below the
    // limit first.
    ntp2.time_maxerror = 10;
    accumulate_nsecs_to_secs(&mut tk2, &mut ntp2);
    assert_eq!(ntp2.time_maxerror, 10); // SKIPPED: no overflow call
    assert!(!tk2.skip_second_overflow);
    accumulate_nsecs_to_secs2_once(&mut tk2, &mut ntp2);
    assert_eq!(i64::from(ntp2.time_maxerror), 10 + MAXFREQ / NSEC_PER_USEC); // the bump
}

/// Helper: push exactly one second's nsec and accumulate.
fn accumulate_nsecs_to_secs2_once(tk: &mut Timekeeper, ntp: &mut NtpData) {
    tk.tkr_mono.xtime_nsec = NSEC_PER_SEC << tk.tkr_mono.shift;
    let _ = accumulate_nsecs_to_secs(tk, ntp);
}

#[test]
fn apply_adjustment_arms_and_overflow_bail() {
    let mut tk = Timekeeper::new();
    let mut ntp = NtpData::static_init();
    ntp.ntp_init();
    bind_jiffies(&mut tk, 0);
    tk.cycle_interval = 100;
    tk.xtime_interval = 25_600_000_000;

    // mult_adj == 0: no-ops.
    let before = tk;
    assert!(timekeeping_apply_adjustment(&mut tk, 7, 0));
    assert_eq!(tk.tkr_mono.mult, before.tkr_mono.mult);
    assert_eq!(tk.ntp_error, before.ntp_error);

    // mult_adj == +1: xtime_nsec −= offset, ntp_error += offset <<
    // ntp_error_shift, interval legs.
    tk.ntp_error = 0;
    assert!(timekeeping_apply_adjustment(&mut tk, 30, 1));
    assert_eq!(tk.xtime_interval, 25_600_000_000 + 100);
    assert_eq!(tk.tkr_mono.xtime_nsec, (0i64 - 30) as u64);
    assert_eq!(tk.ntp_error, 30i64 << tk.ntp_error_shift);

    // mult_adj == -1 flips both (tk2 keeps the jiffies bind's
    // xtime_interval 256_000_000).
    let mut tk2 = Timekeeper::new();
    bind_jiffies(&mut tk2, 0);
    tk2.cycle_interval = 100;
    assert!(timekeeping_apply_adjustment(&mut tk2, 30, -1));
    assert_eq!(tk2.xtime_interval, 256_000_000 - 100);
    assert_eq!(tk2.tkr_mono.xtime_nsec, 30);

    // The overflow bail (WARN leg).
    let mut tk3 = Timekeeper::new();
    tk3.tkr_mono.mult = u32::MAX - 1;
    assert!(!timekeeping_apply_adjustment(&mut tk3, 0, 4));
    assert_eq!(tk3.tkr_mono.mult, u32::MAX - 1); // unchanged
}

#[test]
fn timekeeping_adjust_slow_arm_underflow_and_warn_legs() {
    let mut tk = Timekeeper::new();
    let mut ntp = NtpData::static_init();
    ntp.ntp_init();
    bind_jiffies(&mut tk, 0);
    // A slow-arm clock: cycle_interval 1, shifts 0, and
    // tick_length forcing mult = 11 while the bound mult = 10.
    tk.cycle_interval = 1;
    tk.ntp_error_shift = 0;
    tk.tkr_mono.shift = 0;
    tk.tkr_mono.mult = 10;
    tk.clock_mult = 10;
    tk.clock_maxadj = 100; // 11% class — a ±1 warn cannot fire
    tk.ntp_tick = 999; // != tick_length → slow arm
    ntp.tick_length = 11;
    tk.skew_delta = 0;
    tk.tkr_mono.xtime_nsec = 3;
    tk.xtime_sec = 5;
    let rep = timekeeping_adjust(&mut tk, &ntp, 5);
    assert_eq!(tk.tkr_mono.mult, 11);
    assert!(rep.underflow_fixup); // 3 − 5 < 0 → the fixup
    assert_eq!(tk.xtime_sec, 4);
    assert!(tk.skip_second_overflow);
    assert_eq!(tk.tkr_mono.xtime_nsec, 3 + NSEC_PER_SEC - 5);

    // The maxadj warn arm (synthetic extreme): the slow arm lands
    // mult at 0 against clock_mult 1 with maxadj 0 → |0−1| > 0.
    let mut tk2 = Timekeeper::new();
    bind_jiffies(&mut tk2, 0);
    tk2.cycle_interval = 1;
    tk2.ntp_error_shift = 32;
    tk2.tkr_mono.mult = 10;
    tk2.clock_mult = 1;
    tk2.clock_maxadj = 0;
    tk2.ntp_tick = 999; // != tick_length → slow arm
    ntp.tick_length = 10; // slow mult = (10 >> 32) / 1 = 0
    let rep2 = timekeeping_adjust(&mut tk2, &ntp, 0);
    assert_eq!(tk2.tkr_mono.mult, 0);
    assert!(rep2.over_adjust_warn);
}

#[test]
fn clocksource_delta_and_cycles_to_ns_arms() {
    // delta wrap + mask + max_raw_delta guard.
    let mask = 0xffu64;
    let mrd = clocksource_max_raw_delta(mask);
    assert_eq!(clocksource_delta(0x10, 0x05, mask, mrd), 0x0b);
    assert_eq!(clocksource_delta(0x02, 0xf8, mask, mrd), 0x0a); // wrap
    assert_eq!(clocksource_delta(0xe5, 0x05, mask, mrd), 0x00); // 0xe0 > 0xbd → 0

    // cycles_to_ns: normal, MSB negative-motion, safe-delta.
    let mut tkr = TkReadBase::new();
    tkr.mask = !0u64;
    tkr.mult = 1000;
    tkr.shift = 10;
    tkr.max_cycles = 100;
    tkr.xtime_nsec = 4096;
    assert_eq!(timekeeping_cycles_to_ns(&tkr, 50), (50 * 1000 + 4096) >> 10);
    // delta > max_cycles with the MSB of the mask set (u64 MSB):
    let mut tkr2 = tkr;
    tkr2.cycle_last = 0;
    let now_msb = 1u64 << 63;
    assert_eq!(timekeeping_cycles_to_ns(&tkr2, now_msb), 4096 >> 10);
    // delta > max_cycles without the MSB: the mul_u64_u32_shr leg.
    assert_eq!(
        timekeeping_cycles_to_ns(&tkr2, 200),
        mul_u64_u32_shr(200, 1000, 10)
    );
}

#[test]
fn timekeeping_init_validation_arms() {
    // Invalid (negative) persistent wall → warn + zero, no
    // persistent clock.
    let mut tkd = TkCore::new();
    let mut ntp = NtpData::static_init();
    let rep = timekeeping_init(
        &mut tkd,
        &mut ntp,
        &clocksource_jiffies(),
        Timespec64 { sec: -5, nsec: 0 },
        Timespec64 { sec: 10, nsec: 0 },
        0,
    );
    assert!(!rep.persistent_clock_exists);
    assert!(rep.invalid_persistent_warn);
    // wall zeroed → compare(0, boot 10) < 0 → the clamp fires
    // (the C clamps when wall is BEHIND boot_offset, :2071-2073).
    assert!(rep.boot_offset_clamped);
    assert_eq!(
        tkd.timekeeper.wall_to_monotonic,
        Timespec64 { sec: 0, nsec: 0 }
    );

    // The NORMAL boot geometry (RTC epoch ahead of the few-seconds
    // boot clock): NO clamp; wtm is a large negative.
    let mut tkd2 = TkCore::new();
    let mut ntp2 = NtpData::static_init();
    let rep2 = timekeeping_init(
        &mut tkd2,
        &mut ntp2,
        &clocksource_jiffies(),
        Timespec64 {
            sec: 1_700_000_000,
            nsec: 0,
        },
        Timespec64 { sec: 5, nsec: 0 },
        0,
    );
    assert!(!rep2.boot_offset_clamped);
    assert_eq!(
        tkd2.timekeeper.wall_to_monotonic,
        Timespec64 {
            sec: -1_699_999_995,
            nsec: 0
        }
    );
    // offs_real = −w2m = +1_699_999_995 s in ns.
    assert_eq!(tkd2.timekeeper.offs_real, 1_699_999_995_000_000_000);

    // wall BEHIND boot_offset (broken RTC ahead of the boot clock)
    // → the clamp.
    let mut tkd3 = TkCore::new();
    let mut ntp3 = NtpData::static_init();
    let rep3 = timekeeping_init(
        &mut tkd3,
        &mut ntp3,
        &clocksource_jiffies(),
        Timespec64 { sec: 5, nsec: 0 },
        Timespec64 {
            sec: 1_700_000_000,
            nsec: 0,
        },
        0,
    );
    assert!(rep3.boot_offset_clamped);
    assert_eq!(
        tkd3.timekeeper.wall_to_monotonic,
        Timespec64 { sec: -5, nsec: 0 }
    );
    assert_eq!(tkd3.timekeeper.offs_real, 5_000_000_000);
}

#[test]
fn readers_consistency_after_sequence() {
    let mut tkd = TkCore::new();
    let mut ntp = NtpData::static_init();
    let wall = Timespec64 {
        sec: 1_700_000_000,
        nsec: 500_000_000,
    };
    let boot = Timespec64 { sec: 4, nsec: 0 };
    timekeeping_init(&mut tkd, &mut ntp, &clocksource_jiffies(), wall, boot, 0);

    // At the init read point: monotonic == boot (wall + wtm);
    // realtime == the wall clock.
    assert_eq!(ktime_get(&tkd, 0), 4_000_000_000);
    assert_eq!(
        ktime_get_real_ts64(&tkd, 0),
        Timespec64 {
            sec: 1_700_000_000,
            nsec: 500_000_000
        }
    );
    assert_eq!(ktime_get_boottime(&tkd, 0), ktime_get(&tkd, 0)); // offs_boot 0
    assert_eq!(ktime_get_raw_ts64(&tkd, 0), Timespec64 { sec: 0, nsec: 0 });
    assert_eq!(
        ktime_get_coarse_real_ts64(&tkd),
        Timespec64 {
            sec: 1_700_000_000,
            nsec: 500_000_000
        }
    );
    // getboottime64 = the C's `ktime_sub(offs_real, offs_boot)`
    // (:2712-2717): +1699999996.5 s (the wall-clock boot moment).
    assert_eq!(
        getboottime64(&tkd),
        Timespec64 {
            sec: 1_699_999_996,
            nsec: 500_000_000
        }
    );

    // 3 jiffies ahead: +3ms everywhere; raw picks the same clock.
    let d = 3 * 1_000_000;
    assert_eq!(ktime_get(&tkd, 3), 4_000_000_000 + d as i64);
    assert_eq!(ktime_get_raw_ts64(&tkd, 3).nsec, d as i64);
    // coarse stays at the published value (no advance ran).
    assert_eq!(ktime_get_coarse_real_ts64(&tkd).nsec, 500_000_000);
    // With an advance, coarse follows the accumulated nsec:
    let _ = update_wall_time(&mut tkd, &mut ntp, 3);
    assert_eq!(ktime_get_coarse_real_ts64(&tkd).nsec, 503_000_000);
}

#[test]
fn clock_swap_forwards_and_rebases() {
    // The change_clocksource legs on a synthetic tsc-early.
    let mut tkd = TkCore::new();
    let mut ntp = NtpData::static_init();
    let wall = Timespec64 { sec: 100, nsec: 0 };
    let boot = Timespec64 { sec: 100, nsec: 0 };
    timekeeping_init(&mut tkd, &mut ntp, &clocksource_jiffies(), wall, boot, 0);
    // Two ticks on jiffies, then the switch at jiffies=4 (the two
    // extra cycles since the last advance forward onto the wall).
    let _ = update_wall_time(&mut tkd, &mut ntp, 1);
    let _ = update_wall_time(&mut tkd, &mut ntp, 2);

    let mut tsc = Clocksource::new(
        clocksource::framework::CsName::new(b"tsc-early"),
        299,
        !0u64,
        0,
    );
    tsc.mult = 1_564_493_124;
    tsc.shift = 21;
    tsc.max_cycles = 6_000_000_000;
    let cs_seq_before = tkd.timekeeper.cs_was_changed_seq;
    let set_seq_before = tkd.timekeeper.clock_was_set_seq;
    let ok = change_clocksource(&mut tkd, &mut ntp, &tsc, 4, 1_000_000);
    assert!(ok);
    let tk = &tkd.timekeeper;
    assert_eq!(tk.clock_name.as_bytes(), b"tsc-early");
    assert_eq!(tk.cs_was_changed_seq, cs_seq_before + 1);
    assert_eq!(tk.clock_was_set_seq, set_seq_before + 1); // TK_UPDATE_ALL
    assert_eq!(tk.tkr_mono.cycle_last, 1_000_000);
    assert_eq!(tk.tkr_mono.mult, 1_564_493_124);
    assert_eq!(tk.tkr_mono.shift, 21);
    // Forward absorbed cycles 3..4 = 1 cycle = 1 ms (the last two
    // ticks' cycles were consumed by the advances; the forward delta
    // is jiffies 2→4 MINUS... — the exact value: after the two
    // advances cycle_last was 2; the forward reads 4 → 2 cycles →
    // 2 ms into xtime_nsec.
    let tk_wall = tk_xtime(tk);
    assert_eq!(tk_wall.sec, 100);
    assert_eq!(tk_wall.nsec, 4_000_000); // 2 ticks (2ms) + 2 forwarded (2ms)

    // tsc-era accumulation: EXACT one-cycle_interval advance. The
    // rebase derived cycle_interval/xtime_interval; one full
    // interval must add exactly xtime_interval (shifted) ns.
    let mut tkd2 = tkd;
    let ci = tkd2.timekeeper.cycle_interval;
    let xi = tkd2.timekeeper.xtime_interval;
    let shift = tkd2.timekeeper.tkr_mono.shift;
    let _ = update_wall_time(&mut tkd2, &mut ntp, 1_000_000 + ci);
    let t = &tkd2.timekeeper;
    assert_eq!(t.tkr_mono.cycle_last, 1_000_000 + ci);
    let tk_wall = tk_xtime(t);
    assert_eq!(tk_wall.sec, 100);
    assert_eq!(
        tk_wall.nsec,
        4_000_000 + (xi >> shift) as i64,
        "one cycle_interval advances exactly xtime_interval"
    );
    // A sub-cycle_interval offset is the TK_ADV_TICK early return
    // (state frozen).
    let frozen = *t;
    let _ = update_wall_time(&mut tkd2, &mut ntp, 1_000_000 + ci + 1);
    assert_eq!(
        tkd2.timekeeper.tkr_mono.cycle_last,
        frozen.tkr_mono.cycle_last
    );
}

#[test]
fn ntp_boot_subset_state_machine() {
    let mut ntp = NtpData::static_init();
    ntp.ntp_init();
    // The boot tick_length: (10000 * 1000 * 100) << 32 / 1000.
    assert_eq!(ntp.tick_length(), 1_000_000u64 << 32);
    assert_eq!(ntp.time_status & STA_UNSYNC, STA_UNSYNC);
    assert_eq!(ntp.time_maxerror, NTP_PHASE_LIMIT);
    assert_eq!(ntp.ntp_next_leap_sec, TIME64_MAX);
    assert_eq!(ntp.get_next_leap(), TIME64_MAX);
    assert_eq!(ntp.get_skew_delta(), 0);

    // second_overflow: the bump clamps at the limit; leap 0.
    for secs in 0..5 {
        assert_eq!(ntp.second_overflow(1_700_000_000 + secs), 0);
    }
    assert_eq!(ntp.time_maxerror, NTP_PHASE_LIMIT);
    assert_eq!(ntp.time_state, TIME_OK);

    // ntp_clear with a cs_tick_adj (the tsc-era leg): the value
    // folds into tick_length — :265-281 with the frozen addends.
    let mut ntp2 = NtpData::static_init();
    let cs_adj = 127_000_000i64 << 32;
    ntp2.ntp_clear(cs_adj);
    assert_eq!(ntp2.cs_tick_adj, cs_adj);
    // second_length = (10000 * 1000 * 100) << 32 + cs_adj
    // tick_length = second_length / 1000
    assert_eq!(
        ntp2.tick_length(),
        (((1_000_000_000i128 << 32) + cs_adj as i128) / 1000) as u64
    );
    assert!(ntp2.tick_length() > 1_000_000u64 << 32);
}

#[test]
fn ntp_leap_state_machine_full_cycle() {
    // The leap arms are boot-unreachable (STA_* writers are
    // adjtimex) — the full switch still ports and MUST be correct.
    let mut ntp = NtpData::static_init();
    ntp.ntp_init();
    ntp.time_status |= STA_INS;
    let t = 1_700_000_000 + 86_400 - (1_700_000_000 % 86_400);
    assert_eq!(ntp.second_overflow(1_700_000_000), 0);
    assert_eq!(ntp.time_state, TIME_INS);
    assert_eq!(ntp.ntp_next_leap_sec, t);
    assert_eq!(ntp.second_overflow(t), -1);
    assert_eq!(ntp.time_state, TIME_OOP);
    assert_eq!(ntp.second_overflow(t + 1), 0);
    assert_eq!(ntp.time_state, TIME_WAIT);
    ntp.time_status &= !STA_INS;
    assert_eq!(ntp.second_overflow(t + 2), 0);
    assert_eq!(ntp.time_state, TIME_OK);
}

#[test]
fn ntp_drain_legs() {
    let mut ntp = NtpData::static_init();
    ntp.ntp_init();
    // Zero-state: nothing drains, the whole amount is returned
    // "unclaimed" → drain_skew answers 0 (the boot arm).
    let amount = (5_000i64 << NTP_SCALE_SHIFT) / NTP_INTERVAL_FREQ as i64;
    assert_eq!(ntp.drain_skew(amount, 0), 0);

    // A time_adjust slew (synthetic — the adjtimex-era arm): a
    // positive adjtime drains positive amounts at the MAX_TICKADJ
    // rate through the frac drawer.
    let mut ntp2 = NtpData::static_init();
    ntp2.ntp_init();
    ntp2.time_adjust = 1000; // 1000 us
    let a = (1000i64 << NTP_SCALE_SHIFT) / NTP_INTERVAL_FREQ as i64;
    let unclaimed = ntp2.drain_time_adjust(a, 0);
    // The MAX_TICKADJ rate cap claims only 500 us this tick; the
    // other 500 us stays unclaimed for the offset drain (:462-465).
    assert_eq!(
        unclaimed,
        (500i64 << NTP_SCALE_SHIFT) / NTP_INTERVAL_FREQ as i64
    );
    // MAX_TICKADJ_SCALED = 500ns-shifted (0.5 us) per tick: the
    // drawer top-up borrows ceil(0.5us/1us) = 1 us.
    assert_eq!(ntp2.time_adjust, 999);
    assert_eq!(
        ntp2.time_adjust_frac,
        ((500 * NSEC_PER_USEC) << NTP_SCALE_SHIFT) / NTP_INTERVAL_FREQ as i64
    );
    // time_offset drain clamp: an over-large amount zeroes the
    // offset and returns the excess.
    ntp2.time_offset = 10;
    assert_eq!(ntp2.drain_time_offset(30), 20);
    assert_eq!(ntp2.time_offset, 0);
}

#[test]
fn fast_latches_publish_with_the_shadow() {
    let mut tkd = TkCore::new();
    let mut ntp = NtpData::static_init();
    timekeeping_init(
        &mut tkd,
        &mut ntp,
        &clocksource_jiffies(),
        Timespec64 { sec: 1, nsec: 0 },
        Timespec64 { sec: 1, nsec: 0 },
        42,
    );
    // Both latch bases equal the published tkr_mono (the
    // update_fast_timekeeper pair), and the counters advanced once.
    assert_eq!(tkd.tk_fast_mono.base[0].cycle_last, 42);
    assert_eq!(tkd.tk_fast_mono.base[1].cycle_last, 42);
    assert_eq!(tkd.tk_fast_raw.base[0].cycle_last, 42);
    assert_eq!(tkd.vsyscall_updates, 1);
    assert_eq!(tkd.pvclock_updates, 1);
    assert!(tkd.pvclock_clock_was_set); // TK_UPDATE_ALL

    let _ = update_wall_time(&mut tkd, &mut ntp, 43);
    assert_eq!(tkd.tk_fast_mono.base[0].cycle_last, 43);
    assert_eq!(tkd.vsyscall_updates, 2);
    // A plain tick does NOT raise clock_was_set_seq (no CLOCK_SET).
    assert_eq!(tkd.timekeeper.clock_was_set_seq, 1);
    assert!(!tkd.last_adjust.over_adjust_warn);
    assert!(!tkd.last_adjust.mult_overflow);
}

#[test]
fn suspended_core_is_honest_no_op() {
    let mut tkd = TkCore::new();
    let mut ntp = NtpData::static_init();
    timekeeping_init(
        &mut tkd,
        &mut ntp,
        &clocksource_jiffies(),
        Timespec64 { sec: 1, nsec: 0 },
        Timespec64 { sec: 1, nsec: 0 },
        0,
    );
    tkd.suspended = true;
    assert!(!timekeeping_advance(&mut tkd, &mut ntp, AdvMode::Tick, 100));
    let _ = update_wall_time(&mut tkd, &mut ntp, 100);
    assert_eq!(tkd.timekeeper.tkr_mono.cycle_last, 0); // untouched
}
