//! `calc_global_load()` (kernel/sched/loadavg.c:351-381) and the
//! `calc_load` smoothing (include/linux/sched/loadavg.h:29-40) —
//! the `do_timer()` second leg (timekeeping.c:2842).
//!
//! The NO_HZ fold (`calc_load_nohz_read` / `calc_global_nohz`,
//! loadavg.c:202-338) needs per-CPU idle accounting that does
//! not exist in this boot slice; the delta seam is `0` here
//! (recorded absence — the sched idle era). `calc_load_tasks`
//! is only incremented by `calc_global_load_tick` (sched_tick)
//! and the NO_HZ fold, so it stays 0 until the scheduler era;
//! the decay legs are therefore live and host-tested with
//! injected deltas.

use crate::CONFIG_HZ;

/// `FSHIFT` (loadavg.h:18).
pub const FSHIFT: u32 = 11;
/// `FIXED_1` (loadavg.h:19).
pub const FIXED_1: u64 = 1 << FSHIFT;
/// `LOAD_FREQ` (loadavg.h:20): `5 * HZ + 1` (5-second intervals).
pub const LOAD_FREQ: u64 = 5 * CONFIG_HZ as u64 + 1;
/// `EXP_1` (loadavg.h:21): 1/exp(5sec/1min) fixed-point.
pub const EXP_1: u64 = 1884;
/// `EXP_5` (loadavg.h:22).
pub const EXP_5: u64 = 2014;
/// `EXP_15` (loadavg.h:23).
pub const EXP_15: u64 = 2037;

/// `calc_load(load, exp, active)` (loadavg.h:29-40):
/// `a1 = a0 * e + a * (1 - e)` with the `active >= load`
/// rounding bump.
#[must_use]
pub const fn calc_load(load: u64, exp: u64, active: u64) -> u64 {
    let mut newload = load * exp + active * (FIXED_1 - exp);
    if active >= load {
        newload += FIXED_1 - 1;
    }
    newload / FIXED_1
}

/// `calc_load_n(load, exp, active, n)` (loadavg.c: the bulk
/// catch-up for multiple missed LOAD_FREQ intervals):
/// `n` fold of `calc_load` with the exponent raised to `n`.
#[must_use]
pub const fn calc_load_n(load: u64, exp: u64, active: u64, n: u32) -> u64 {
    let mut e = exp;
    let mut i = 1u32;
    while i < n {
        e = e * exp / FIXED_1;
        i += 1;
    }
    calc_load(load, e, active)
}

/// The `calc_global_load` file-scope state (loadavg.c:60-62):
/// `calc_load_tasks` (atomic), `calc_load_update`, `avenrun[3]`.
#[derive(Clone, Copy, Debug)]
pub struct LoadAvgState {
    pub calc_load_tasks: i64,
    pub calc_load_update: u64,
    pub avenrun: [u64; 3],
}

impl LoadAvgState {
    /// The C static init (all zero; `calc_load_update` is
    /// initialized to `jiffies + LOAD_FREQ` by
    /// `sched_init`/`init_sched` — the payload seeds it at
    /// the first `do_timer` via the gate below).
    pub const fn new() -> Self {
        LoadAvgState {
            calc_load_tasks: 0,
            calc_load_update: 0,
            avenrun: [0; 3],
        }
    }
}

impl Default for LoadAvgState {
    fn default() -> Self {
        Self::new()
    }
}

/// `calc_global_load()` (loadavg.c:351-381): every LOAD_FREQ
/// (gated on `time_before(jiffies, sample_window + 10)`),
/// fold the NO_HZ delta into `calc_load_tasks`, decay the
/// three `avenrun` estimates, and advance the window. The
/// `calc_global_nohz()` catch-up is the recorded NO_HZ
/// absence (no per-CPU idle state this era).
pub fn calc_global_load(state: &mut LoadAvgState, jiffies: u64, nohz_delta: i64) {
    let sample_window = state.calc_load_update;
    if crate::time_before(jiffies as i64, (sample_window.wrapping_add(10)) as i64) {
        return;
    }
    if nohz_delta != 0 {
        state.calc_load_tasks = state.calc_load_tasks.wrapping_add(nohz_delta);
    }
    let active: u64 = if state.calc_load_tasks > 0 {
        (state.calc_load_tasks as u64) * FIXED_1
    } else {
        0
    };
    state.avenrun[0] = calc_load(state.avenrun[0], EXP_1, active);
    state.avenrun[1] = calc_load(state.avenrun[1], EXP_5, active);
    state.avenrun[2] = calc_load(state.avenrun[2], EXP_15, active);
    state.calc_load_update = sample_window.wrapping_add(LOAD_FREQ);
    // `calc_global_nohz()` — recorded NO_HZ absence (see the
    // module doc).
}

/// `get_avenrun(loads, offset, shift)` (loadavg.c:73-77).
pub fn get_avenrun(state: &LoadAvgState, offset: u64, shift: i32) -> [u64; 3] {
    let mut loads = [0u64; 3];
    for (i, &a) in state.avenrun.iter().enumerate() {
        loads[i] = if shift >= 0 {
            (a + offset) << shift
        } else {
            (a + offset) >> (-shift as u32)
        };
    }
    loads
}
