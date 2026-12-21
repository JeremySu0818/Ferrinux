# `calc_global_load` (the `do_timer` second leg)

Unit id `loadavg`. Image `33425930…`
(`dist/build-record-loadavg.json`).

## What landed

`time-timer::loadavg` (kernel/sched/loadavg.c:351-381 +
include/linux/sched/loadavg.h:29-40):

- `calc_load` / `calc_load_n` (the fixed-point exponential
  smoothing with the `active >= load` rounding bump).
- `LoadAvgState` (`calc_load_tasks` / `calc_load_update` /
  `avenrun[3]`) + `calc_global_load`: the 10-tick gate, the
  NO_HZ-delta fold, the three EXP decays, the LOAD_FREQ
  window advance.
- `get_avenrun` (offset/shift scaling).
- `do_timer` now calls `calc_global_load` after the jiffies
  increment, seeding `calc_load_update = jiffies +
  LOAD_FREQ` on the first call (the `init_sched` value).

## Verification

- Host cells (`time-timer/tests/loadavg_cells.rs`, 5/5):
  smoothing arithmetic, `calc_load_n` exponent powering,
  the gate/window advance, the delta fold + zero clamp,
  `get_avenrun` scaling.
- Payload gate in `f7c_timer_irq_works`: the load window
  is seeded and `avenrun` stays zero (no tasks this era).
- Matrix: `loadavg pass=20 fail=0 (of 20)`; workspace
  tests green; `time-timer` clippy-clean.

## Recorded absences

The NO_HZ idle accounting (`calc_load_nohz_read`'s per-CPU
`calc_load_noidle` state and `calc_global_nohz`'s bulk
catch-up — the delta seam is 0 until the scheduler idle
era) and `calc_global_load_tick` (sched_tick's per-RQ
fold, which feeds `calc_load_tasks`).
