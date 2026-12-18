# F.6a — clocksource FRAMEWORK + registry (LANDED 2026-12-19)

Functional obligation: docs/inventory/08 F.6 (the clocksource
registration/selection framework — the M-B.24/M-B.29/M-B.41-F/
M-B.42-F clocksource print sites become REAL registry transitions;
the refined-jiffies coverage gap closes from the functional path).

## Scope (frozen tree v7.3.9 `d88db0afbbce`, cites line-verified)

`rust/kernel/time/clocksource/src/`:

- `framework.rs` — the C file-static registry state machine:
  `clocksource_enqueue` (:1205-1218, DESC rating, ties keep
  registration order), `__clocksource_register_scale` (:1303-1340),
  `__clocksource_update_freq_scale` (:1226-1284 — sec clamp,
  `clocks_calc_mult_shift`, freq_khz, maxadj overflow loop, the
  `clocksource_update_max_deferment` (:1069-1073) RE-DERIVATION of
  max_cycles+max_idle_ns — the jiffies-family `.max_cycles = 10`
  initializer never prints), `clocksource_enqueue_watchdog`
  (:705-718), `clocksource_select_watchdog` (:720-764 + the
  start_watchdog STATE bits, timer arm deferred to the F.7 timer
  era), `clocksource_find_best` (:1085-1107, NULL pre-
  finished_booting = the silent-registration gate),
  `__clocksource_select` (:1111-1160, print-before-curr assignment
  :1157), `clocksource_done_booting` (:1187-1200 including the
  `curr_clocksource = clocksource_default_clock()` assignment),
  `__clocksource_suspend_select` (:840-858), `CsName`/`Clocksource`/
  `CsEvent` carriers (crate = logic, payload = ConsoleOut).
- `jiffies.rs` — `clocksource_jiffies` (jiffies.c:32-40, NO flags —
  the golden-proven watchdog ineligibility), `clocksource_default_clock`
  lazy one-shot (:63-71), `register_refined_jiffies` PIT mult leg
  (:75-99, mult 255_961_088 at PIT_TICK_RATE=1193182/HZ=1000).
- `devices.rs` — `clocksource_hpet` (arch/x86/kernel/hpet.c:852-859),
  `clocksource_acpi_pm` (drivers/clocksource/acpi_pm.c:96-104,
  suspend/resume present, NONSTOP absent), PMTMR_TICKS_PER_SEC.

Payload (`rust/arch/x86/kernel/kernel-x86-64/src/main.rs`):
`F6A_CS_REGISTRY` .data static + `render_cs_event` (the :1280-1281
registration printer + the :1157 Switched-to printer) + sentinel
B-F6A-1 (`panic_model_cs_registry`). Site rewires:

| site | transition | golden line |
| --- | --- | --- |
| M-B.9 zone-cluster head | refined-jiffies register (setup_arch replay, earliest golden-aligned position; L83) | L83 |
| M-B.24 mid window | `clocksource_default_clock` (lazy jiffies, timekeeping.c:2081) | L115/120 |
| M-B.29 apic/hpet window | `register_hz(hpet, 100 MHz live)` | L119/124 |
| M-B.41-F level-5 tail | registry STATE gate (list=3, watchdog=hpet 250, wd_list/curr/suspend empty, not finished) | (gate only) |
| M-B.42-F leg 3 | `register_hz(acpi_pm, 3579545)` | L268 |

The Switched-to line at M-B.41-F REMAINS the ratings model (tracked):
done_booting()-driven selection needs the tsc-early registration,
which requires the live TSC frequency (F.6b — rdtsc + PIT/CPUID
calibration era). Legacy drift gates migrated to registry-SLOT
reads (`slot_view` mult/shift/maxadj + event values), none weakened.

## Verification runs (image sha256 e5996f9ecb7d2a373dd4aeed962d102217e0f418e6764d5696d722f1c308f604)

- `cargo test -p clocksource`: 19 (8 M-B.24-era pins + 11 F.6a
  framework tests: golden cross-checks framework-vs-legacy-vs-golden
  for jiffies/refined/hpet@100 MHz/acpi_pm, enqueue tie order,
  silent-registration-until-done_booting, done_booting jiffies-only
  never-switches, watchdog=hpet + VALID_FOR_HRES flag transitions,
  suspend NONSTOP-only selection, default_clock lazy one-shot,
  duplicate-name fail-loud ×2, tsc-early structural invariants).
- Workspace: **583/0** (572 baseline + 11 new).
- clippy: clocksource crate **0** (lib+all-targets); payload clippy
  exactly the **8**-baseline (the 4 transient `map_or` lints were
  rewritten to `is_none_or`/`is_some_and` before the final build);
  buddy 0; e820 11 / bootparam 1 / decompress-gz 7 baselines
  untouched (crates unmodified).
- boot matrix `f6a-a` (this dir: `matrix-f6a-a/cmp-*.txt` verdicts,
  `logs/*.log` raw boots): **20/20** — 4 configs × (protocol compare
  + check_meminfo + check_zonemap + check_rcu_window +
  check_cmdline_logbuf), each boot vs its OWN golden.
- `clocksource-lines-all-configs.txt`: the five clocksource lines at
  all four geometries — refined-jiffies NEW (gap closed, byte-
  identical to golden L83), the three migrated registrations + the
  Switched-to line unchanged from the f3e-b build.
- `f3eb-vs-f6a-flag4096.txt`: the only log deltas vs the f3e-b
  baseline build are the new refined-jiffies line and the Memory:
  accounting of the new framework code (+9K code / +12K reserved,
  image grows as the framework logic lands — the check_meminfo
  invariant contract holds at all geometries).

## Findings recorded

- The QEMU HPET counter is 100 MHz (period 10 ns — the live
  `FSEC_PER_SEC/period` leg already fed the golden line); the
  framework-vs-legacy cross-check at 10 MHz reproduces neither
  golden — at 100 MHz all three agree (framework == legacy calc ==
  golden).
- `__clocksource_update_max_deferment` RE-DERIVES `cs->max_cycles`
  (the golden 0xffffffff, not the static's 10) — the framework's
  event carries the re-derived pair, matching the C print exactly.
- done_booting's C `curr = clocksource_default_clock()` assignment
  is load-bearing: without it a jiffies-only boot would print a
  spurious "Switched to clocksource jiffies" (framework test
  `done_booting_jiffies_only_never_switches`).
