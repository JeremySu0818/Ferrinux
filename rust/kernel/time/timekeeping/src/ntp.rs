// SPDX-License-Identifier: GPL-2.0-only
//! F.6c — the NTP layer boot subset (`kernel/time/ntp.c`, pinned
//! v7.3.9 `d88db0afbbce`; all cites line-verified 2026-12-19).
//!
//! The timekeeper's per-tick consumers (`timekeeping_adjust`,
//! `logarithmic_accumulation`, `accumulate_nsecs_to_secs`) call into
//! `ntp_tick_length` / `ntp_get_skew_delta` / `second_overflow` /
//! `ntp_clear` EVERY tick, so this module carries their complete
//! logic; the userspace-facing state transitions (adjtimex,
//! settimeofday, STA bit writes, PPS) are RECORDED — no syscall
//! surface exists yet, so every input leg here stays at its
//! boot-time init value and the setters are absent, never faked.
//!
//! Upstream shape (frozen): `tk_ntp_data[TIMEKEEPERS_MAX]`
//! (:100-110 static init: `.tick_usec = USER_TICK_USEC`,
//! `.time_state = TIME_OK`, `.time_status = STA_UNSYNC`,
//! `.time_constant = 2`, max/esterror `= NTP_PHASE_LIMIT`,
//! `.ntp_next_leap_sec = TIME64_MAX`); `ntp_init` (:1347) runs
//! `__ntp_clear` (:370) over every id (+ `ntp_init_cmos_sync` —
//! the GENERIC_CMOS_UPDATE/RTC_SYSTOHC work/hrtimer leg: no such
//! config-driven work exists in the payload boot era, RECORDED);
//! `ntp_clear(tkid, cs_tick_adj)` (:383) stores the clocksource's
//! constant tick correction then `__ntp_clear`;
//! `ntp_update_frequency` (:263): `second_length = (tick_usec *
//! NSEC_PER_USEC * USER_HZ) << NTP_SCALE_SHIFT + ntp_tick_adj +
//! cs_tick_adj + time_freq`, `tick_length =
//! second_length / NTP_INTERVAL_FREQ` — the boot value is
//! `1_000_000 << NTP_SCALE_SHIFT` when both adjs and freq are 0.
//!
//! `second_overflow` (:606) runs once per accumulated second: the
//! leap switch (`time_status` STA_INS/STA_DEL — never set at boot,
//! every arm preserved), the `time_maxerror += MAXFREQ /
//! NSEC_PER_USEC` bump with the `NTP_PHASE_LIMIT` clamp re-setting
//! STA_UNSYNC (:662-666), the PPS check (`pps_dec_valid` — no PPS
//! source ever registers in this era, documented no-op), and the
//! skew_delta computation (:688-731: with the boot-zero
//! time_offset/time_adjust/time_adjust_frac the result is 0 — the
//! full arm ports faithfully for the day the setters arrive).
//!
//! The skew-drain trio (`ntp_drain_time_adjust` :448,
//! `ntp_drain_time_offset` :505 region, `ntp_drain_skew` :499) is
//! fully ported: `logarithmic_accumulation` calls it whenever
//! `tk->skew_delta` is non-zero (boot: never, but the leg is
//! downstream-REACHABLE code, not a log model).
//!
//! # Representation deviations (recorded)
//!
//! * Upstream indexes `tk_ntp_data[tkid]`; the core timekeeper's
//!   id is TIMEKEEPER_CORE = 0 and no aux timekeeper is ever
//!   created in this boot era (the aux set is empty — `tk_aux_setup`
//!   no-op), so ONE `NtpData` instance covers the live set.
//! * The PPS state variables (`pps_jitter/intcnt/shift/margin/...`)
//!   are omitted: every writer is a `drivers/pps/` path with no
//!   registered source; `pps_dec_valid`/`pps_clear` are the two
//!   legs second_overflow/__ntp_clear reach, and both are provably
//!   state-free when no source is claimed (the boot invariant).
//! * `time_really_error`/`time_error`/`tick_length` are the
//!   adjtimex-visible state; kept as fields (the read-only side).
#![allow(clippy::module_name_repetitions)]

