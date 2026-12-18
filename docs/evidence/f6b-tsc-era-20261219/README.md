# F.6b — the x86 TSC eras (LANDED 2026-12-19)

Functional obligation: docs/inventory/08 F.6 (the TSC era chain —
`tsc_early_init`, `tsc_init` + the `clocksource_tsc_early`
registration, `calibrate_delay`; and the M-B.41-F Switched-to
ratings-model migration).

## The call-graph correction (pinned tree v7.3.9 `d88db0afbbce`)

Earlier working notes assumed `tsc_init` was a `device_initcall`
(older kernels). In THIS baseline `x86_late_time_init`
(arch/x86/kernel/time.c:67-87, registered as `late_time_init` at
:91-95 and invoked from start_kernel at init/main.c:1166-1167)
calls `tsc_init()` DIRECTLY (:83) — right after `timer_init` +
`intr_mode_init` (the mb29 window's hpet-registration/check_timer
legs — same function), immediately followed by
`sched_clock_init(); calibrate_delay();` (init/main.c:1168-1169).
The golden stream confirms the placement: ..TIMER 0.227 < tsc-early
0.232 < delay loop 0.233 < iTLB 0.236. `tsc_early_init` is the
DIRECT setup_arch call at setup.c:1021 (between dmi_setup and
trim_bios_range) — golden L31-32 sit before the first `last_pfn`
print (L33). The payload eras are therefore at their TRUE C
positions, not replayed ones.

## Scope

`rust/arch/x86/kernel/tsc/src/lib.rs` (+ `tests/tsc_tests.rs`, 10
host tests) — pure logic, no_std:

- `quick_pit_calibrate` (tsc.c:556-647): the FULL frozen protocol —
  0x61 gate-high `(inb&~2)|1`, `outb(0xb0, 0x43)`, 0xff×2 → 0x42,
  the initial `pit_verify_msb(0)`, `pit_expect_msb` (:528-546 —
  50000-spin bound, `count > 5`), the fail-fast extrapolation
  `i == 1 && d1+d2 >= (delta*233) >> 11`, the 500 ppm quality gate
  `d1+d2 >= delta >> 11`, the `pit_verify_msb(0xfe - i)`
  serialization recheck, `delta *= PIT_TICK_RATE; /= i*256*1000`;
  `MAX_QUICK_PIT_ITERATIONS = 50*1193182/1000/256 = 233`.
- `cpu_khz_from_cpuid` (:726-742, Intel-only leaf 0x16),
  `tsc_msr_vfm_match` (tsc_msr.c:154-160 seven-Atom VFM table —
  frozen intel-family.h IFM values 0x27/0x35/0x37/0x4A/0x4C/0x5A/
  0x75), `native_calibrate_tsc` (:649-724 — leaf-0x15 crystal
  ratio, the Denverton 25 MHz pin, the SKL/KBL leaf-0x16 fallback),
  `determine_cpu_tsc_frequencies` sanity block (:1442-1490),
  `get_loops_per_jiffy` (:1486), `bogo_split`
  (init/calibrate.c:313-316).
- `check_system_tsc_reliable` (:1218-1248) — the v7.3.9
  correction vs the working notes: the CONSTANT+NONSTOP+ADJUST+
  packages≤4 QUAD calls `tsc_disable_clocksource_watchdog()`
  (:1210-1216), which with `tsc_watchdog == AUTO` CLEARS
  `clocksource_tsc_early.flags & MUST_VERIFY` and does NOT set
  `tsc_clocksource_reliable` (the two legs are distinct —
  `tsc_early_flags(must_verify_off = quad || reliable)`).
- `unsynchronized_tsc` (:1254-1282 decision table),
  `clocksource_tsc_early` (:1155-1168: rating 299,
  CLOCKSOURCE_MASK(64), vdso TSC).

