// SPDX-License-Identifier: GPL-2.0-only
//! F.6c — the timekeeping core (`kernel/time/timekeeping.c` +
//! `include/linux/timekeeper_internal.h`, pinned v7.3.9
//! `d88db0afbbce`; all cites line-verified 2026-12-19).
//!
//! Design: docs/design/f6c-timekeeping-tick-notes.md. This is the
//! LIVE core the tick stream consumes: `timekeeping_init` (:2054)
//! binds the JIFFIES clocksource (`clocksource_default_clock`,
//! jiffies.c:65); every `update_wall_time()` (:2684) advances the
//! shadow timekeeper under `tk_core.lock`; `tick_periodic`'s
//! `update_wall_time()` leg (tick-common.c:99) is the boot-era
//! consumer; the `clocksource_done_booting` select drives
//! `timekeeping_notify` (:2230) → `change_clocksource` (:2328) which
//! forwards the old clock and rebases onto tsc-early.
//!
//! # The v7.3.9 shadow-timekeeper architecture (preserved)
//!
//! All mutation happens on the SHADOW timekeeper;
//! `timekeeping_update_from_shadow` (:817-860) publishes: the seq
//! write window, `TK_CLEAR_NTP` (`ntp_clear` with the live
//! cs_tick_adj), `tk_update_leap_state`, `tk_update_ktime_data`
//! (:748), `base_real`, the CORE-only legs (ns→cyc coupling —
//! COUPLED config not set, the :782 early-return; vsyscall;
//! pvclock-gtod; the two `update_fast_timekeeper` (:840) latches),
//! `clock_was_set_seq++` under `TK_CLOCK_WAS_SET`, then the full
//! shadow→real copy (:856 `*tk = *tks`).
//!
//! # Representation deviations (recorded, per the design note)
//!
//! * `tk_core.lock` / `tk_core.seq`: the boot era has exactly one
//!   writer (the interrupt-driven tick, `stop_machine` for the
//!   switch) and no concurrent readers. The lock models the C
//!   lock's HELD state (a double-take is the same genuine state
//!   corruption upstream cannot survive); the seqcount collapses to
//!   the state it protects — every read here runs at a publish
//!   boundary and cannot interleave. The payload gate-asserts the
//!   lock state around every leg.
//! * `clock->read` dispatch: `tk_clock_read` (:298) resolves the
//!   static-branch inlined-read leg + `clock->read(clock)`. Rust has
//!   no kernel pointer graph; the clock READ VALUE is a function
//!   parameter (the payload supplies the live read — jiffies counter
//!   before the switch, rdtsc after). The clock's PARAMS
//!   (mask/mult/shift/max_cycles/max_raw_delta/flags) are copied
//!   into the `Timekeeper` at `tk_setup_internals` (upstream reads
//!   them through `tkr->clock`); the name rides along for gates.
//! * `max_raw_delta` is derived per the registration leg
//!   (clocksource.c:1082 `(mask>>1)+(mask>>2)+(mask>>3)`) rather
//!   than stored on the framework object.
//! * `clocksource_read_inlined` static branch: no-op collapse (the
//!   x86 inlined-read leg is the same rdtsc the payload reads).
//! * vsyscall / pvclock-gtod: the payload has no user mappings or
//!   KVM guests yet; the legs land as explicit STATE counters
//!   ([`TkCore::vsyscall_updates`] / [`TkCore::pvclock_updates`])
//!   bumped exactly when the C calls would fire, consumed by their
//!   own eras. The `tk_fast` latches ARE real state (both bases).
//! * `tk_aux_setup`/`tk_aux_advance` (CONFIG_POSIX_AUX_CLOCKS): the
//!   aux timekeeper set is EMPTY at this pin's boot (no aux
//!   registration ever runs pre-initcall — no ptp sources); the
//!   `update_wall_time` contract returns the aux-advance as a
//!   provable no-op, never a fake loop.
//! * `timekeeping_suspended`: suspend/resume does not exist in this
//!   boot era; the flag is modeled false and the `__timekeeping_
//!   advance` early-return (:2613) preserved.
//! * `clock_was_set_delayed()` (hrtimer.c:1018) is `schedule_work`
//!   (the CLOCK_WATCHDOG softirq of older kernels is GONE); the
//!   workqueue runtime is a later era, so the leg lands as the
//!   ENQUEUED state bit returned in [`AdvReport`] — the honest full
//!   extent of boot-era state (never faked execution).
//! * The CLOCKSOURCE_MASK(64) arithmetic: `u64` wraps exactly like
//!   the C unsigned math (explicit `wrapping_*` where a C release
//!   build would wrap).

#![no_std]

pub mod ntp;

use clocksource::framework::{Clocksource, CsName, CLOCK_SOURCE_VALID_FOR_HRES};

/// `ktime_t` (include/linux/ktime.h: the s64-ns scalar on 64-bit).
pub type Ktime = i64;

/// `NSEC_PER_SEC` (include/vdso/time64.h).
pub const NSEC_PER_SEC: u64 = 1_000_000_000;
/// `NSEC_PER_MSEC`.
pub const NSEC_PER_MSEC: u64 = 1_000_000;

/// `TK_CLEAR_NTP` (timekeeping.c:32).
pub const TK_CLEAR_NTP: u32 = 1 << 0;
/// `TK_CLOCK_WAS_SET` (timekeeping.c:33).
pub const TK_CLOCK_WAS_SET: u32 = 1 << 1;
/// `TK_UPDATE_ALL` (timekeeping.c:35).
pub const TK_UPDATE_ALL: u32 = TK_CLEAR_NTP | TK_CLOCK_WAS_SET;

/// `enum timekeeping_adv_mode` (timekeeping.c:213-221).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdvMode {
    /// `TK_ADV_TICK`.
    Tick,
    /// `TK_ADV_FREQ`.
    Freq,
}

/// `enum tk_offsets` (include/linux/timekeeping.h:37-44) — the
/// `ktime_get_with_offset` bases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TkOffset {
    /// `TK_MONOTONIC`.
    Mono,
    /// `TK_REALTIME`.
    Real,
    /// `TK_BOOTTIME`.
    Boot,
    /// `TK_TAI`.
    Tai,
}

/// `struct timespec64` (include/linux/time64.h).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timespec64 {
    /// `tv_sec`.
    pub sec: i64,
    /// `tv_nsec`.
    pub nsec: i64,
}

