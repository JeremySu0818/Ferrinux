# F.6c design note — the timekeeping core + the live-tick era (pinned v7.3.9)

Derived 2026-12-19 from the pinned tree (`/home/jeremy/ferrinux-ref/linux`,
`d88db0afbbce`); all cites line-verified this day. Complements
docs/inventory/08 (F.6 entry; the `tick_periodic` RECORDED obligations
landed here, the scheduler-era ones stay tracked).

Goal: land `kernel/time/timekeeping.c` as the live core the F.7c tick
stream already drives. Today `tick_periodic` (rust/kernel/time/tick,
tick-common.c:86-104 port) runs `do_timer(1)` but its
`update_wall_time()` leg (tick-common.c:99) is a RECORDED OBLIGATION;
the clocksource runtime READ legs were deferred at F.6b "a read
function has no in-model consumer until timekeeping lands" — timekeeping
IS that consumer.

## start_kernel positions (init/main.c)

    workqueue_init_early()   :1093   (payload: NOT live — see BOUNDARIES)
    rcu_init()               :1095
    tick_init()              :1108   (tick crate tick_init — broadcast
                                      init legs present; `tick_nohz_init`
                                      NO_HZ full state = recorded, the
                                      nohz objects are a tracked era)
    hrtimers_init()          :1112   (tracked era — see BOUNDARIES)
    softirq_init()           :1113   (tasklets — payload softirq crate
                                      covers the raise/pending legs)
    timekeeping_init()       :1115   THIS UNIT (new)
    time_init()              :1116   LIVE since F.7c (hpet_time_init)

Placement in the payload boot stream: immediately BEFORE the
`hpet_time_init` era block (F.7c), i.e. the `tk_core` state exists and
`time_keeper_init` gates run while the F.7c window sequence executes;
the first REAL advances begin with the first live ticks (check_timer's
`timer_irq_works` sti era).

## The clock chain timeline (decides what every early tick does)

1. `timekeeping_init` binds `clock = clocksource_default_clock()` —
   the JIFFIES clock (jiffies.c; `.read = jiffies_read` returns 0).
   Every `clocksource_delta` until a switch is 0 →
   `__timekeeping_advance` returns early on `offset < cycle_interval`
   (timekeeping.c:~2150 `if (offset < real_tk->cycle_interval && mode
   == TK_ADV_TICK) return false`) — ZERO accumulation. The payload
   models the jiffies clock's zero-read exactly.
2. The F.6a framework `done_booting` transition (M-B.41-F window)
   selects `tsc-early` — that switch must ALSO drive
   `timekeeping_clocksource`-equivalent state (the framework-side leg
   `__clocksource_select`→`timekeeping_notify`/`ktime_reporter` chain:
   at the select point upstream runs `tkx->tk_clock_set`/
   `timekeeping_update_from_shadow(TK_CLOCK_WAS_SET)`; derive the exact
   `clocksource_enqueue_watchdog/_select` → `timekeeping_notify` call
   edge from clocksource.c:1111-1160 + timekeeping.c:2245
   `timekeeping_update_from_shadow(&tk_core, TK_CLOCK_WAS_SET)` at the
   tick-stable leg during implementation).
3. From the switch on, every tick's `update_wall_time()` accumulates
   over the REAL `rdtsc` delta. tsc-early `.read` = the F.6b-retired
   tsc read path — re-anchored HERE (read_tsc masked by
   `tkr_mono.mask`, the tsc crate's cyc2ns NOT involved — the
   clocksource math uses tkr_mono mult/shift from
   `tk_setup_internals`).

## v7.3.9 architecture facts that shape the port

- **Shadow-timekeeper design**: `tk_core` = `tk_data` {timekeeper,
  shadow_timekeeper, seq, lock}; all mutation happens on
  `shadow_timekeeper`, published by `timekeeping_update_from_shadow`
  (:817-860): seqcount write, `tk_update_leap_state`,
  `tk_update_ktime_data` (base_offsets → offs_real/raw/boot/tai),
  `tk->tkr_mono.base_real`, `tk_update_ns_to_cyc` (publish to the real
  timekeeper), `update_vsyscall`, `update_pvclock_gtod`,
  `update_fast_timekeeper(&tkr_mono/&tkr_raw)` (the tk_fast latch the
  ktime fast readers consume), `clock_was_set_seq++` on CLOCK_SET.
  Boot-era reduction: no readers can interleave (single CPU,
  interrupt-driven writers only — the seqcount + spinlock are modeled
  as the payload's existing single-owner pattern + STATE gates;
  recorded representation note).
