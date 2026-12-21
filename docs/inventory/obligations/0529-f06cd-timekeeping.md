  **F.6c LANDED 2026-12-19** (the timekeeping CORE; new crate
  rust/kernel/time/timekeeping {lib,ntp}.rs + the x86-time
  `rtc.rs` module; design docs/design/f6c-timekeeping-tick-notes.md;
  image 0f33611d…, matrix f6c-timekeeping 20/20, evidence
  docs/evidence/f6c-timekeeping-20261219/): the frozen
  kernel/time/timekeeping.c + ntp.c boot subset as REAL state —
  `timekeeping_init` (persistent-clock validation arms incl. the
  pr_warn/clamp legs as live parameters, wall_to_mono landing,
  ntp_init + tk_setup_internals + TK_UPDATE_ALL publish),
  `tk_setup_internals` (mult/shift/cycle_interval/xtime_interval/
  ntp_error_shift/cs_tick_adj derivation + the rebind xtime_nsec
  shift conversion + cs_was_changed_seq), `__timekeeping_advance`
  (TK_ADV_TICK early return, ilog2/maxshift clamp,
  logarithmic_accumulation, timekeeping_adjust incl. the maxadj-warn/
  mult-overflow-bail/nsec-underflow legs, accumulate_nsecs_to_secs +
  second_overflow, tk_update_coarse_nsecs, publish), `update_wall_time`
  (`clock_was_set_delayed` = schedule_work ENQUEUED-state model),
  `timekeeping_forward_now` (max_cycles chunking) +
  `change_clocksource`/`timekeeping_notify` (forward-old + rebase-
  new + TK_UPDATE_ALL), readers (ktime_get/with_offset/raw/coarse/
  boottime/real/getboottime64/valid_for_hres) + the tk_fast latch
  publish; `NtpData` boot subset (ntp_clear/ntp_update_frequency/
  second_overflow leap TIME_/STA_ machine + the time_adjust drain
  trio + offset_chunk); the x86 RTC read (mach_get_cmos_time →
  mc146818_get_time → mc146818_avoid_UIP over the 0x70/0x71 pair,
  RTC_ALWAYS_BCD decode, ACPI-century/year≤69/mon-- legs, mktime64).
  TICK SEAM: `tick_periodic`'s tick-common.c:99 `update_wall_time()`
  is now a REAL callback (the RECORDED obligation at
  rust/kernel/time/tick/src/lib.rs retired; the tick_setup_tests
  WALL_UPDATES cell pins once-per-tick firing). PAYLOAD WIRING:
  F6C_TK/F6C_NTP statics; the L115 window runs the REAL
  timekeeping_init (RTC wall via the payload RtcPio + PIT udelay,
  boot_offset = ns_to_timespec64(local_clock()), jiffies bind at the
  live counter read, geometry gates re-earning the 16 host cells'
  pins LIVE: mult 256_000_000 shift 8 cycle_interval 1); the
  done_booting L258 window runs the framework switch AND the
  timekeeping change_clocksource leg (tsc-early slot rebase at
  rdtsc, forward consuming jiffies, IF-save/restore bracket — C
  `if (curr != best && !timekeeping_notify(best))` order, print
  after); f6c_ticker_read dispatch (jiffies pre-switch / rdtsc
  post); the per-tick era-exactness gate (ntp_error EXACTLY 0 +
  multiplier pinned — both boot clocks are exact);
  f7c_ktime_get/f7c_valid_for_hres rewired from frozen placeholders
  to the live timekeeper. Gates: host workspace 767/0 (743 + 16
  timekeeping + 8 rtc); tick/timekeeping/x86-time clippy 0; payload
  clippy EXACTLY the 8 pre-existing sites. STILL TRACKED (never
  faked): clock_was_set kworker EXECUTION (enqueued bit modeled),
  tsc_cs_enable vclocks leg (vdso era), adjtimex/syscall NTP inputs
  (boot subset: no STA_* writers exist yet), the suspend/resume +
  pvclock/vsyscall actuation, timekeeping_inject_sleeptime, the aux
  timekeepers (empty set), mach_set_cmos_time/mc146818_set_time
  (sync_hw_clock work era), update_process_times + profile_tick
  (unchanged), and the F.7c list's remaining legs.
  **F.6d LANDED 2026-12-19** (sched_clock/cyc2ns + real printk
  timestamps; final image 5593f35d…, matrix f6d-e 20/20 (code-
  identical earlier build c7e23d72… passed f6d-c 20/20), evidence
  docs/evidence/f6d-sched-clock-ts-20261219/): the tsc crate gained
  `SchedClock` (boot-CPU `struct cyc2ns` tsc.c:63-66 + `__use_tsc`
  :52, the seqcount_latch boot-era degeneration: both copies equal,
  read index 0), `Cyc2nsData` (asm/timer.h:28-33), `mul_u64_u32_shr`
  int128 form (+ split-half cross-check test), `__set_cyc2ns_scale`
  :149-187 (clocks_calc_mult_shift + shift==32→31 clamp :171-175 +
  the continuity offset), `cyc2ns_init_boot_cpu` :205-211,
  `native_sched_clock` :237-257 (the `__use_tsc` branch + jiffies
  fallback = 0 pre-tick, INITIAL_JIFFIES jiffies.h:316/timer.c:61);
  +7 host tests (crate 17). PAYLOAD: F6D_SCHED/F6D_JIFFIES_64
  statics (jiffies link-time init at the rust_main head); record()
  grabs `ts_nsec = local_clock()` at ENTRY (printk.c:2290-2296) →
  vprintk_store stores it (:2371) — the F.2 tracked tail "per-
  message local_clock timestamps" CLOSED, the boot-log ts column is
  genuine TSC ns from the enable epoch (golden's own L33 boundary);
  era-1's tsc_enable_sched_clock :1492-1501 legs LIVE (loops_per_
  jiffy :1494 + cyc2ns init at a live rdtsc sample + `__use_tsc`
  enable; use_tsc_delay's key stays tracked — no delay consumer
  yet); era-2 lpj_fine :1547 own leg. TS-COLUMN CONTRACT (defined
  here; measured-quantity class, never cross-side byte-compared):
  compare_boot [6] gates the exact `[    0.000000] ` prefix on the
  pre-enable golden-subset window BOTH sides; check_rcu_window [18]
  per-side zero-through-era-1-pair / never-zero-again / boot-CPU
  monotonic (golden-validated ×4 geometries). B-F6D-1 sentinel
  (printk.time=/notsc cmdlines + pv-platform): the golden-runner
  CPUID identity Pinned by live probe (matrix VMs are QEMU TCG:
  base leaf 0x40000001, "TCGTCGTCGTCG", features 0 — the golden's
  own boot proves the native sched clock there); any other
  signature (KVM kvmclock replaces native_sched_clock, kvmclock.c:
  116-121) or nonzero TCG features = fail-loud. FLAKE CLASS
  DOCUMENTED: quick-PIT convergence is a measurement — the golden
  C flakes 6/10 on this runner (evidence flake-rate dirs), the
  payload 1/10 (frozen-gate fidelity line-verified; the C `d1`
  pinning carries a first-window preemption forever); tools/tests/
  run_matrix.sh is now versioned with the bounded pit-fail retry
  policy (other sentinels = no retry). F.6d DEFERRED, tracked:
  `sched_clock_running` scd/gtod clamp layer (clock.c:269-300 +
  sched_clock_init/tick transitions — needs ticks, F.7 era),
  secondary-CPU cyc2ns tables (cyc2ns_init_secondary_cpus) + CPU-
  hotplug/PM-frequency re-scales (set_cyc2ns_scale cpumask legs —
  math shared, pinned by the continuity test), and the
  use_tsc_delay key consumer (delay era).