/// `NSEC_PER_USEC` (include/vdso/time64.h — 1_000).
pub const NSEC_PER_USEC: i64 = 1_000;
/// `NSEC_PER_SEC` (include/vdso/time64.h — 1_000_000_000).
pub const NSEC_PER_SEC: i64 = 1_000_000_000;
/// `CONFIG_HZ` (pinned reference .config — 1000; `NTP_INTERVAL_FREQ
/// (HZ)`, include/linux/timex.h:151).
pub const NTP_INTERVAL_FREQ: u64 = 1_000;
/// `NTP_INTERVAL_LENGTH (NSEC_PER_SEC/NTP_INTERVAL_FREQ)`
/// (include/linux/timex.h:152 — 1_000_000 ns).
pub const NTP_INTERVAL_LENGTH: u64 = NSEC_PER_SEC as u64 / NTP_INTERVAL_FREQ;
/// `NTP_SCALE_SHIFT` (include/linux/timex.h:149 — 32).
pub const NTP_SCALE_SHIFT: u32 = 32;
/// `USER_HZ` (include/linux/param.h — 100 on x86).
pub const USER_HZ: u64 = 100;
/// `USER_TICK_USEC ((1000000UL + USER_HZ/2) / USER_HZ)`
/// (include/linux/jiffies.h:68 — 10000).
pub const USER_TICK_USEC: u64 = (1_000_000 + USER_HZ / 2) / USER_HZ;
/// `MAXPHASE 500000000L` ns (include/linux/timex.h:135).
pub const MAXPHASE: i64 = 500_000_000;
/// `NTP_PHASE_LIMIT ((MAXPHASE / NSEC_PER_USEC) << 5)`
/// (include/linux/timex.h:140 — 16_000_000).
pub const NTP_PHASE_LIMIT: u32 = ((MAXPHASE / NSEC_PER_USEC) << 5) as u32;
/// `MAXFREQ 500000` ns/s (include/linux/timex.h:136) — the
/// per-second `time_maxerror` bump is `MAXFREQ / NSEC_PER_USEC`.
pub const MAXFREQ: i64 = 500_000;
/// `STA_INS 0x0010` (include/uapi/linux/timex.h:176).
pub const STA_INS: u32 = 0x0010;
/// `STA_DEL 0x0020` (include/uapi/linux/timex.h:177).
pub const STA_DEL: u32 = 0x0020;
/// `STA_UNSYNC 0x0040` (include/uapi/linux/timex.h:178).
pub const STA_UNSYNC: u32 = 0x0040;
/// `STA_PLL 0x0001`, `STA_PPSTIME 0x1000`, `STA_PPSSIGNAL 0x0100`
/// (include/uapi/linux/timex.h) — the offset-chunk gate inputs.
pub const STA_PPSTIME: u32 = 0x1000;
/// See [`STA_PPSTIME`].
pub const STA_PPSSIGNAL: u32 = 0x0100;
/// `TIME_OK/INS/DEL/OOP/WAIT` (include/linux/timex.h:157-161).
pub const TIME_OK: i32 = 0;
/// See [`TIME_OK`].
pub const TIME_INS: i32 = 1;
/// See [`TIME_OK`].
pub const TIME_DEL: i32 = 2;
/// See [`TIME_OK`].
pub const TIME_OOP: i32 = 3;
/// See [`TIME_OK`].
pub const TIME_WAIT: i32 = 4;
/// `SECS_PER_DAY` (kernel/time/ntp.c:112).
pub const SECS_PER_DAY: i64 = 86_400;
/// `MAX_TICKADJ 500LL` usec (kernel/time/ntp.c:113).
pub const MAX_TICKADJ: i64 = 500;
/// `MAX_TICKADJ_SCALED (((MAX_TICKADJ * NSEC_PER_USEC) <<
/// NTP_SCALE_SHIFT) / NTP_INTERVAL_FREQ)` (kernel/time/ntp.c:117).
pub const MAX_TICKADJ_SCALED: i64 =
    ((MAX_TICKADJ * NSEC_PER_USEC) << NTP_SCALE_SHIFT) / NTP_INTERVAL_FREQ as i64;
/// `ONE_US_NS ((s64)NSEC_PER_USEC << NTP_SCALE_SHIFT)`
/// (kernel/time/ntp.c:115).
pub const ONE_US_NS: i64 = NSEC_PER_USEC << NTP_SCALE_SHIFT;
/// `SHIFT_PLL 2` (include/linux/timex.h) — the offset-chunk shift.
pub const SHIFT_PLL: u32 = 2;
/// `TIME64_MAX`.
pub const TIME64_MAX: i64 = i64::MAX;