- **`clock_was_set_delayed` is NOT a softirq in this baseline**:
  hrtimer.c `clock_was_set_delayed()` = `schedule_work(&hrtimer_work)`
  (the CLOCK_WATCHDOG_SOFTIRQ of older kernels is GONE — grep-verified
  absent). `clock_was_set` (:978) takes the
  `!hrtimer_highres_enabled() && !tick_nohz_is_active()` fast arm →
  `timerfd_clock_was_set()` (empty list no-op) until the hres switch.
- **Legacy HPET ch0 advertises ONESHOT | PERIODIC** (hpet.c:412 sets
  ONESHOT in `hpet_init_clockevent`; :459 the legacy hack ADDS
  PERIODIC). Golden therefore switches the BOOT CPU tick device to
  oneshot + hrtimer-hres during boot (`hrtimer_run_pending` via
  `run_local_timers` inside `update_process_times`, per
  tick-common.c:118-120 comment). NOTHING observable in the pinned
  golden windows depends on it (no log line, and the 1 ms tick stream
  is identical either way) → classified DIVERGENT-TRACKED below.
- `update_wall_time()` = `timekeeping_advance(TK_ADV_TICK)` under
  `tk_core.lock`; `__timekeeping_advance`: `clocksource_delta` →
  `ilog2` shift clamp (`maxshift = 64 - ilog2(ntp_tick_length) - 1`) →
  `logarithmic_accumulation` loop (per-interval:
  `tk_forward_cycle_last`, xtime_nsec accumulation with
  `accumulate_nsecs_to_secs` second-roll → `clock_set`, base_real,
  `tk_xtime` bump, `tk_update_coarse_nsecs`, NTP `clock_set` legs) →
  `timekeeping_adjust` (NTP error accumulation + mult adjust) →
  final `accumulate_nsecs_to_secs` → `tk_update_coarse_nsecs` (only
  when time accumulated) → publish.

## Scope (what LANDS)

1. **New crate `rust/kernel/time/timekeeping`** (`kernel/time/
   timekeeping.c`): `Timekeeper` (7.3.9 fields the legs touch:
   tkr_mono/tkr_raw {cycle_last, mask, mult, shift, clock-ref},
   xtime_sec, xtime_nsec, base/nsec/base_real, raw_sec,
   wall_to_mono, offs_real/raw/boot/tai, base_offsets subset,
   tki/mult_orig/mult (adjust), cycle_interval, xtime_interval,
   xtime_remainder, ntp_error, clock_valid/id), `TkCore` (timekeeper +
   shadow + was-set seq), `tkd_basic_setup`, `timekeeping_init`,
   `tk_setup_internals` (:cycle_interval = clock->mult scaled,
   xtime_interval, `cycle_last = clock->read masked`),
   `timekeeping_advance`/`__timekeeping_advance` + `
   logarithmic_accumulation` + `timekeeping_adjust` +
   `accumulate_nsecs_to_secs` + `tk_update_coarse_nsecs` +
   `timekeeping_update_from_shadow` (publish, boot-era reduction of
   vsyscall/pvclock/fast-latch to explicit state fields + gates),
   the readers: `ktime_get`, `ktime_get_with_offset`,
   `ktime_get_coarse_real_ts64`, `ktime_get_raw`,
   `ktime_get_boottime` (the accessors' consumers arrive with F.6d-
   era+; they are the state contract here).
2. **NTP boot subset** (`kernel/time/ntp.c` reduced): `ntp_init`,
   `ntp_tick_length(tkid)` for the boot status (STA_UNSYNC, freq 0 →
   the constant `TICK_LENGTH` derivation), `ntp_clear`, the
   `timekeeping_adjust` error state machine (time_next_epoch/
   boot_error/shift_adj/interval legs reachable EVERY tick),
   `time_max_idle`/`ntp_pie_factor` legs as read at
   `accumulate_nsecs_to_secs`/watchdog. adjtimex/settimeofday/
   STA_* transitions: explicit out-of-model sentinels (never reached
   on golden boot).
