# F.22 — mtrr_save_state + mtrr_state_warn quintet (evidence)

Unit id `f22-mtrr` (maps/upstream-map.toml unit 80). Design:
`docs/design/f22-mtrr.md`. Builds ON the F.16b MTRR cache-map era
and the F.21a AP bring-up. Image `671f54ac…`.

## What landed

The golden L170-L174 quintet is now FUNCTIONAL, produced by the
three REAL APs' MTRR corrections:

- `f22_mtrr_save_state` — the kick-time `native_kick_ap :1104`
  leg (silent fixed-range MSR re-read into `mtrr_state`).
- `f21_ap_park` + `f22_cache_aps_init` — the `stop_machine`
  rendezvous (serial request/ack mailbox): each AP runs the F.16b
  `cache_cpu_init` bracket against the BSP-saved `mtrr_state`,
  correcting its zero MSRs and setting `smp_changes_mask`.
- `f22_mtrr_init_finalize` (mb35, between PCI and kprobes) →
  `f22_mtrr_state_warn` — the quintet, pinned to mask == 0x07
  (partial masks fail loud).
- Harness: `check_rcu_window` [4m] — the quintet is extracted
  from the [4] window and HARD-checked (5 exact shape regexes,
  fixed order, contiguous between the PCI-type-1 and kprobes
  anchors, both sides).

## Functional witnesses (this run)

- m4096 reg boot: all five mtrr: lines in golden order between
  the PCI ECAM lines and the kprobes line, zero sentinels,
  reached-model. The mask == 0x07 pin passing proves the APs
  genuinely ran the compare-and-correct bracket against live
  MSRs (a skipped AP leg would leave mask 0 and print nothing).
- All six spot boots: 5 mtrr lines each, zero sentinels.
- compare_boot DIFF-PASS ×2; 8 window-checker runs rc=0 incl.
  [4m] on m4096 + defconfig; identity diffs vs the matrix-f21b2
  baselines = permitted classes only (build stamp, TSC measured
  frequency, Memory: live-size, the F.21b Total line, the new
  quintet).
- Matrix: label **f22 pass=20 fail=0 (of 20)** on image
  `671f54ac…` (`/tmp/opencode/matrix-f22/`; all 8 boots
  reached-model on first attempt — 4× compare_boot DIFF-PASS +
  16× checker rc=0 incl. [4m] on every flag boot).

## Files

- `f22-{reg,flag}{4096,2048}.log`, `f22-reg{512,256}.log` — spot
  boots (flag = bare `ferrinux.meminfo`).
- `f22-cmp-4096-compare_boot.txt`, `f22-cmp-2048-compare_boot.txt`
  — DIFF-PASS ×2.
- `f22-cmp-{4096,2048}-check_{meminfo,zonemap,rcu_window,cmdline_logbuf}.txt`
  — 8 window-checker runs rc=0 (the [4m] block active).
- `f22-reg{256,512}-identity.diff` — vs the matrix-f21b2
  baselines, permitted classes only.