/// `set_normalized_timespec64` (kernel/time/time.c:492) — the C's
/// open-coded div/rem normalization (C division truncates toward
/// zero; the fixups below reproduce the frozen body exactly).
#[must_use]
pub fn set_normalized_timespec64(sec: i64, nsec: i64) -> Timespec64 {
    let mut ts = Timespec64 { sec, nsec };
    let nsec_ps = NSEC_PER_SEC as i64;
    while ts.nsec >= nsec_ps {
        ts.nsec -= nsec_ps;
        ts.sec += 1;
    }
    while ts.nsec < 0 {
        ts.nsec += nsec_ps;
        ts.sec -= 1;
    }
    ts
}

/// `timespec64_to_ns` (include/linux/time64.h: `ts.tv_sec *
/// NSEC_PER_SEC + ts.tv_nsec`).
#[must_use]
pub const fn timespec64_to_ns(ts: &Timespec64) -> i64 {
    ts.sec
        .wrapping_mul(NSEC_PER_SEC as i64)
        .wrapping_add(ts.nsec)
}

/// `ns_to_timespec64` (kernel/time/time.c:518: div/mod then
/// normalize — the C handles negative ns via `set_normalized`).
#[must_use]
pub fn ns_to_timespec64(nsec: i64) -> Timespec64 {
    set_normalized_timespec64(0, nsec)
}

/// `ktime_to_timespec64` (include/linux/ktime.h).
#[must_use]
pub fn ktime_to_timespec64(kt: Ktime) -> Timespec64 {
    ns_to_timespec64(kt)
}

/// `timespec64_to_ktime` (include/linux/ktime.h).
#[must_use]
pub const fn timespec64_to_ktime(ts: Timespec64) -> Ktime {
    timespec64_to_ns(&ts)
}

/// `timespec64_compare` (include/linux/time.h: -1/0/1).
#[must_use]
pub fn timespec64_compare(a: &Timespec64, b: &Timespec64) -> i32 {
    if a.sec < b.sec {
        -1
    } else if a.sec > b.sec {
        1
    } else if a.nsec < b.nsec {
        -1
    } else if a.nsec > b.nsec {
        1
    } else {
        0
    }
}

/// `timespec64_sub` (include/linux/time.h — the C
/// `timespec64_add(a, -b)` via set_normalized).
#[must_use]
pub fn timespec64_sub(a: &Timespec64, b: &Timespec64) -> Timespec64 {
    set_normalized_timespec64(a.sec.wrapping_sub(b.sec), a.nsec.wrapping_sub(b.nsec))
}

/// `timespec64_valid_settod` (include/linux/time.h): the
/// timekeeping_init persistent-clock validation leg (:2064).
#[must_use]
pub fn timespec64_valid_settod(ts: &Timespec64) -> bool {
    // KTIME_MAX / NSEC_PER_SEC (time64.h: ts->tv_sec may not exceed
    // this bound; the C's exact predicate).
    ts.nsec >= 0
        && ts.nsec < NSEC_PER_SEC as i64
        && ts.sec >= 0
        && ts.sec <= i64::MAX / NSEC_PER_SEC as i64
}

/// `ilog2` (include/linux/log2.h — `ilog2(0)` evaluates to 0 on
/// the generic path; every call site here feeds a proven-positive
/// value except the documented `__timekeeping_advance` offset arm).
#[must_use]
pub const fn ilog2(x: u64) -> u32 {
    if x == 0 {
        0
    } else {
        u64::BITS - 1 - x.leading_zeros()
    }
}

/// `mul_u64_u32_shr` (include/linux/math64.h: the 128-bit
/// intermediate multiply-shift).
#[must_use]
pub const fn mul_u64_u32_shr(a: u64, mul: u32, shift: u32) -> u64 {
    (((a as u128) * (mul as u128)) >> shift) as u64
}

/// `clocksource_delta` (kernel/time/timekeeping_internal.h:35):
/// `(now - last) & mask`, zeroed past `max_raw_delta` (the negative-
/// motion guard).
#[must_use]
pub const fn clocksource_delta(now: u64, last: u64, mask: u64, max_raw_delta: u64) -> u64 {
    let ret = now.wrapping_sub(last) & mask;
    if ret > max_raw_delta {
        0
    } else {
        ret
    }
}

/// `clocksource_max_raw_delta` — the registration leg
/// (clocksource.c:1082): `max_raw_delta = (mask >> 1) + (mask >> 2)
/// + (mask >> 3)`.
#[must_use]
pub const fn clocksource_max_raw_delta(mask: u64) -> u64 {
    (mask >> 1) + (mask >> 2) + (mask >> 3)
}

/// `struct tk_read_base` (include/linux/timekeeper_internal.h:50-60)
/// together with the clock params the C reaches through
/// `tkr->clock` (max_cycles/max_raw_delta/flags — the recorded
/// param-copy deviation).
#[derive(Clone, Copy, Debug)]
pub struct TkReadBase {
    /// `clock` (params live here; the identity is on the
    /// `Timekeeper`).
    pub clock_present: bool,
    /// `mask`.
    pub mask: u64,
    /// `cycle_last`.
    pub cycle_last: u64,
    /// `mult` (the NTP-adjustable copy of `clock->mult`).
    pub mult: u32,
    /// `shift`.
    pub shift: u32,
    /// `xtime_nsec` (shifted ns accumulated from this base).
    pub xtime_nsec: u64,
    /// `base` (ktime; monotonic base for CLOCK_MONOTONIC/RAW).
    pub base: Ktime,
    /// `base_real` (`tkr_mono.base + offs_real`, :846).
    pub base_real: u64,
    /// `clock->max_cycles` (the `timekeeping_cycles_to_ns` guard).
    pub max_cycles: u64,
    /// `clock->max_raw_delta` (the `clocksource_delta` guard).
    pub max_raw_delta: u64,
    /// `clock->flags` (the `timekeeping_valid_for_hres` input).
    pub flags: u32,
}

impl TkReadBase {
    /// The zeroed init (C brace-init).
    #[must_use]
    pub const fn new() -> Self {
        TkReadBase {
            clock_present: false,
            mask: 0,
            cycle_last: 0,
            mult: 0,
            shift: 0,
            xtime_nsec: 0,
            base: 0,
            base_real: 0,
            max_cycles: 0,
            max_raw_delta: 0,
            flags: 0,
        }
    }
}

impl Default for TkReadBase {
    fn default() -> Self {
        Self::new()
    }
}

