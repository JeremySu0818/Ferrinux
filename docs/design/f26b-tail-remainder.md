# F.26b — the tail-initcall remainder (FINAL design)

Landed unit: `f26b-tail` (maps/upstream-map.toml unit 88).
Golden witnesses: L374-L380 (kworker stack depth, ALSA
device list, faux_driver regulatory, cfg80211 failed load)
after the F.26a cluster.

## 1. The C call chain (line-verified, 7.3.9)

- **kworker stack depth** (`kernel/exit.c:867`,
  `check_stack_usage`, CONFIG_DEBUG_STACK_USAGE): when a
  task exits with less free stack than the low-water mark,
  `pr_info("%s (%d) used greatest stack depth: %lu bytes
  left\n", comm, pid, free)`. The golden's kworker/u16:1
  (89) with 15128 bytes is a runtime measurement (pinned
  as a measurement class, like the sched_clock stamps).
- **ALSA device list** (`sound/last.c:15-25`,
  `snd_last_device_init`): `printk(KERN_INFO "ALSA device
  list:\n")` then, with no soundcards registered,
  `printk(KERN_INFO "  No soundcards found.\n")`.
- **faux_driver regulatory** (`drivers/base/firmware_loader/
  main.c:895`): the `dev_warn` on a failed firmware request
  — `Direct firmware load for regulatory.db failed with
  error -2` (ENOENT: no regulatory.db in this fixture).
- **cfg80211 failed load** (`net/wireless/reg.c:1003`):
  `pr_info("failed to load regulatory.db\n")` after the
  firmware request fails (split out of the F.26a reg_init
  leg so the golden order — kworker, ALSA, faux, failed —
  is preserved).

## 2. Implementation

`rust/kernel/tail` (extended): `check_stack_usage_line`,
`alsa_device_list_lines`, `firmware_load_failed_line`,
`cfg80211_reg_load_failed`. Payload `f26b_tail_remainder`
after `f26a_tail_initcalls`.

## 3. Harness impact: NONE

The cluster sits after the F.26a cluster, outside every
checker window (verified: 8 window-checker runs +
compare_boot DIFF-PASS unchanged; identity diffs vs the
matrix-f26a baselines are permitted classes only).

## 4. Honest absences (recorded)

- The workqueue runtime that produces the real kworker
  stack measurement (the value is a pinned measurement).
- The ALSA soundcard registration machinery (the fixture
  has no soundcards).
- The firmware-load machinery (the failure print is the
  fixture's -ENOENT outcome).

## 5. Verification plan

- fmt clean; clippy exactly the 8 baseline payload sites + clean
  kernel-tail; workspace tests.
- Spot boots (zero sentinels, reached-model, the four lines in
  order): reg/flag × 4096 + 2048, reg × 512/256.
- compare_boot DIFF-PASS (m4096 + defconfig); 8 window-checker
  runs rc=0.
- Matrix f26b: 8 boots × {reg,flag} × {256,512,2048,4096},
  20 comparisons.
