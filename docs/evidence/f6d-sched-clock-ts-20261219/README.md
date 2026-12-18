# F.6d — sched_clock / cyc2ns + real printk timestamps (LANDED 2026-12-19)

Functional obligation: docs/inventory/08 F.6 (the deferred leg
"sched_clock/cyc2ns + real printk timestamps (F.6d)"), closing the
F.2 tracked tail "per-message local_clock timestamps (with F.6
timekeeping)".

## Scope

`rust/arch/x86/kernel/tsc/src/lib.rs` (+ `tests/tsc_tests.rs`, 7 new
host tests, crate 17 total) — pure logic, no_std:

- `SchedClock`: the boot-CPU `struct cyc2ns` (tsc.c:63-66) + the
  `__use_tsc` static key (tsc.c:52). The seqcount_latch double buffer
  degenerates under the boot-era invariant (single writer,
  interrupts-disabled, no secondary CPUs): every latch write leaves
  both copies equal, the reader always takes the even index —
  modeled as "write both, keep idx 0" (the CPU-hotplug/CPUPIN legs
  of `set_cyc2ns_scale` are the tracked follow-up, shared math
  pinned by the continuity test).
- `Cyc2nsData` (asm/timer.h:28-33) + `mul_u64_u32_shr` (math64.h
  CONFIG_ARCH_SUPPORTS_INT128 form — cross-checked host test against
  the same header's `#else` split-half form over the full shift
  range 0..=32).
- `__set_cyc2ns_scale` (tsc.c:149-187): ns_now on the CURRENT table,
  `clocks_calc_mult_shift(khz, NSEC_PER_MSEC, 0)`, the
  shift==32→31 clamp with `mul >>= 1` (arch_perf_update_userpage
  ≤31 contract, :171-175), `offset = ns_now − mul(tsc_now, NEW
  mul/shift)` (the continuity property — pinned by the rescale test).
- `cyc2ns_init_boot_cpu` (tsc.c:205-211) + `native_sched_clock`
  (tsc.c:237-257): the `__use_tsc` branch or the jiffies fallback
  `(jiffies_64 − INITIAL_JIFFIES) × (1e9/HZ)` = 0 pre-tick
  (jiffies.h:316 + timer.c:61 static init — `INITIAL_JIFFIES`
  pinned: `(−300·HZ) as u32` = 4294667296 at HZ=1000).

PAYLOAD (`rust/arch/x86/kernel/kernel-x86-64/src/main.rs`):

- `F6D_SCHED` + `F6D_JIFFIES_64` .bss statics; the C link-time
  `jiffies_64 = INITIAL_JIFFIES` init runs at the rust_main head
  beside `prb_static_init` (before the first record).
- `record()` takes `ts_nsec = local_clock()` at ENTRY (printk.c
  :2290-2296 "grab the timestamp now", stored :2371) and hands it to
  `vprintk_store`; the collapsed branch chain (clock.c:302-315:
  `__sched_clock_stable` off + `sched_clock_running` NOT set →
  `sched_clock_noinstr()` = `native_sched_clock`) is documented at
  the F6D section head. The `sched_clock_running` scd/gtod clamp
  layer (clock.c:269-300) is F.7-linked (it needs timer ticks; it
  would FREEZE every timestamp for a tickless boot).
- era 1 `tsc_enable_sched_clock` (tsc.c:1492-1501) LIVE legs:
  `loops_per_jiffy = get_loops_per_jiffy()` (:1494, state field for
  the smpboot BogoMIPS consumer), `cyc2ns_init_boot_cpu` at a live
  rdtsc sample (:1499), `static_branch_enable(&__use_tsc)` (:1500);
  `use_tsc_delay()`'s key is a tracked leg (no payload delay-loop
  consumer yet). era 2 sets `lpj_fine` (:1547) as its own leg.
- Sentinel B-F6D-1 (`panic_model_sched_clock`): `printk.time=` /
  `notsc` cmdlines + the pv-platform gate (below).

## The PV-platform gate — golden-runner CPUID identity (probe-pinned)

First-pass design (KVM-features-based gate) PANICKED live: the
`pv-hypervisor` else-branch fired on the matrix VMs. A temporary
probe (archived: `cpuid-probe-capture.log`) pinned the runner's
identity: CPUID 1.ECX[31] SET, base leaf EAX=0x40000001, signature
EBX/ECX/EDX = **TCGTCGTCGTCG** (QEMU TCG, QEMU 11.1.4), leaf
0x40000001 EAX=0, leaf 0x40000010 = 0. The golden's own boot on
this runner shows NO pv-clock lines: `kvm_para_available()`
(signature vs "KVMKVMKVM\0\0\0") is FALSE for the TCG signature, so
the C kernel demonstrably runs the NATIVE sched clock here — the
TCG identity + zero feature word IS the golden class; KVM (whose
kvmclock binds `paravirt_set_sched_clock`, kvmclock.c:116-121) or
any foreign signature is out of model. Final gate: signature must
equal `TCGTCGTCGTCG` and leaf-1 EAX must be 0, else fail-loud.