/// `struct timekeeper` (include/linux/timekeeper_internal.h:146-...).
#[derive(Clone, Copy, Debug)]
pub struct Timekeeper {
    /// `tkr_mono`.
    pub tkr_mono: TkReadBase,
    /// `xtime_sec` (CLOCK_REALTIME seconds).
    pub xtime_sec: u64,
    /// `ktime_sec` (CLOCK_MONOTONIC seconds, :771).
    pub ktime_sec: u64,
    /// `wall_to_monotonic`.
    pub wall_to_monotonic: Timespec64,
    /// `offs_real`.
    pub offs_real: Ktime,
    /// `offs_boot`.
    pub offs_boot: Ktime,
    /// `offs_tai`.
    pub offs_tai: Ktime,
    /// `coarse_nsec` (:231 the coarse-clock copy).
    pub coarse_nsec: u32,
    /// `raw_sec`.
    pub raw_sec: u64,
    /// `tkr_raw`.
    pub tkr_raw: TkReadBase,
    /// `clock_was_set_seq` (:852 leg).
    pub clock_was_set_seq: u32,
    /// `cs_was_changed_seq` (`tk_setup_internals` :345).
    pub cs_was_changed_seq: u8,
    /// `clock_valid` (`tkd_basic_setup` :2115).
    pub clock_valid: bool,
    /// `monotonic_to_boot` (resume-era state; boot keeps the zero
    /// init upstream also carries).
    pub monotonic_to_boot: Timespec64,
    /// `cycle_interval`.
    pub cycle_interval: u64,
    /// `xtime_interval`.
    pub xtime_interval: u64,
    /// `raw_interval`.
    pub raw_interval: u64,
    /// `next_leap_ktime` (`tk_update_leap_state`).
    pub next_leap_ktime: Ktime,
    /// `ntp_tick`.
    pub ntp_tick: u64,
    /// `ntp_error`.
    pub ntp_error: i64,
    /// `ntp_error_shift`.
    pub ntp_error_shift: u32,
    /// `ntp_err_mult`.
    pub ntp_err_mult: u32,
    /// `cs_tick_adj`.
    pub cs_tick_adj: i64,
    /// `skip_second_overflow`.
    pub skip_second_overflow: bool,
    /// `skew_delta`.
    pub skew_delta: i64,
    /// `tai_offset`.
    pub tai_offset: i32,
    /// The bound clocksource's name (the gate identity — C reaches
    /// through `tkr->clock->name`).
    pub clock_name: CsName,
    /// `clock->mult` (the `timekeeping_adjust` maxadj-warn input —
    /// the C reads it through the clock pointer).
    pub clock_mult: u32,
    /// `clock->maxadj` (same leg).
    pub clock_maxadj: u32,
    /// The `clock_valid`-adjacent init leg: whether a clock has
    /// ever been bound (`tk_setup_internals`'s `old_clock != NULL`
    /// shift-conversion branch, :375).
    pub had_clock: bool,
}

impl Timekeeper {
    /// The zeroed init (`timekeeping_data[TIMEKEEPER_CORE]` at
    /// `.bss` before `tkd_basic_setup`).
    #[must_use]
    pub const fn new() -> Self {
        Timekeeper {
            tkr_mono: TkReadBase::new(),
            xtime_sec: 0,
            ktime_sec: 0,
            wall_to_monotonic: Timespec64 { sec: 0, nsec: 0 },
            offs_real: 0,
            offs_boot: 0,
            offs_tai: 0,
            coarse_nsec: 0,
            raw_sec: 0,
            tkr_raw: TkReadBase::new(),
            clock_was_set_seq: 0,
            cs_was_changed_seq: 0,
            clock_valid: false,
            monotonic_to_boot: Timespec64 { sec: 0, nsec: 0 },
            cycle_interval: 0,
            xtime_interval: 0,
            raw_interval: 0,
            next_leap_ktime: 0,
            ntp_tick: 0,
            ntp_error: 0,
            ntp_error_shift: 0,
            ntp_err_mult: 0,
            cs_tick_adj: 0,
            skip_second_overflow: false,
            skew_delta: 0,
            tai_offset: 0,
            clock_name: CsName::new(b""),
            clock_mult: 0,
            clock_maxadj: 0,
            had_clock: false,
        }
    }
}

impl Default for Timekeeper {
    fn default() -> Self {
        Self::new()
    }
}

/// `struct tk_fast` (include/linux/timekeeping.h: the
/// `tk_fast_mono`/`tk_fast_raw` seqcount-latched read bases). The
/// latch's even/odd parity collapses to the two-base copy in the
/// single-writer boot era (the `update_fast_timekeeper` :840
/// memcpy-both-bases order is preserved).
#[derive(Clone, Copy, Debug)]
pub struct TkFast {
    /// `base[2]`.
    pub base: [TkReadBase; 2],
    /// The latch seqcount (the payload's state gate).
    pub seq: u32,
}

impl TkFast {
    /// The init (both bases zeroed, latch even).
    #[must_use]
    pub const fn new() -> Self {
        TkFast {
            base: [TkReadBase::new(), TkReadBase::new()],
            seq: 0,
        }
    }
}

impl Default for TkFast {
    fn default() -> Self {
        Self::new()
    }
}

/// `struct tk_data` (timekeeping.c:50-56) — the core instance (the
/// aux timekeepers never exist in this boot era: the module-doc
/// deviation).
#[derive(Clone, Copy, Debug)]
pub struct TkCore {
    /// `lock` — the HELD-state model (module-doc deviation).
    pub lock_held: bool,
    /// `seq` — the seqcount write-parity state (collapsed reader
    /// leg, module-doc deviation).
    pub seq: u32,
    /// `timekeeper` — the PUBLISHED (reader) copy.
    pub timekeeper: Timekeeper,
    /// `shadow_timekeeper` — the write target.
    pub shadow_timekeeper: Timekeeper,
    /// `tk_fast_mono`.
    pub tk_fast_mono: TkFast,
    /// `tk_fast_raw`.
    pub tk_fast_raw: TkFast,
    /// `timekeeping_suspended` — always false in this boot era.
    pub suspended: bool,
    /// The `update_vsyscall(tk)` (:847) state counter (no user
    /// mappings yet — module-doc deviation).
    pub vsyscall_updates: u64,
    /// The `update_pvclock_gtod(tk, clock_was_set)` (:848) state
    /// counter.
    pub pvclock_updates: u64,
    /// The last `update_pvclock_gtod`'s `clock_was_set` argument
    /// (the state it would carry).
    pub pvclock_clock_was_set: bool,
    /// The last `timekeeping_adjust` legs' state (the payload
    /// gate-asserts `over_adjust_warn`/`mult_overflow` stay false
    /// — neither print is reachable on this era's clocks).
    pub last_adjust: AdjustReport,
}