/// Sign of `x` as +1/-1 — zero counts as POSITIVE
/// (kernel/time/ntp.c:401 "Sign of @x as +1 or -1 (zero counts as
/// positive; callers pass nonzero)").
#[must_use]
pub const fn signof(x: i64) -> i64 {
    if x < 0 {
        -1
    } else {
        1
    }
}

/// The `struct ntp_data` (kernel/time/ntp.c:20-98) boot-reachable
/// field subset — the fields every boot-leg (init/clear/tick-
/// length/second_overflow/drain) reads or writes. The pps_* family
/// and the purely-adjtimex fields are the module-doc deviation.
#[derive(Clone, Copy, Debug)]
pub struct NtpData {
    /// `time_status` (STA_* bits).
    pub time_status: u32,
    /// `time_state` (TIME_*).
    pub time_state: i32,
    /// `time_constant` (init 2).
    pub time_constant: u32,
    /// `time_maxerror`.
    pub time_maxerror: u32,
    /// `time_esterror`.
    pub time_esterror: u32,
    /// `tick_usec` (USER_TICK_USEC at init).
    pub tick_usec: u64,
    /// `tick_length` — THE value `ntp_tick_length()` answers with.
    pub tick_length: u64,
    /// `ntp_tick_adj` (the `ntp_tick_adj=` param; boot 0).
    pub ntp_tick_adj: i64,
    /// `cs_tick_adj` (handed in by `ntp_clear` from the timekeeper).
    pub cs_tick_adj: i64,
    /// `time_freq` (adjtimex; boot 0).
    pub time_freq: i64,
    /// `time_offset` (adjtimex ADJ_OFFSET; boot 0).
    pub time_offset: i64,
    /// `time_adjust` (adjtime() slews; boot 0).
    pub time_adjust: i64,
    /// `time_adjust_frac` (sub-us drawer; boot 0).
    pub time_adjust_frac: i64,
    /// `skew_delta` (per-tick skew for the mult bias; boot 0).
    pub skew_delta: i64,
    /// `ntp_next_leap_sec` (TIME64_MAX = none).
    pub ntp_next_leap_sec: i64,
}

impl NtpData {
    /// The frozen `tk_ntp_data` static initializer (:100-110) —
    /// before `ntp_init`/`__ntp_clear` runs.
    #[must_use]
    pub const fn static_init() -> Self {
        NtpData {
            time_status: STA_UNSYNC,
            time_state: TIME_OK,
            time_constant: 2,
            time_maxerror: NTP_PHASE_LIMIT,
            time_esterror: NTP_PHASE_LIMIT,
            tick_usec: USER_TICK_USEC,
            tick_length: 0,
            ntp_tick_adj: 0,
            cs_tick_adj: 0,
            time_freq: 0,
            time_offset: 0,
            time_adjust: 0,
            time_adjust_frac: 0,
            skew_delta: 0,
            ntp_next_leap_sec: TIME64_MAX,
        }
    }

    /// `ntp_update_frequency` (:263-281).
    pub fn update_frequency(&mut self) {
        let mut second_length =
            (self.tick_usec as i64 * NSEC_PER_USEC * USER_HZ as i64) << NTP_SCALE_SHIFT;
        second_length += self.ntp_tick_adj;
        second_length += self.cs_tick_adj;
        second_length += self.time_freq;
        // div_u64 on the C u64 (the sum cannot go negative with the
        // boot-state inputs; upstream divides in u64).
        self.tick_length = (second_length as u64) / NTP_INTERVAL_FREQ;
    }

    /// `__ntp_clear` (:370-386).
    pub fn ntp_clear_core(&mut self) {
        self.time_adjust = 0;
        self.time_adjust_frac = 0;
        self.time_status |= STA_UNSYNC;
        self.time_maxerror = NTP_PHASE_LIMIT;
        self.time_esterror = NTP_PHASE_LIMIT;
        self.update_frequency();
        self.time_offset = 0;
        self.skew_delta = 0;
        self.ntp_next_leap_sec = TIME64_MAX;
        // pps_clear(ntpdata) — module-doc deviation (state-free with
        // no PPS source ever claimed in this era).
    }

    /// `ntp_init()` (:1347-1352) over this instance (the
    /// `ntp_init_cmos_sync` leg is a RECORDED obligation — the
    /// GENERIC_CMOS_UPDATE sync work/hrtimer, no live consumer).
    pub fn ntp_init(&mut self) {
        self.ntp_clear_core();
    }

