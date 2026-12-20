# F.26a — the tail-initcall cluster (evidence)

Unit id `f26a-tail` (maps/upstream-map.toml unit 87). Design:
`docs/design/f26a-tail.md`. Image `ddf82bc7…`.

## What landed

The golden tail cluster is FUNCTIONAL, in order:

- `rust/kernel/tail`: `ipi_shorthand_line`,
  `sched_clock_marking_stable`, `taskstats_init`,
  `certs_init`, `demotion_targets_line`, `read_magic_time`,
  `magic_number_line`, `rtc_time_line`, `netconsole_init`,
  `cfg80211_reg_init` (6 host tests incl. the golden magic
  number 6:247:159 from 03:09:21 2026-12-17).
- Payload `f26a_early_resume_init` (mb34: the RTC read via
  `mc146818_get_time` + the FADT century walk → `PM: RTC
  time` + the hash store) and `f26a_tail_initcalls` (the
  eight legs after the net families).
- Harness: `check_rcu_window` [4] anchors `PM: RTC time:`
  with a host-derived shape check on both sides.

## Functional witnesses (this run)

- m4096 reg boot: `PM: RTC time` in the [4] window; the
  tail cluster (IPI, sched_clock marking stable, taskstats,
  certs Loading, Demotion, Magic number from the live RTC
  hash, netconsole, cfg80211 Loading + 2 Loaded certs +
  failed load) in golden order, zero sentinels,
  reached-model.
- All six spot boots: the cluster present, zero sentinels.
- compare_boot DIFF-PASS ×2; 8 window-checker runs rc=0
  (incl. the [4] RTC-time shape check); identity diffs vs
  the matrix-f25c baselines = permitted classes only.
- Matrix: label **f26a pass=20 fail=0 (of 20)** on image
  `ddf82bc7…` (`/tmp/opencode/matrix-f26a/`; all 8 boots
  reached-model on first attempt).

## Files

- `f26a-{reg,flag}{4096,2048}.log`, `f26a-reg{512,256}.log` —
  spot boots (flag = bare `ferrinux.meminfo`).
- `f26a-cmp-4096-compare_boot.txt`,
  `f26a-cmp-2048-compare_boot.txt` — DIFF-PASS ×2.
- `f26a-cmp-{4096,2048}-check_{meminfo,zonemap,rcu_window,cmdline_logbuf}.txt`
  — 8 window-checker runs rc=0.
- `f26a-reg{256,512}-identity.diff` — vs the matrix-f25c
  baselines, permitted classes only.

## Honest absences

The sched_clock `__gtod_offset` early-init measurement
(drift class); the kworker stack-depth line (async) and the
ALSA device list (later units); the regdb firmware load
machinery (the failure print is the fixture's -ENOENT
outcome).