impl TkCore {
    /// The `.bss`-zero init (before `tkd_basic_setup`).
    #[must_use]
    pub const fn new() -> Self {
        TkCore {
            lock_held: false,
            seq: 0,
            timekeeper: Timekeeper::new(),
            shadow_timekeeper: Timekeeper::new(),
            tk_fast_mono: TkFast::new(),
            tk_fast_raw: TkFast::new(),
            suspended: false,
            vsyscall_updates: 0,
            pvclock_updates: 0,
            pvclock_clock_was_set: false,
            last_adjust: AdjustReport::none(),
        }
    }
}

impl Default for TkCore {
    fn default() -> Self {
        Self::new()
    }
}

/// `tkd_basic_setup` (:2115-2123) — the payload runs this once at
/// the `rust_main` statics-init position (the M-B.12d precedent);
/// `valid = true` (the TIMEKEEPER_CORE arm).
pub fn tkd_basic_setup(tkd: &mut TkCore) {
    tkd.timekeeper.clock_valid = true;
    tkd.shadow_timekeeper.clock_valid = true;
}

/// `tk_update_coarse_nsecs` (:229-234).
pub fn tk_update_coarse_nsecs(tk: &mut Timekeeper) {
    tk.coarse_nsec = (tk.tkr_mono.xtime_nsec >> tk.tkr_mono.shift) as u32;
}

/// `tk_normalize_xtime` (:268-278).
pub fn tk_normalize_xtime(tk: &mut Timekeeper) {
    while tk.tkr_mono.xtime_nsec >= NSEC_PER_SEC << tk.tkr_mono.shift {
        tk.tkr_mono.xtime_nsec -= NSEC_PER_SEC << tk.tkr_mono.shift;
        tk.xtime_sec += 1;
    }
    while tk.tkr_raw.xtime_nsec >= NSEC_PER_SEC << tk.tkr_raw.shift {
        tk.tkr_raw.xtime_nsec -= NSEC_PER_SEC << tk.tkr_raw.shift;
        tk.raw_sec += 1;
    }
}

/// `tk_set_xtime` (:236-241).
pub fn tk_set_xtime(tk: &mut Timekeeper, ts: &Timespec64) {
    tk.xtime_sec = ts.sec as u64;
    tk.tkr_mono.xtime_nsec = (ts.nsec as u64) << tk.tkr_mono.shift;
    tk_update_coarse_nsecs(tk);
}

/// `tk_set_wall_to_mono` (:251-266). Returns the `WARN_ON_ONCE`
/// consistency leg (offs_real == -wall_to_monotonic before the
/// change) — the payload maps `false` to its out-of-model sentinel
/// (upstream's WARN), never a silent pass.
pub fn tk_set_wall_to_mono(tk: &mut Timekeeper, wtm: Timespec64) -> bool {
    let tmp = set_normalized_timespec64(
        tk.wall_to_monotonic.sec.wrapping_neg(),
        tk.wall_to_monotonic.nsec.wrapping_neg(),
    );
    let consistent = tk.offs_real == timespec64_to_ktime(tmp);
    tk.wall_to_monotonic = wtm;
    let tmp = set_normalized_timespec64(wtm.sec.wrapping_neg(), wtm.nsec.wrapping_neg());
    tk.offs_real = timespec64_to_ktime(tmp);
    tk.offs_tai = tk.offs_real + (tk.tai_offset as i64) * NSEC_PER_SEC as i64;
    consistent
}

/// `__timekeeping_set_tai_offset` (timekeeping.c: the leap leg —
/// reachable only through `accumulate_nsecs_to_secs`' leap arm).
pub fn timekeeping_set_tai_offset(tk: &mut Timekeeper, tai: i32) {
    tk.tai_offset = tai;
    tk.offs_tai = tk.offs_real + (tai as i64) * NSEC_PER_SEC as i64;
}

/// `tk_update_ktime_data` (:748-780).
pub fn tk_update_ktime_data(tk: &mut Timekeeper) {
    let seconds = (tk.xtime_sec as i64).wrapping_add(tk.wall_to_monotonic.sec) as u64;
    let nsec = tk.wall_to_monotonic.nsec as u32;
    tk.tkr_mono.base = (seconds.wrapping_mul(NSEC_PER_SEC)).wrapping_add(u64::from(nsec)) as Ktime;

    let nsec = nsec as u64 + (tk.tkr_mono.xtime_nsec >> tk.tkr_mono.shift);
    let mut seconds = seconds;
    if nsec >= NSEC_PER_SEC {
        seconds += 1;
    }
    tk.ktime_sec = seconds;

    tk.tkr_raw.base = tk.raw_sec.wrapping_mul(NSEC_PER_SEC) as Ktime;
}

/// `tk_update_leap_state` (the publish leg:
/// `tk->next_leap_ktime = ntp_get_next_leap(tk->id)`).
pub fn tk_update_leap_state(tk: &mut Timekeeper, ntp: &ntp::NtpData) {
    tk.next_leap_ktime = ntp.get_next_leap();
}

/// `timekeeping_cycles_to_ns` (timekeeping.c: the reader-side
/// cycle→ns leg incl. the `max_cycles` guard, the MSB negative-
/// motion arm and `delta_to_ns_safe`).
#[must_use]
pub fn timekeeping_cycles_to_ns(tkr: &TkReadBase, cycles: u64) -> u64 {
    let mask = tkr.mask;
    let delta = cycles.wrapping_sub(tkr.cycle_last) & mask;

    if delta > tkr.max_cycles {
        // Negative-motion MSB arm.
        if delta & !(mask >> 1) != 0 {
            return tkr.xtime_nsec >> tkr.shift;
        }
        return mul_u64_u32_shr(delta, tkr.mult, tkr.shift);
    }

    // ((delta * mult) + xtime_nsec) >> shift — the C u64 wrapping
    // arithmetic (delta <= max_cycles keeps the product in range by
    // the clocksource_update_max_deferment contract).
    (delta
        .wrapping_mul(u64::from(tkr.mult))
        .wrapping_add(tkr.xtime_nsec))
        >> tkr.shift
}

/// `accumulate_nsecs_to_secs` (:2508-2549).
pub fn accumulate_nsecs_to_secs(tk: &mut Timekeeper, ntp: &mut ntp::NtpData) -> u32 {
    let nsecps = NSEC_PER_SEC << tk.tkr_mono.shift;
    let mut clock_set = 0u32;

    while tk.tkr_mono.xtime_nsec >= nsecps {
        tk.tkr_mono.xtime_nsec -= nsecps;
        tk.xtime_sec += 1;

        if tk.skip_second_overflow {
            tk.skip_second_overflow = false;
            continue;
        }

        let leap = ntp.second_overflow(tk.xtime_sec as i64);
        if leap != 0 {
            tk.xtime_sec = tk.xtime_sec.wrapping_add(leap as u64);
            let ts = Timespec64 {
                sec: i64::from(leap),
                nsec: 0,
            };
            // The C's tk_set_wall_to_mono(w2m - ts) — the WARN leg
            // is the same consistency contract; the leap arm is
            // boot-unreachable (module-doc deviation on STA_*).
            let wtm = timespec64_sub(&tk.wall_to_monotonic, &ts);
            let _ = tk_set_wall_to_mono(tk, wtm);
            timekeeping_set_tai_offset(tk, tk.tai_offset - leap);
            clock_set = TK_CLOCK_WAS_SET;
        }
    }
    clock_set
}