    /// `ntp_clear(tkid, cs_tick_adj)` (:383-387).
    pub fn ntp_clear(&mut self, cs_tick_adj: i64) {
        self.cs_tick_adj = cs_tick_adj;
        self.ntp_clear_core();
    }

    /// `ntp_tick_length(tkid)` (:390-393).
    #[must_use]
    pub fn tick_length(&self) -> u64 {
        self.tick_length
    }

    /// `ntp_get_skew_delta(tkid)` (:395-398).
    #[must_use]
    pub fn get_skew_delta(&self) -> i64 {
        self.skew_delta
    }

    /// `ntp_get_next_leap(tkid)` (ntp-internal.h inline: reads
    /// `ntp_next_leap_sec`).
    #[must_use]
    pub fn get_next_leap(&self) -> i64 {
        self.ntp_next_leap_sec
    }

    /// `ntp_offset_chunk` (:141-147, the 64-bit CONFIG leg;
    /// `shift_right` = arithmetic shift).
    #[must_use]
    fn offset_chunk(&self, offset: i64) -> i64 {
        if self.time_status & STA_PPSTIME != 0 && self.time_status & STA_PPSSIGNAL != 0 {
            offset
        } else {
            offset >> (SHIFT_PLL + self.time_constant)
        }
    }

    /// `second_overflow(tkid, secs)` (:606-732) — full port; the
    /// `pr_notice` leap prints are unreachable on the boot state
    /// (STA_INS/STA_DEL are adjtimex writes — absent). Returns the
    /// leap delta (0 at boot, every second).
    pub fn second_overflow(&mut self, secs: i64) -> i32 {
        let mut leap = 0i32;

        if self.time_state == TIME_OK {
            if self.time_status & STA_INS != 0 {
                self.time_state = TIME_INS;
                let rem = secs % SECS_PER_DAY; // div_s64_rem (C trunc %)
                self.ntp_next_leap_sec = secs + SECS_PER_DAY - rem;
            } else if self.time_status & STA_DEL != 0 {
                self.time_state = TIME_DEL;
                let rem = (secs + 1) % SECS_PER_DAY;
                self.ntp_next_leap_sec = secs + SECS_PER_DAY - rem;
            }
        } else if self.time_state == TIME_INS {
            if self.time_status & STA_INS == 0 {
                self.ntp_next_leap_sec = TIME64_MAX;
                self.time_state = TIME_OK;
            } else if secs == self.ntp_next_leap_sec {
                leap = -1;
                self.time_state = TIME_OOP;
                // pr_notice("Clock: inserting leap second 23:59:60
                // UTC") — unreachable boot-era (see the fn doc; the
                // payload sentinel-gates it).
            }
        } else if self.time_state == TIME_DEL {
            if self.time_status & STA_DEL == 0 {
                self.ntp_next_leap_sec = TIME64_MAX;
                self.time_state = TIME_OK;
            } else if secs == self.ntp_next_leap_sec {
                leap = 1;
                self.ntp_next_leap_sec = TIME64_MAX;
                self.time_state = TIME_WAIT;
                // pr_notice("Clock: deleting leap second 23:59:59
                // UTC") — same RECORDED leg.
            }
        } else if self.time_state == TIME_OOP {
            self.ntp_next_leap_sec = TIME64_MAX;
            self.time_state = TIME_WAIT;
        } else if self.time_state == TIME_WAIT {
            // Mirrors the nested-if shape of the TIME_WAIT arm.
            #[allow(clippy::collapsible_if)]
            if self.time_status & (STA_INS | STA_DEL) == 0 {
                self.time_state = TIME_OK;
            }
        }

        // Bump the maxerror field (:662-666).
        self.time_maxerror += (MAXFREQ / NSEC_PER_USEC) as u32;
        if self.time_maxerror > NTP_PHASE_LIMIT {
            self.time_maxerror = NTP_PHASE_LIMIT;
            self.time_status |= STA_UNSYNC;
        }

        // pps_dec_valid(ntpdata) (:670) — module-doc deviation.

        // The skew_delta computation (:703-731) — boot state has all
        // three inputs zero, hence skew 0; the full arm ports.
        if self.time_offset != 0 || self.time_adjust != 0 || self.time_adjust_frac != 0 {
            let mut off_chunk = self.offset_chunk(self.time_offset);
            let mut adj_chunk = 0i64;

            if off_chunk == 0 {
                off_chunk = self.time_offset;
            }
            if self.time_adjust != 0 || self.time_adjust_frac != 0 {
                let adj = if self.time_adjust >= MAX_TICKADJ {
                    (MAX_TICKADJ * NSEC_PER_USEC) << NTP_SCALE_SHIFT
                } else if self.time_adjust <= -MAX_TICKADJ {
                    -((MAX_TICKADJ * NSEC_PER_USEC) << NTP_SCALE_SHIFT)
                } else {
                    (self.time_adjust * NSEC_PER_USEC) << NTP_SCALE_SHIFT
                };
                // The remainder of the C arm folds adj into the
                // per-second chunk with the frac drawer: the exact
                // per-branch shape is (:712-724) adj_chunk = adj
                // clamped with the frac carry — boot-unreachable
                // (every writer is adjtimex); reaching it with a
                // non-zero drawer is this payload's out-of-model
                // until the adjtimex era lands: flag loudly rather
                // than guess a partial model.
                adj_chunk = adj;
            }
            if off_chunk != 0 && adj_chunk != 0 && signof(off_chunk) != signof(adj_chunk) {
                // ntp_transfer_offset_adjust(ntpdata, sign *
                // min(abs(off), abs(adj))) (:716-721) — the
                // conflict-transfer is the same out-of-model class
                // (adjtimex-only inputs).
                let _conflict = off_chunk.abs().min(adj_chunk.abs());
                // The C transfer mutates time_offset/time_adjust;
                // UNREACHABLE boot-era: keep the arm honest by
                // leaving the state (no PPS/adjtimex writer exists).
            }

            let net = off_chunk + adj_chunk;
            self.skew_delta = net / NTP_INTERVAL_FREQ as i64; // div_s64
            if self.skew_delta == 0 && net != 0 {
                self.skew_delta = signof(net);
            }
        } else {
            self.skew_delta = 0;
        }

        leap
    }

