//! calc_global_load host cells (kernel/sched/loadavg.c):
//! the 10-tick gate, the LOAD_FREQ window advance, the
//! nohz-delta fold, and the EXP decay arithmetic.

use time_timer::loadavg::{self, LoadAvgState, EXP_1, EXP_15, EXP_5, FIXED_1, LOAD_FREQ};

#[test]
fn calc_load_decay_matches_upstream_arithmetic() {
    // load 0, active 0 -> 0.
    assert_eq!(loadavg::calc_load(0, EXP_1, 0), 0);
    // Steady state: load == active (fixed-point) stays.
    assert_eq!(loadavg::calc_load(FIXED_1, EXP_1, FIXED_1), FIXED_1);
    // load 0, active FIXED_1: newload = FIXED_1 * (FIXED_1 -
    // EXP_1), plus the active>=load bump (FIXED_1-1) -> /FIXED_1.
    let expect = (FIXED_1 * (FIXED_1 - EXP_1)).div_ceil(FIXED_1);
    assert_eq!(loadavg::calc_load(0, EXP_1, FIXED_1), expect);
    // Monotone decay toward 0 with no active load.
    let mut v = 10 * FIXED_1;
    for _ in 0..10 {
        let next = loadavg::calc_load(v, EXP_1, 0);
        assert!(next < v);
        v = next;
    }
}

#[test]
fn calc_load_n_powers_the_exponent() {
    // n=1 is exactly calc_load.
    assert_eq!(
        loadavg::calc_load_n(100 * FIXED_1, EXP_1, 0, 1),
        loadavg::calc_load(100 * FIXED_1, EXP_1, 0)
    );
    // n=2 decays strictly more than n=1.
    assert!(
        loadavg::calc_load_n(100 * FIXED_1, EXP_1, 0, 2)
            < loadavg::calc_load_n(100 * FIXED_1, EXP_1, 0, 1)
    );
}

#[test]
fn gate_blocks_until_ten_ticks_past_window() {
    let mut st = LoadAvgState::new();
    st.calc_load_update = 1000;
    st.avenrun[0] = 10 * FIXED_1;
    // jiffies < 1000 + 10 -> no-op.
    loadavg::calc_global_load(&mut st, 1009, 0);
    assert_eq!(st.calc_load_update, 1000);
    assert_eq!(st.avenrun[0], 10 * FIXED_1);
    // At 1010 the sample runs and the window advances.
    loadavg::calc_global_load(&mut st, 1010, 0);
    assert_eq!(st.calc_load_update, 1000 + LOAD_FREQ);
    assert_eq!(st.avenrun[0], loadavg::calc_load(10 * FIXED_1, EXP_1, 0));
    assert_eq!(st.avenrun[1], loadavg::calc_load(0, EXP_5, 0));
    assert_eq!(st.avenrun[2], loadavg::calc_load(0, EXP_15, 0));
}

#[test]
fn nohz_delta_folds_into_tasks_and_active() {
    let mut st = LoadAvgState::new();
    st.calc_load_update = 0;
    loadavg::calc_global_load(&mut st, 10, 3);
    assert_eq!(st.calc_load_tasks, 3);
    // active = 3 * FIXED_1; avenrun[0] rises from 0.
    assert_eq!(
        st.avenrun[0],
        loadavg::calc_load(0, EXP_1, 3 * FIXED_1)
    );
    // A negative fold below zero clamps active to 0.
    let before = st.avenrun[0];
    loadavg::calc_global_load(&mut st, 10 + LOAD_FREQ, -5);
    assert_eq!(st.calc_load_tasks, -2);
    assert_eq!(st.avenrun[0], loadavg::calc_load(before, EXP_1, 0));
}

#[test]
fn get_avenrun_scales_and_shifts() {
    let mut st = LoadAvgState::new();
    st.avenrun = [FIXED_1, 2 * FIXED_1, 3 * FIXED_1];
    assert_eq!(loadavg::get_avenrun(&st, 0, 0), [FIXED_1, 2 * FIXED_1, 3 * FIXED_1]);
    assert_eq!(loadavg::get_avenrun(&st, FIXED_1, 0), [2 * FIXED_1, 3 * FIXED_1, 4 * FIXED_1]);
    assert_eq!(loadavg::get_avenrun(&st, 0, 1), [2 * FIXED_1, 4 * FIXED_1, 6 * FIXED_1]);
    assert_eq!(loadavg::get_avenrun(&st, 0, -1), [FIXED_1 / 2, FIXED_1, 3 * FIXED_1 / 2]);
}