/// `tk_setup_internals` (:340-440) — `cycle_now` is the live
/// `tk_clock_read` value (the module-doc read-dispatch deviation).
pub fn tk_setup_internals(tk: &mut Timekeeper, clock: &Clocksource, cycle_now: u64) {
    tk.cs_was_changed_seq = tk.cs_was_changed_seq.wrapping_add(1);
    let old_shift_present = tk.had_clock;

    tk.clock_name = clock.name;
    tk.tkr_mono.mask = clock.mask;
    tk.tkr_mono.cycle_last = cycle_now;
    tk.tkr_mono.max_cycles = clock.max_cycles;
    tk.tkr_mono.max_raw_delta = clocksource_max_raw_delta(clock.mask);
    tk.tkr_mono.flags = clock.flags;
    tk.tkr_mono.clock_present = true;

    tk.tkr_raw.mask = clock.mask;
    tk.tkr_raw.cycle_last = tk.tkr_mono.cycle_last;
    tk.tkr_raw.max_cycles = clock.max_cycles;
    tk.tkr_raw.max_raw_delta = tk.tkr_mono.max_raw_delta;
    tk.tkr_raw.flags = clock.flags;
    tk.tkr_raw.clock_present = true;

    // interval = (NTP_INTERVAL_LENGTH << shift + mult/2) / mult, 0
    // clamped to 1.
    let mut interval = (ntp::NTP_INTERVAL_LENGTH << clock.shift) + u64::from(clock.mult / 2);
    interval /= u64::from(clock.mult);
    if interval == 0 {
        interval = 1;
    }
    tk.cycle_interval = interval;
    tk.xtime_interval = interval.wrapping_mul(u64::from(clock.mult));
    tk.raw_interval = tk.xtime_interval;

    if old_shift_present {
        let shift_change = clock.shift.wrapping_sub(tk.tkr_mono.shift) as i32;
        if shift_change < 0 {
            tk.tkr_mono.xtime_nsec >>= -shift_change as u32;
            tk.tkr_raw.xtime_nsec >>= -shift_change as u32;
        } else {
            tk.tkr_mono.xtime_nsec <<= shift_change as u32;
            tk.tkr_raw.xtime_nsec <<= shift_change as u32;
        }
    }
    tk.had_clock = true;

    tk.tkr_mono.shift = clock.shift;
    tk.tkr_raw.shift = clock.shift;

    tk.ntp_error = 0;
    tk.ntp_error_shift = ntp::NTP_SCALE_SHIFT - clock.shift;

    tk.ntp_tick = tk.xtime_interval << tk.ntp_error_shift;
    tk.cs_tick_adj =
        tk.ntp_tick as i64 - ((ntp::NTP_INTERVAL_LENGTH as i64) << ntp::NTP_SCALE_SHIFT);
    tk.cs_tick_adj *= ntp::NTP_INTERVAL_FREQ as i64;

    tk.tkr_mono.mult = clock.mult;
    tk.tkr_raw.mult = clock.mult;
    tk.clock_mult = clock.mult;
    tk.clock_maxadj = clock.maxadj;
    tk.ntp_err_mult = 0;
    tk.skip_second_overflow = false;
    tk.skew_delta = 0;
    // (cs_id + the coupled ns_to_cyc legs: the cs_id copy rides in
    // `clock_name`; CONFIG_GENERIC_CLOCKEVENTS_COUPLED is NOT set in
    // the pinned config — the :424 early-return.)
}

/// `timekeeping_apply_adjustment` (:2369-2500). Returns false on
/// the `WARN_ON_ONCE` mult-overflow leg (upstream bails without
/// applying).
pub fn timekeeping_apply_adjustment(tk: &mut Timekeeper, offset: i64, mult_adj: i32) -> bool {
    if mult_adj == 0 {
        return true;
    }
    let mut interval = tk.cycle_interval as i64;
    let mut offset = offset;
    if mult_adj == -1 {
        interval = -interval;
        offset = -offset;
    } else if mult_adj != 1 {
        interval = interval.wrapping_mul(i64::from(mult_adj));
        offset = offset.wrapping_mul(i64::from(mult_adj));
    }

    if mult_adj > 0 && tk.tkr_mono.mult.wrapping_add(mult_adj as u32) < mult_adj as u32 {
        // WARN_ON_ONCE(1) + return (the mult-overflow bail) — the
        // C's u32 wrap-around compare.
        return false;
    }

    tk.tkr_mono.mult = tk.tkr_mono.mult.wrapping_add(mult_adj as u32);
    tk.xtime_interval = tk.xtime_interval.wrapping_add(interval as u64);
    tk.tkr_mono.xtime_nsec = (tk.tkr_mono.xtime_nsec as i64 - offset) as u64;
    tk.ntp_error = tk
        .ntp_error
        .wrapping_add(offset.wrapping_shl(tk.ntp_error_shift));
    true
}

/// The `timekeeping_adjust` reports (the C's two
/// printk/WARN/`skip_second_overflow` state legs).
#[derive(Clone, Copy, Debug, Default)]
pub struct AdjustReport {
    /// The `"Adjusting %s more than 11%%"` `printk_once` leg fired
    /// (payload gate vs `clock->maxadj`).
    pub over_adjust_warn: bool,
    /// The mult-overflow bail leg fired.
    pub mult_overflow: bool,
    /// The `xtime_nsec` underflow leg fired (second pulled back,
    /// `skip_second_overflow` set).
    pub underflow_fixup: bool,
}

impl AdjustReport {
    /// The const-zero report (payload static init).
    #[must_use]
    pub const fn none() -> Self {
        AdjustReport {
            over_adjust_warn: false,
            mult_overflow: false,
            underflow_fixup: false,
        }
    }
}