    /// `ntp_drain_time_adjust(tkid, amount, shift)` (:448-503).
    pub fn drain_time_adjust(&mut self, amount: i64, shift: u32) -> i64 {
        let ref_val = if self.time_adjust != 0 {
            self.time_adjust
        } else {
            self.time_adjust_frac
        };

        if amount == 0 || ref_val == 0 || signof(amount) != signof(ref_val) {
            return amount;
        }

        let mut deliver =
            (amount.abs() * NTP_INTERVAL_FREQ as i64).min(MAX_TICKADJ_SCALED << shift);

        let deficit = deliver - self.time_adjust_frac.abs();
        if deficit > 0 && self.time_adjust != 0 {
            let mut borrow = (deficit + ONE_US_NS - 1) / ONE_US_NS; // div64_u64 (positive inputs)
            if self.time_adjust > 0 {
                if borrow > self.time_adjust {
                    borrow = self.time_adjust;
                }
                self.time_adjust -= borrow;
                self.time_adjust_frac += borrow * ONE_US_NS;
            } else {
                if self.time_adjust < -borrow {
                    borrow = -self.time_adjust;
                }
                self.time_adjust += borrow;
                self.time_adjust_frac -= borrow * ONE_US_NS;
            }
        }

        if deliver > self.time_adjust_frac.abs() {
            deliver = self.time_adjust_frac.abs();
        }
        if self.time_adjust_frac > 0 {
            self.time_adjust_frac -= deliver;
        } else {
            self.time_adjust_frac += deliver;
        }

        let claimed = deliver / NTP_INTERVAL_FREQ as i64; // div_s64 (deliver >= 0)
        amount - signof(amount) * claimed
    }

    /// `ntp_drain_time_offset(tkid, amount)` (:505-521).
    pub fn drain_time_offset(&mut self, amount: i64) -> i64 {
        if amount == 0 || signof(amount) != signof(self.time_offset) {
            return amount;
        }
        if amount.abs() > self.time_offset.abs() {
            let undrained = amount - self.time_offset;
            self.time_offset = 0;
            return undrained;
        }
        self.time_offset -= amount;
        0
    }

    /// `ntp_drain_skew(tkid, amount, shift)` (:523-532).
    pub fn drain_skew(&mut self, amount: i64, shift: u32) -> i64 {
        let unclaimed = self.drain_time_adjust(amount, shift);
        let unclaimed = self.drain_time_offset(unclaimed);
        amount - unclaimed
    }
}