3. **Persistent clock (x86 RTC)**: `read_persistent_clock64` port of
   arch/x86/kernel/rtc.c:108 (CMOS 0x70/0x71 index arithmetic, BCD
   decode, UIP busy-wait, the validation legs) — LIVE port I/O,
   `persistent_clock_exists = true`, `wall_time` = host wall (a
   MEASURED value — gates compare PROTOCOL/shape, never the time
   itself; the `timespec64_valid_settod` + negative-delta clamp legs
   per timekeeping.c:2064-2080); `boot_offset =
   ns_to_timespec64(local_clock())` = the F.6d sched_clock crate;
   `wall_to_mono = boot_offset − wall_time`.
4. **Clocksource framework wiring**: the `CsDriver` slots gain the
   runtime READ leg (jiffies → constant 0; tsc-early → the re-anchored
   `read_tsc` (rdtsc, masked; the F.6b tsc crate leg)); the F.6a
   `done_booting`/select transition additionally drives the
   timekeeping clock-swap legs (cycle_last rebase +
   TK_CLOCK_WAS_SET publish).
5. **tick integration**: `tick_periodic`'s `update_wall_time()` leg
   becomes the crate call (the recorded-obligation comment retires);
   the first second-boundary `clock_set` → `clock_was_set_delayed()`
   = the workqueue ENQUEUE state (see BOUNDARIES). The payload
   existing softirq pending sentinel is UNAFFECTED (no softirq on
   this path in 7.3.9).
6. **`update_wall_time` boot gates (payload, state)**: tk state after
   init (cycle_interval/xtime_interval/mult/shift exact-derivation
   gate from the LIVE tsc-early registration values; wall_to_mono
   consistency `wall + w2m == boot`), post-window: `xtime` advanced
   ≈ tick-count × TICK_NSEC (TOLERANCE-gated measured pair vs jiffies
   — same class as the F.6b bogo comparison), `monotonic.base`
   monotonic-increasing across windows, coarse-vs-fine consistency,
   offs_boot stability. Loud sentinels per leg.

## BOUNDARIES (explicit out-of-model, NEVER faked, NO observable
golden-window output in the pinned baseline — each RE-VERIFIED at
implementation against the window checkers)

- **hrtimer objects + hres/oneshot switch + TIMER_SOFTIRQ**: golden
  switches the tick device to oneshot+hres mid-boot; the payload keeps
  the PERIODIC device state. Divergent internal state with zero
  log/tick-stream delta on this family (verified: every matrix run so
  far ran the identical byte stream under live periodic ticks). The
  switch itself (tick_switch_to_oneshot/hrtimer_switch_to_hres/
  hrtimer_bases) lands with the hrtimer/timer-wheel unit.
- **`clock_was_set_delayed` → `schedule_work`**: workqueue_init_early
  is not live in the payload; the leg is modeled as the work-
  ENQUEUED state flag, kworker execution is the kthread era (the
  enqueue itself is the honest full extent of the boot-era state).
- **`update_process_times` + `scheduler_tick` + `profile_tick` +
  `run_local_timers`/`hrtimer_run_queues`** (tick-common.c:101-102):
  stay RECORDED obligations (scheduler + timer-wheel eras). No pinned
  window prints them; the `__do_softirq` body + SCHED_SOFTIRQ land
  with the scheduler.
- **vsyscall/pvclock-gtod publish**: state fields + gates (no user
  mappings exist in the payload yet — the vsyscall/pvclock surfaces
  land with their consumer eras).
- **tk_aux / aux timekeepers** (`tk_aux_advance`, `tk_aux_setup`): the
  aux set is EMPTY at this pin's boot era (no ptp/aux registration
  runs pre-initcall) — modeled empty, never faked.
- **timekeeping suspend/resume, settimeofday, adjtime, leap,
  hrtimer_interrupt**: unreachable; sentinel-gated only if a leg
  reaches them.

## Verification

- Host cells (new `rust/kernel/time/timekeeping/tests/`): the
  accumulation math against synthetic clock deltas (per-interval
  xtime_nsec roll + second-boundary clock_set; the ilog2 shift clamp;
  the cycle_interval/xtime_interval derivation for tsc-early's LIVE
  mult/shift (3686233 kHz class) and for jiffies; RTC BCD decode +
  UIP fixtures; NTP tick_length + boot_error/time_next_epoch state
  machine over a synthetic 1 ms tick sequence; readers
  (ktime_get/with_offset/coarse consistency; offs_real/raw/boot from
  a fixed wall_to_mono; `clocksource_delta` wrap + mask).
- Payload: `tk` state gates at the init point + the post-window
  measured-pair gates; matrix re-earned 20/20; golden stream
  unchanged (the era adds ZERO new lines — the whole unit is state).