/// `timekeeping_adjust` (:2437-2499).
pub fn timekeeping_adjust(tk: &mut Timekeeper, ntp: &ntp::NtpData, offset: i64) -> AdjustReport {
    let mut rep = AdjustReport::default();
    let ntp_tl = ntp.tick_length();
    let mut skew = ntp.get_skew_delta();
    let mut mult: u32;

    if tk.ntp_tick == ntp_tl && tk.skew_delta == skew {
        mult = tk.tkr_mono.mult.wrapping_sub(tk.ntp_err_mult);
    } else {
        tk.ntp_tick = ntp_tl;
        tk.skew_delta = skew;
        skew = skew.wrapping_mul(ntp::NTP_INTERVAL_FREQ as i64);
        // div64_u64((ntp_tick + skew) >> ntp_error_shift,
        // cycle_interval) — the C's u64 (logical >>) arithmetic.
        mult = (((tk.ntp_tick.wrapping_add(skew as u64)) >> tk.ntp_error_shift) / tk.cycle_interval)
            as u32;
    }

    tk.ntp_err_mult = if tk.ntp_error > 0 { 1 } else { 0 };
    mult = mult.wrapping_add(tk.ntp_err_mult);

    rep.mult_overflow =
        !timekeeping_apply_adjustment(tk, offset, mult.wrapping_sub(tk.tkr_mono.mult) as i32);

    // The `printk_once("Adjusting %s more than 11%% (%ld vs %ld)")`
    // leg (:2478-2483): |mult − clock->mult| > clock->maxadj (the C
    // long abs()). The boot-era adjustments stay at ±1 against a
    // multi-percent maxadj, so the warn cannot fire here; a fire is
    // state-reported and the payload sentinel-gates it.
    let diff = tk.tkr_mono.mult as i64 - tk.clock_mult as i64;
    rep.over_adjust_warn = diff.abs() > tk.clock_maxadj as i64;

    if (tk.tkr_mono.xtime_nsec as i64) < 0 {
        tk.tkr_mono.xtime_nsec =
            (tk.tkr_mono.xtime_nsec as i64 + (NSEC_PER_SEC << tk.tkr_mono.shift) as i64) as u64;
        tk.xtime_sec -= 1;
        tk.skip_second_overflow = true;
        rep.underflow_fixup = true;
    }
    rep
}

/// `logarithmic_accumulation` (:2557-2607).
pub fn logarithmic_accumulation(
    tk: &mut Timekeeper,
    ntp: &mut ntp::NtpData,
    offset: u64,
    shift: u32,
    clock_set: &mut u32,
) -> u64 {
    let interval = tk.cycle_interval << shift;

    if offset < interval {
        return offset;
    }

    let mut offset = offset;
    offset -= interval;
    tk.tkr_mono.cycle_last = tk.tkr_mono.cycle_last.wrapping_add(interval);
    tk.tkr_raw.cycle_last = tk.tkr_raw.cycle_last.wrapping_add(interval);

    tk.tkr_mono.xtime_nsec += tk.xtime_interval << shift;
    *clock_set |= accumulate_nsecs_to_secs(tk, ntp);

    tk.tkr_raw.xtime_nsec += tk.raw_interval << shift;
    let snsec_per_sec = NSEC_PER_SEC << tk.tkr_raw.shift;
    while tk.tkr_raw.xtime_nsec >= snsec_per_sec {
        tk.tkr_raw.xtime_nsec -= snsec_per_sec;
        tk.raw_sec += 1;
    }

    tk.ntp_error = tk
        .ntp_error
        .wrapping_add((tk.ntp_tick << shift) as i64)
        .wrapping_sub((tk.xtime_interval << (tk.ntp_error_shift + shift)) as i64);

    if tk.skew_delta != 0 {
        // ntp_drain_skew(tk->id, skew_delta << shift, shift) *
        // NTP_INTERVAL_FREQ — the full drain trio (ntp.rs).
        let drained = ntp.drain_skew(tk.skew_delta.wrapping_shl(shift), shift);
        tk.ntp_error = tk
            .ntp_error
            .wrapping_add(drained.wrapping_mul(ntp::NTP_INTERVAL_FREQ as i64));
    }

    offset
}

/// `timekeeping_forward_now` (:879-900) — `cycle_now` is the live
/// clock read.
pub fn timekeeping_forward_now(tk: &mut Timekeeper, cycle_now: u64) {
    let delta = clocksource_delta(
        cycle_now,
        tk.tkr_mono.cycle_last,
        tk.tkr_mono.mask,
        tk.tkr_mono.max_raw_delta,
    );
    tk.tkr_mono.cycle_last = cycle_now;
    tk.tkr_raw.cycle_last = cycle_now;

    let mut delta = delta;
    while delta > 0 {
        let max = tk.tkr_mono.max_cycles;
        let incr = if delta < max { delta } else { max };

        tk.tkr_mono.xtime_nsec = tk
            .tkr_mono
            .xtime_nsec
            .wrapping_add(incr.wrapping_mul(u64::from(tk.tkr_mono.mult)));
        tk.tkr_raw.xtime_nsec = tk
            .tkr_raw
            .xtime_nsec
            .wrapping_add(incr.wrapping_mul(u64::from(tk.tkr_raw.mult)));
        tk_normalize_xtime(tk);
        delta -= incr;
    }
    tk_update_coarse_nsecs(tk);
}

/// `update_fast_timekeeper` (:840-858) for one latch.
fn update_fast_timekeeper(tkr: &TkReadBase, tkf: &mut TkFast) {
    tkf.seq += 1; // write_seqcount_latch_begin (odd)
    tkf.base[0] = *tkr;
    tkf.seq += 1; // latch end (even) — readers back to base[0]
    tkf.base[1] = tkf.base[0];
}

/// `timekeeping_update_from_shadow` (:817-860).
pub fn timekeeping_update_from_shadow(tkd: &mut TkCore, ntp: &mut ntp::NtpData, action: u32) {
    // lockdep_assert_held(&tkd->lock) — the payload gate-asserts
    // `lock_held` around every leg (module-doc deviation).
    tkd.seq += 1; // write_seqcount_begin(&tkd->seq)

    let tks = &mut tkd.shadow_timekeeper;
    if action & TK_CLEAR_NTP != 0 {
        tks.ntp_error = 0;
        ntp.ntp_clear(tks.cs_tick_adj);
    }

    tk_update_leap_state(tks, ntp);
    tk_update_ktime_data(tks);
    tks.tkr_mono.base_real = (tks.tkr_mono.base.wrapping_add(tks.offs_real)) as u64;

    // CORE timekeeper legs (this is the only instance; aux never
    // exists): the COUPLED ns_to_cyc leg is the CONFIG-off
    // early-return (:782); the vsyscall/pvclock legs are the state
    // counters (module-doc deviation).
    tkd.vsyscall_updates += 1;
    tkd.pvclock_updates += 1;
    tkd.pvclock_clock_was_set = action & TK_CLOCK_WAS_SET != 0;

    update_fast_timekeeper(&tks.tkr_mono, &mut tkd.tk_fast_mono);
    update_fast_timekeeper(&tks.tkr_raw, &mut tkd.tk_fast_raw);

    if action & TK_CLOCK_WAS_SET != 0 {
        tks.clock_was_set_seq += 1;
    }

    tkd.seq += 1; // write_seqcount_end
                  // The shadow → real publication (the C's `*tk = *tks`).
    tkd.timekeeper = *tks;
}

