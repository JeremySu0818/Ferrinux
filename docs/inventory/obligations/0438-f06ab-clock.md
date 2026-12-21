- **F.6 — timekeeping/HPET/clocksource + timers** (rust/kernel/time):
  registration framework, jiffies tick, HPET device (live facts
  already preserved) — the M-B.41-F cluster re-earned.
  **F.6a LANDED 2026-12-19** (clocksource FRAMEWORK + registry;
  image e5996f9e…, matrix f6a-a 20/20, evidence
  docs/evidence/f6a-clocksource-framework-20261219/):
  `rust/kernel/time/clocksource/src/{framework,jiffies,devices}.rs`
  — the C registry state machine (clocksource_enqueue :1205-1218
  DESC-rating/ties-registration-order; __clocksource_register_scale
  :1303-1340; __clocksource_update_freq_scale :1226-1284 with the
  sec clamp + overflow loop + the update_max_deferment RE-DERIVATION
  of max_cycles (the jiffies-family .max_cycles=10 initializer never
  prints); enqueue_watchdog :705-718; select_watchdog :720-764;
  find_best :1085-1107 NULL-pre-finished_booting SILENT gate;
  __clocksource_select :1111-1160; done_booting :1187-1200 with the
  `curr = clocksource_default_clock()` assignment;
  __clocksource_suspend_select :840-858; jiffies.c:32-99 family
  incl. the register_refined_jiffies PIT mult leg; hpet.c:852-859/
  :1085; acpi_pm.c:96-104) — framework.rs 11 host tests incl. the
  golden cross-checks (jiffies/hpet@100MHz/acpi_pm/refined line
  values) + the enqueue-tie + silent-select + watchdog=hpet +
  suspend-None + duplicate-name fail-loud gates. PAYLOAD REWIRE:
  F6A_CS_REGISTRY .data static; the M-B.24 jiffies, M-B.29 hpet and
  M-B.42-F acpi_pm print sites became framework TRANSITIONS whose
  CsEvents render the (byte-identical) lines; registry STATE gates
  at the hpet window (watchdog=250, wd_list empty, VALID_FOR_HRES)
  + the M-B.41-F window (list_len 3, curr/suspend None, not yet
  finished). COVERAGE GAP CLOSED: the refined-jiffies line (golden
  L83) now emits from the REAL setup_arch-era registration
  (register_refined_jiffies(PIT_TICK_RATE) replayed at the M-B.9
  zone-window head — the earliest golden-aligned stream position;
  mult 255961088 = the hand-derived C-formula value).
  DEFERRED, tracked: (a) DONE BY F.6b (below); (b) the timer-arm legs
  of clocksource_start_watchdog (timer era F.7); (c) the
  override_name leg stays payload-sentinel-gated (B-41-1); (d) the
  suspend-clocksource pr_warn leg unreachable (no NONSTOP source).
  **F.6b LANDED 2026-12-19** (the TSC eras; image 391e829c…, matrix
  f6b-a 20/20, evidence docs/evidence/f6b-tsc-era-20261219/):
  `rust/arch/x86/kernel/tsc/src/lib.rs` + 10 host tests — the frozen
  v7.3.9 era chain (tsc.c + tsc_msr.c + tsc_sync.c:157 +
  init/calibrate.c + the setup.c:1021/time.c:83/main.c:1166-1169
  call-graph correction: tsc_init is NOT a device_initcall in this
  baseline — it runs in x86_late_time_init, matching the golden
  stream ..TIMER<tsc-early<delay<iTLB): quick_pit_calibrate
  :556-647 (full protocol: gate, 0xb0 mode, 0xffff preload,
  pit_verify_msb/pit_expect_msb 50000-bound, fail-fast
  extrapolation, 500 ppm gate, serialization recheck,
  MAX_QUICK_PIT_ITERATIONS=233);
  cpu_khz_from_cpuid :726-742 + cpu_khz_from_msr tsc_msr.c:154-160
  VFM table (frozen intel-family.h values) + native_calibrate_tsc
  :649-724 (leaf-0x15 ratio, SKL 0x16 fallback, Denverton pin);
  determine_cpu_tsc_frequencies sanity block :1442-1490;
  get_loops_per_jiffy/bogo_split; check_system_tsc_reliable
  :1218-1248 (the v7.3.9 correction: the QUAD calls
  tsc_disable_clocksource_watchdog — flag-clear ONLY, never sets
  tsc_clocksource_reliable); unsynchronized_tsc :1254-1282;
  tsc_early_flags/clocksource_tsc_early :1155-1168 (299, mask64,
  vdso TSC). The golden L127 registration reproduces max_cycles
  0x6a4510955e7 / max_idle_ns 881590788554 BYTE-EXACT at the golden
  host's 3686233 kHz (first exercise of the mask64 sec-600 clamp +
  clocks_calc_max_nsecs overflow-bound branch). PAYLOAD: three LIVE
  eras — era 1 tsc_early_era (CPUID identity + gates, quick PIT over
  real port I/O + rdtsc, golden L31-32 pair); era 2 tsc_init_era
  (live feature words, the framework tsc-early registration whose
  Registration event renders L127, watchdog/list state gates, the
  detect_art/TSC_ADJUST/ART sentinels); era 3 calibrate_delay_era
  (lpj_fine skipped leg → L128). M-B.41-F SWITCH MIGRATION (08
  item (a) CLOSED): the Switched-to print is now the framework
  done_booting() transition (curr=jiffies → select → tsc-early 299,
  byte-identical line, gates list_len 4 + wd_list 1 +
  watchdog_running true, must_verify-conditional); M-B.42-F gate
  list_len 5 + curr/finished. CHECKER MIGRATION (never weakened):
  check_rcu_window modeled sequence 40→42 (the two host-measured
  lines STRUCTURAL — shape + bogo/lpj formula + lpj==detected-kHz
  cross-checks per side; the byte-exact golden-constants contract
  lives in the tsc crate host test); new check [17] for the era-1
  pair. The matrix boots calibrate 3686.274 MHz LIVE vs golden-host
  3686.233 (11 ppm — measured quantities, the documented
  structural-comparison class).
  F.6b DEFERRED, tracked: the clocksource_tsc_early/tsc runtime legs
  (enable/resume/mark_unstable/tick_stable), the tsc clocksource
  read path (re-anchored to the F.7 timekeeping/tick era — a read
  function has no in-model consumer until timekeeping lands; its
  registration `clocksource_tsc` is genuinely golden-absent),
  TSC sync (check_tsc_sync_targets/ART consumers, tsc_async_resets),
  the nonzero TSC_ADJUST bootval bookkeeping (B-F6B-1 sentinel until
  the sync era), the multi-package topology walk (pinned 1 —
  recorded VM pin), the UV/SNP legs (recorded false), and the
  "clocksource: tsc:" line (init_tsc_clocksource: ABSENT from every
  golden — !TSC_KNOWN_FREQ → delayed work; genuinely absent, not a
  gap).