Payload: `F6B_TSC` state + `F6bPitIo` (the port/TSC provider over
the payload inb/outb/rdtsc asm) + sentinel **B-F6B-1**
(`panic_model_tsc_era`) + three era functions wired at their C
positions (era 1 before the first `mb9_print_last_pfn`, eras 2+3
between the mb29 and mb30 windows). New asm helpers
`cpuid_subleaf` (ECX-in CPUID), `rdtsc`, `rdmsr_leg` (behind the
CPUID capability gate only). The tsc-early registration is a REAL
`ClocksourceRegistry::register(cs, 1000, tsc_khz)` transition; the
M-B.41-F "Switched to clocksource tsc-early" line now EMITS FROM
THE FRAMEWORK `done_booting()` select (ratings model retired — the
line is byte-identical to the golden's L258/L263); the M-B.42-F
gate advanced to the post-finish registry state (list 5, curr
tsc-early, finished).

## Verification runs (image sha256 391e829c2f5a2d6586f13492761726f7b6e8b3107e43184eee98b0d2fcd6b661)

- `cargo test -p tsc`: **10/10** (`tsc-crate-tests.txt`) — incl.
  the GOLDEN L127 cross-check: `register(clocksource_tsc_early,
  1000, 3686233)` reproduces max_cycles `0x6a4510955e7` and
  max_idle_ns `881590788554` BYTE-EXACT (first exercise of the
  mask64 sec-600 clamp + the clocks_calc_max_nsecs overflow-bound
  branch), the quick-PIT sim (success within ±0.2% at 100 MHz,
  stuck-PIT fail, too-slow-PIT fail), the CPUID-leg gates, the
  sanity block, the BogoMIPS split (golden L128 values 7372.46 /
  m256 7372.40), the decision tables + the QUAD-vs-reliable flag
  distinction.
- Workspace: **593/0** (583 F.6a baseline + 10 new).
- clippy: tsc crate **0** (lib + all-targets); payload clippy
  exactly the **8**-warning baseline (no new lints — the
  `is_some_and`/`is_none_or` forms used); buddy 0; e820 11 /
  bootparam 1 / decompress-gz 7 untouched.
- boot matrix `f6b-a` (`matrix-f6b-a/`: `logs/*.log` raw boots +
  `cmp-*.txt` verdicts): **20/20** on image 391e829c… — 4 configs
  × (protocol compare + 4 window checkers). NOTE: the FIRST pass
  scored 16/20 — `check_rcu_window` modeled-sequence count 40 ≠
  42 because the payload window GREW by the two new golden-
  matching lines; the checker was then migrated (see below) and
  the four re-checks ran against the SAME captured logs of the
  SAME image (no re-boot) — see the `cmp-flag-*-check_rcu_window.
  txt` files, all DIFF-PASS with `[1] ... = 42` + `[17]` lines.

## Checker migration (check_rcu_window.py — strengthened, not weakened)

- Window model 40 → **42** lines: the tsc-early registration line
  + the delay-loop line join the SLUB→Memory span.
- These two carry the LIVE PIT-calibrated frequency and cannot
  byte-match across boots (golden-host 3686.233 MHz vs this host's
  payload boots 3686.274 MHz — an 11 ppm measured spread; the
  golden C would likewise differ on a different boot). They are
  compared STRUCTURALLY on both sides: the tsc-early line's shape
  incl. the pinned `mask: 0xffffffffffffffff`; the delay-loop
  line's shape + the `%lu.%02lu` formula (bogo = lpj/500, frac =
  (lpj/5)%100 at HZ=1000). The byte-exact golden-L127 constants
  contract moved to the tsc-crate host test (golden-host khz).
- New check **[17]**: the era-1 pair (golden L31-32) — the
  calibration line byte-compared across sides; the Detected line
  shape-checked; cross-side-internal invariant lpj == detected-kHz
  (get_loops_per_jiffy identity at HZ=1000) on each side.
- All other window checks [2]-[16] byte-compare unchanged (their
  reports re-ran green over the same logs).

## `tsc-lines-all-configs.txt` / `tsc-lines-vs-golden-flag4096.txt`

The four new lines at all four geometries: PIT success + the live
frequency (3686.2xx MHz on this host across configs — the
measured-quantity spread), and the full delta view vs the golden:
only the frequency-derived VALUE fields differ; the
"Switched to clocksource tsc-early" line remains BYTE-IDENTICAL
(now produced by the real done_booting select, previously the
ratings model — re-earned from the functional path, so no golden
line changed).

## Findings recorded

- The matrix VM PIT calibration SUCCEEDS (the golden's own L31
  behavior reproduced live) — the era's golden-branch hypothesis
  is now empirically closed at all four geometries.
- QEMU PIT + 3.686 GHz TSC dynamics: the C quality gates converge
  within ~60 MSB steps (well inside MAX_QUICK_PIT_ITERATIONS=233);
  the payload's per-access port I/O timing is compatible with the
  fail-fast/500 ppm gates.
- The golden's single "Detected … MHz processor" line (no second
  "… MHz TSC" line) confirms cpu_khz == tsc_khz in the golden era;
  the frozen C's second-line print carries NO trailing newline
  (tsc.c:1476-1479) — B-F6B-1 gates the leg out of model.
- init_tsc_clocksource never prints on this VM family
  (!TSC_KNOWN_FREQ → the delayed-work leg): the golden has NO
  "clocksource: tsc:" line — genuinely absent, tracked in 08.