/// The `timekeeping_init` report (the persistent-clock validation +
/// WARN legs the payload turns into prints/gates).
#[derive(Clone, Copy, Debug, Default)]
pub struct InitReport {
    /// `persistent_clock_exists = true` was set.
    pub persistent_clock_exists: bool,
    /// The `"Persistent clock returned invalid value"` pr_warn leg
    /// fired.
    pub invalid_persistent_warn: bool,
    /// The `wall_time > boot_offset` clamp of boot_offset fired.
    pub boot_offset_clamped: bool,
    /// The `tk_set_wall_to_mono` consistency (WARN_ON_ONCE) leg.
    pub wtm_consistent: bool,
}

/// `timekeeping_init` (:2054-2104) — the payload supplies the
/// `read_persistent_wall_and_boot_offset` outputs (the x86 RTC read
/// and the sched-clock boot offset — the arch legs are LIVE in the
/// payload) and the live `clock->read` value for the jiffies bind.
/// `tkd_basic_setup` runs at the payload's statics-init position.
pub fn timekeeping_init(
    tkd: &mut TkCore,
    ntp: &mut ntp::NtpData,
    clock: &Clocksource,
    wall_time: Timespec64,
    boot_offset_in: Timespec64,
    clock_now: u64,
) -> InitReport {
    let mut rep = InitReport::default();

    // (tk_aux_setup: the empty aux set — no-op, module-doc.)
    let mut wall_time = wall_time;
    let mut boot_offset = boot_offset_in;

    if timespec64_valid_settod(&wall_time) && timespec64_to_ns(&wall_time) > 0 {
        rep.persistent_clock_exists = true;
    } else if timespec64_to_ns(&wall_time) != 0 {
        rep.invalid_persistent_warn = true;
        wall_time = Timespec64::default();
    }

    if timespec64_compare(&wall_time, &boot_offset) < 0 {
        boot_offset = Timespec64::default();
        rep.boot_offset_clamped = true;
    }

    let wall_to_mono = timespec64_sub(&boot_offset, &wall_time);

    // (clock->enable: the jiffies clocksource has NO .enable — the
    // C `if (clock->enable)` skips it.)

    // guard(raw_spinlock_irqsave)(&tk_core.lock) — the payload's
    // lock-state bracket.
    ntp.ntp_init();

    let tks = &mut tkd.shadow_timekeeper;
    tk_setup_internals(tks, clock, clock_now);

    tk_set_xtime(tks, &wall_time);
    tks.raw_sec = 0;

    rep.wtm_consistent = tk_set_wall_to_mono(tks, wall_to_mono);
    // FIDELITY NOTE: the frozen :2054-2104 body carries NO
    // `offs_boot` write — boot_offset feeds ONLY `wall_to_mono`
    // (hence the monotonic base via tk_update_ktime_data);
    // `offs_boot` stays at its zero init (CLOCK_BOOTTIME =
    // monotonic until the suspend eras). No invented leg.

    // Use TK_UPDATE_ALL so the NTP layer picks up the clocksource's
    // cs_tick_adj via ntp_clear() (:2097-2101 comment).
    timekeeping_update_from_shadow(tkd, ntp, TK_UPDATE_ALL);

    rep
}

/// `__timekeeping_advance` (:2608-2670) — the payload supplies the
/// live `tk_clock_read` value. Returns `!!clock_set`.
pub fn timekeeping_advance(
    tkd: &mut TkCore,
    ntp: &mut ntp::NtpData,
    mode: AdvMode,
    clock_now: u64,
) -> bool {
    // guard(raw_spinlock_irqsave)(&tk_core.lock) — payload bracket.
    if tkd.suspended {
        return false;
    }

    let mut clock_set = 0u32;

    let offset = clocksource_delta(
        clock_now,
        tkd.shadow_timekeeper.tkr_mono.cycle_last,
        tkd.shadow_timekeeper.tkr_mono.mask,
        tkd.shadow_timekeeper.tkr_mono.max_raw_delta,
    );
    let orig_offset = offset;

    if offset < tkd.timekeeper.cycle_interval && mode == AdvMode::Tick {
        return false;
    }

    let mut shift = ilog2(offset) as i64 - ilog2(tkd.shadow_timekeeper.cycle_interval) as i64;
    if shift < 0 {
        shift = 0;
    }
    let maxshift = (64i64 - (i64::from(ilog2(ntp.tick_length())) + 1)) - 1;
    if shift > maxshift {
        shift = maxshift;
    }
    // The C's `shift` can pass through 0 to -1 on the final loop
    // exit without the negative shift ever being used (the loop
    // condition exits first); the clamp keeps the Rust shifts
    // defined at every executed use.
    let shift = shift.max(0) as u32;
    let mut shift = shift;
    let mut offset = offset;
    while offset >= tkd.shadow_timekeeper.cycle_interval {
        offset = logarithmic_accumulation(
            &mut tkd.shadow_timekeeper,
            ntp,
            offset,
            shift,
            &mut clock_set,
        );
        if offset < tkd.shadow_timekeeper.cycle_interval << shift {
            shift = shift.wrapping_sub(1);
        }
    }

    let rep = timekeeping_adjust(&mut tkd.shadow_timekeeper, ntp, offset as i64);
    // The `over_adjust_warn`/`mult_overflow` legs land as STATE
    // (the payload gate-asserts both stay false — neither print is
    // reachable on this era's clocks, but a fire is never silent).
    tkd.last_adjust = rep;

    clock_set |= accumulate_nsecs_to_secs(&mut tkd.shadow_timekeeper, ntp);

    if orig_offset != offset {
        tk_update_coarse_nsecs(&mut tkd.shadow_timekeeper);
    }

    timekeeping_update_from_shadow(tkd, ntp, clock_set);

    clock_set != 0
}

/// The `update_wall_time` report.
#[derive(Clone, Copy, Debug, Default)]
pub struct AdvReport {
    /// `timekeeping_advance(TK_ADV_TICK)` returned true → upstream
    /// calls `clock_was_set_delayed()` = `schedule_work`
    /// (hrtimer.c:1018) → the work-ENQUEUED state (the module-doc
    /// deviation: the kworker execution is the workqueue era).
    pub clock_was_set_delayed: bool,
}

