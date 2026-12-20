# F.26b — the tail-initcall remainder (evidence)

Unit id `f26b-tail` (maps/upstream-map.toml unit 88). Design:
`docs/design/f26b-tail-remainder.md`. Image `f8dce2d9…`.

## What landed

The golden L374-L380 remainder is FUNCTIONAL, in order:

- `rust/kernel/tail` (extended): `check_stack_usage_line`,
  `alsa_device_list_lines`, `firmware_load_failed_line`,
  `cfg80211_reg_load_failed` (split from the F.26a reg_init
  leg for the golden order).
- Payload `f26b_tail_remainder` after `f26a_tail_initcalls`.

## Functional witnesses (this run)

- m4096 reg boot: kworker/u16:1 (89) used greatest stack
  depth: 15128 bytes left, ALSA device list + No
  soundcards found., faux_driver regulatory firmware
  failure, cfg80211: failed to load regulatory.db — all
  byte-identical to the golden, zero sentinels,
  reached-model.
- All six spot boots: the four lines present, zero
  sentinels. compare_boot DIFF-PASS ×2; 8 window-checker
  runs rc=0 (no harness change); identity diffs vs the
  matrix-f26a baselines = permitted classes only.
- Matrix: label **f26b pass=20 fail=0 (of 20)** on image
  `f8dce2d9…` (`/tmp/opencode/matrix-f26b/`; all 8 boots
  reached-model on first attempt).

## Files

- `f26b-{reg,flag}{4096,2048}.log`, `f26b-reg{512,256}.log` —
  spot boots (flag = bare `ferrinux.meminfo`).
- `f26b-cmp-4096-compare_boot.txt`,
  `f26b-cmp-2048-compare_boot.txt` — DIFF-PASS ×2.
- `f26b-cmp-{4096,2048}-check_{meminfo,zonemap,rcu_window,cmdline_logbuf}.txt`
  — 8 window-checker runs rc=0.
- `f26b-reg{256,512}-identity.diff` — vs the matrix-f26a
  baselines, permitted classes only.

## Honest absences

The workqueue runtime behind the real kworker stack
measurement (pinned measurement class); the ALSA
soundcard machinery (no fixture soundcards); the
firmware-load machinery (the failure print is the
fixture's -ENOENT outcome).