## Timestamp contracts (checker migration, never weakened)

The ts column becomes a MEASURED quantity from the enable epoch
(golden-host values never byte-comparable across boots):

- `compare_boot.py` [6]: the exact `[    0.000000] ` prefix is now
  required on the golden-subset records on BOTH sides (the
  pre-`__use_tsc` window through the e820 table), replacing the
  payload-wide "slice invariant"; the golden-side assertion is NEW
  (the compared window is pre-enable by construction). Self-tests
  re-verified green.
- `check_rcu_window.py` [18] (NEW): per side — ts == 0 through the
  era-1 pair (pre-enable jiffies fallback), never zero again, and
  non-decreasing over the boot-CPU region (era-1 pair →
  `smp: Bringing up secondary CPUs` anchor, exclusive; the golden's
  own secondary-CPU records carry lower stamps — real multi-CPU
  behavior, out of the contract by evidence at all four
  geometries). Smoke evidence (m2048): golden zeros 0..22 then
  3827µs→406595µs monotonic; replacement zeros 0..17 then
  272µs→159972µs monotonic — DIFF-PASS.
- `check_meminfo.py` / `check_zonemap.py` docstrings: "ts=0 slice
  invariant" language migrated to the measured-class wording
  (their prefix-stripping behavior unchanged).

## Boot-matrix flake — the quick-PIT measurement (documented class)

Matrices f6d-a and f6d-b each scored 16/20: one boot apiece
(flag2048 / flag4096) ended in the F.6b-era fail-loud `pit-fail`
sentinel — quick_pit_calibrate's frozen quality gate (tsc.c:596-606)
failed to converge. Root cause: the C gate carries the FIRST MSB
window's `d1` forever — a single host preemption during that spin
requires i ≫ MAX_QUICK_PIT_ITERATIONS to ever pass. MEASUREMENT
evidence, same runner, same conditions, n=10 each:

- payload (`flake-rate-payload-m2048/`): pit-fail 1/10.
- golden C bzImage (`flake-rate-golden-c-m2048/`): NO
  "Fast TSC calibration using PIT" line 6/10 (five "Fast TSC
  calibration failed" + boot 5 took the HPET-ref calibration leg,
  printing the variant stream incl. a `clocksource: tsc:`
  registration that is absent from every pinned golden).

The pinned goldens are PIT-SUCCESS captures; the payload mirrors the
C outcome exactly (fidelity diffed line-by-line against tsc.c
:521-647 this unit — no drift). Handling: `tools/tests/run_matrix.sh`
is now VERSIONED (was /tmp-local) with a documented retry policy — a
`pit-fail` payload boot is a platform flake, retried ≤5 with every
attempt's raw log preserved under `logs/attempts/` + the
`attempts.txt` ledger; ANY other sentinel fails the matrix loudly
with no retry. Earlier matrices (64 boots across f3*/f6a/f6b) all
reached the model — host conditions drift; the retry makes the gate
reproducible without weakening any comparison.

## Verification

- `cargo test -p tsc`: **17/17** (10 F.6b + 7 F.6d: mul form
  cross-check, INITIAL_JIFFIES pin, fallback tick spacing, golden-era
  cyc2ns table (shift 32→31 clamp at 3686233 kHz), epoch-at-enable +
  ns advance + 1µs monotonicity + the golden L33 order-of-magnitude
  representability, rescale continuity, pre-enable zero table).
- Workspace: **600/0** (593 F.6b baseline + 7).
- clippy: tsc **0** (lib+all-targets); payload exactly the
  **8**-warning baseline; e820 11 / bootparam 1 untouched.
- Smoke (image a708a2b6…): reg-2048 strict compare_boot **DIFF-PASS**
  (zero-ts gate migrated, [6] all-PASS) + flag-2048
  check_rcu_window **DIFF-PASS** incl. [18] (raw log
  /home/jeremy/ferrinux-ref/qemu-logs/f6d-smoke2-flag2048-*.log).
- Earlier build (comment-only citation fixes after it): image
  **c7e23d72d4fed6f73aaa42bdb89a243c47bc63d4b4aa7629a860f36d435ce62b**
  (dist/build-record-f6d.json) — boot matrix **f6d-c 20/20**
  (`matrix-f6d-c/`, flag512 attempt 3).
- FINAL gate — tree-identical build **5593f35dd7a3647ebcd05d632096fd68d430682b73ba80df87a63b2f2d41fe31**
  (dist/build-record-f6d-final.json): boot matrix **f6d-e 20/20** —
  `matrix-f6d-e/` (20 verdict files + 8 raw logs + the attempts
  ledger: flag512 reached the model on attempt 3, its two flaked
  attempts preserved under `logs/attempts/`; all others first
  attempt). The [18] ts contract passed at ALL FOUR geometries on
  both sides (golden first-non-zero 3.75-3.82 ms / monotonic
  through the smp anchor; replacement 206-317 µs).
  `matrix-f6d-a-pit-flake`/`matrix-f6d-b-pit-flake` retained as the
  flake trigger records (16/20 each; the 4 failures per run are all
  the single flake-sentinel boot's checkers).
