# F.21b — AP-side calibrate cluster (evidence)

Unit id `f21-ap-calibrate` (maps/upstream-map.toml unit 79).
Design: `docs/design/f21-ap-bringup.md` §5.9 (landed) + §5.4
(print-order contract verified at landing). Builds ON the F.21a
bring-up (`../f21a/`); spot boots image `a6a4b0a9…`, matrix
image `f9548e90…` (differs only in the panic handler's
panic-path location+message detail — no success-path change).

## What landed

The golden smp cluster's measurement tail is now FUNCTIONAL,
produced by the three REAL APs during the F.21a bring-up:

- `f21_ap_calibrate_delay` at the exact `ap_calibrate_delay`
  position (post TSC-sync, pre-online): `calibrate_delay()` in the
  AP context (printed=true ⇒ only the direct-family prints),
  `calibrate_delay_is_known` (LIVE CPUID.80000007H:EDX[8]
  constant_tsc gate; the golden drop lines themselves witness the
  fixture failing it), verbatim `calibrate_delay_direct`
  (init/calibrate.c:37-170 — double-sampled retries, 12.5%
  windows, drop loop, TSC-wrap notice, the two-line failure
  message as ONE multi-line record), full `calibrate_delay_converge`
  fallback implemented.
- `F21_LPJ` per-cpu slots (cpu0 = start_kernel-era snapshot taken
  at bring-up entry) + `F21_LPJ_GLOBAL` (the `loops_per_jiffy`
  last-writer mirror feeding `f21_udelay`).
- `impress_friends` from the LIVE online mask: `smpboot: Total of
  4 processors activated (%lu.%02lu BogoMIPS)` via the crate's
  `bogo_split` + `dec_pad0`; PANIC gate on any online cpu whose lpj
  slot never stored.
- `printk_cpu_lock`: the first multi-CPU print era serialized
  (store+boot-console flush atomic across CPUs; the tick handler
  never logs).
- Harness: `check_rcu_window` [2c] — the family is EXTRACTED from
  the byte-exact window and HARD-checked (shape regexes both sides,
  node..Brought-up position window, exactly one Total line
  Brought-up..Memory:, EQUAL processor counts); drop COUNT and
  VALUES are the permitted-outcome class (the four goldens already
  disagree: 2-3 drops, totals 31446.54/34505.41/38112.37/32165.96).

## Functional witnesses (this run)

- reg4096: `Total of 4 processors activated (29452.45 BogoMIPS)` —
  bogosum 14726225, per-AP mean 3681556.25 vs cpu0's 3686205:
  NOT the 4×-reuse value (29489.64) ⇒ the APs MEASURED. reg2048
  printed a genuine `dropping max bogoMips estimate 0 = 12996951`
  between node-line and `Brought up` — golden shape and
  outlier-magnitude, self-derived.
- The [2c] reports show BOTH sides validated (golden 3 drops +
  processors=4; replacement 0 drops + processors=4 ⇒ DIFF-PASS on
  the permitted-outcome contract).

## Files

- `f21b-{reg,flag}{4096,2048}.log`, `f21b-reg{512,256}.log` — spot
  boots (zero sentinels, reached-model; flag = bare
  `ferrinux.meminfo`).
- `f21b-cmp-4096-compare_boot.txt`, `f21b-cmp-2048-compare_boot.txt`
  — DIFF-PASS ×2 (m4096 + defconfig).
- `f21b-cmp-{4096,2048}-check_{meminfo,zonemap,rcu_window,cmdline_logbuf}.txt`
  — 8 window-checker runs rc=0 (the [2c] block active).
- `f21b-reg{256,512}-identity.diff` — vs the matrix-f21a (fix14)
  baselines: permitted classes ONLY (build stamp, TSC measured-freq
  line trio, the NEW Total line, Memory: live-size 827→847K — the
  F.21b code). No other line moved.
- Matrix: label **f21b2 pass=20 fail=0 (of 20)** on image
  `f9548e90…` (`/tmp/opencode/matrix-f21b2/`; 8 boots, all
  reached-model on first attempt — 4× compare_boot DIFF-PASS +
  16× checker rc=0 incl. [2c] on every flag boot; the F.21a boot
  gate is re-earned here). The first f21b-labelled run hit one
  `reg4096` no-completion-sentinel Rust panic (not reproduced in
  20 clean follow-up boots + the f21b2 run); the panic handler
  now prints location+message for any recurrence.

## Honest absences unchanged

mtrr_save_state + the L170-L174 mtrr quintet (F.22); per-AP
cpu_init/IDT/TSS/idle tasks; `smp_call_function_single` queue
(same-cpu mailbox); AP interrupts off + halt park.