/// `update_wall_time` (:2684-2690) — `tk_aux_advance` is the empty
/// aux set (no-op, module-doc deviation).
pub fn update_wall_time(tkd: &mut TkCore, ntp: &mut ntp::NtpData, clock_now: u64) -> AdvReport {
    AdvReport {
        clock_was_set_delayed: timekeeping_advance(tkd, ntp, AdvMode::Tick, clock_now),
    }
}

/// `change_clocksource` (:2328-2361) driven by
/// `timekeeping_notify` (:2230-2252) — the payload runs the
/// `clocksource_done_booting` select and supplies the OLD clock's
/// last live read and the NEW clock's live read (the module-doc
/// read-dispatch deviation); the `new->enable` leg (tsc_cs_enable =
/// `vclocks_set_used(VDSO_CLOCKMODE_TSC)`, tsc.c) is the caller's
/// (its state rides with the framework/era). Returns whether the
/// switch landed (`tk->tkr_mono.clock == clock`, upstream's 0).
pub fn change_clocksource(
    tkd: &mut TkCore,
    ntp: &mut ntp::NtpData,
    new_clock: &Clocksource,
    old_now: u64,
    new_now: u64,
) -> bool {
    // try_module_get / new->enable: caller (both legs are no-ops /
    // era state in the boot subset).
    // scoped_guard(raw_spinlock_irqsave, &tk_core.lock):
    {
        timekeeping_forward_now(&mut tkd.shadow_timekeeper, old_now);
        // old = tks->tkr_mono.clock (identity — the disable leg below
        // needs no action for jiffies: NO .disable).
        tk_setup_internals(&mut tkd.shadow_timekeeper, new_clock, new_now);
        timekeeping_update_from_shadow(tkd, ntp, TK_UPDATE_ALL);
    }
    // tk_aux_update_clocksource: empty aux set, no-op.
    // old->disable: jiffies has none.
    // The caller additionally runs `tick_clock_notify()` — the
    // framework/tick era seam.
    tkd.timekeeper.clock_name == new_clock.name
}

/// `timekeeping_valid_for_hres` (:1953-1966).
#[must_use]
pub fn timekeeping_valid_for_hres(tkd: &TkCore) -> bool {
    tkd.timekeeper.tkr_mono.flags & CLOCK_SOURCE_VALID_FOR_HRES != 0
}

/// `timekeeping_get_ns` — the reader-side leg for a live clock read.
#[must_use]
pub fn timekeeping_get_ns(tkr: &TkReadBase, clock_now: u64) -> u64 {
    timekeeping_cycles_to_ns(tkr, clock_now)
}

/// `ktime_get` (:1017-1033 core-copy leg; the `__ktime_get_fast_ns`
/// fast-path reads the identical `tk_fast_mono` latch state the
/// publish keeps current — module-doc deviation).
#[must_use]
pub fn ktime_get(tkd: &TkCore, clock_now: u64) -> Ktime {
    let tk = &tkd.timekeeper;
    tk.tkr_mono
        .base
        .wrapping_add(timekeeping_get_ns(&tk.tkr_mono, clock_now) as Ktime)
}

/// `ktime_get_with_offset` (:1036-1055, the `offsets[]` table).
#[must_use]
pub fn ktime_get_with_offset(tkd: &TkCore, offs: TkOffset, clock_now: u64) -> Ktime {
    let tk = &tkd.timekeeper;
    let offset = match offs {
        TkOffset::Mono => 0,
        TkOffset::Real => tk.offs_real,
        TkOffset::Boot => tk.offs_boot,
        TkOffset::Tai => tk.offs_tai,
    };
    tk.tkr_mono
        .base
        .wrapping_add(offset)
        .wrapping_add(timekeeping_get_ns(&tk.tkr_mono, clock_now) as Ktime)
}

/// `ktime_get_real_ts64` = with_offset(TK_REALTIME) → timespec.
#[must_use]
pub fn ktime_get_real_ts64(tkd: &TkCore, clock_now: u64) -> Timespec64 {
    ktime_to_timespec64(ktime_get_with_offset(tkd, TkOffset::Real, clock_now))
}

/// `ktime_get_boottime_ts64` (the boot-offset leg: with
/// `offs_boot` state).
#[must_use]
pub fn ktime_get_boottime(tkd: &TkCore, clock_now: u64) -> Ktime {
    ktime_get_with_offset(tkd, TkOffset::Boot, clock_now)
}

/// `ktime_get_raw_ts64` (:931-947).
#[must_use]
pub fn ktime_get_raw_ts64(tkd: &TkCore, clock_now: u64) -> Timespec64 {
    let tk = &tkd.timekeeper;
    let mut ts = Timespec64 {
        sec: tk.raw_sec as i64,
        nsec: 0,
    };
    // timespec64_add_ns — the normalize leg.
    let nsec = timekeeping_get_ns(&tk.tkr_raw, clock_now);
    ts.nsec = nsec as i64;
    set_normalized_timespec64(ts.sec, ts.nsec)
}

/// `tk_xtime` (:225 region — the coarse pair is below; kept for the
/// reader contracts).
#[must_use]
pub fn tk_xtime(tk: &Timekeeper) -> Timespec64 {
    Timespec64 {
        sec: tk.xtime_sec as i64,
        nsec: (tk.tkr_mono.xtime_nsec >> tk.tkr_mono.shift) as i64,
    }
}

/// `tk_xtime_coarse` (the `ktime_get_coarse_real_ts64` basis).
#[must_use]
pub fn tk_xtime_coarse(tk: &Timekeeper) -> Timespec64 {
    Timespec64 {
        sec: tk.xtime_sec as i64,
        nsec: i64::from(tk.coarse_nsec),
    }
}

/// `ktime_get_coarse_real_ts64` (:2949-2959).
#[must_use]
pub fn ktime_get_coarse_real_ts64(tkd: &TkCore) -> Timespec64 {
    tk_xtime_coarse(&tkd.timekeeper)
}

/// `getboottime64` (:2704-2719: `ktime_sub(offs_real, offs_boot)`).
#[must_use]
pub fn getboottime64(tkd: &TkCore) -> Timespec64 {
    let tk = &tkd.timekeeper;
    ktime_to_timespec64(tk.offs_real.wrapping_sub(tk.offs_boot))
}

/// The TIMEKEEPER_CORE identity for the ntp legs (the single-
/// instance deviation; see the module docs).
#[must_use]
pub const fn tk_clock_id() -> u32 {
    0
}
