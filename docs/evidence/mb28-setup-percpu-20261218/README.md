# M-B.28 evidence — the setup_percpu announce (2026-12-18)

The golden line **L93** (byte-identical across all four goldens):
`setup_per_cpu_areas`' announce (arch/x86/kernel/setup_percpu.c:111-118,
pr_fmt KBUILD_MODNAME :26). Derivations (§9): NR_CPUS = CONFIG_NR_CPUS
= 64 (pinned); `nr_cpumask_bits` = `nr_cpu_ids` — the UNCONDITIONAL
alias (include/linux/cpumask.h:79, no CPUMASK_OFFSTACK branch in this
baseline); nr_cpu_ids = 4 (pinned VM, the mb24/mb26 pin); nr_node_ids =
`find_last_bit(node_possible_map)+1` = 1 (`setup_nr_node_ids`
mm/mm_init.c:1710-1717). Emitted by `mb28_setup_percpu_announce`
(flag-gated, immediately before the M-B.27 window — golden order =
real init order). L94 "percpu: Embedded ..." stays the §8
image-specific deferral (B-28-1).

Checker `check_cmdline_logbuf.py` scope extended: hard-check [3] the
announce BYTE-IDENTICAL + it must precede the cmdline echo in each
log. Self-test golden-vs-itself: PASS.

## Result

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`55e007e416adde3c8766be0c7cda28bcfd6a75a33a290f1f7a2dd800219e086b`,
record `build-record-mb28.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb28-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb28-flag-{...} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | check_rcu_window.py (23-line sequence) | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py ([1][2] + **[3] NEW**) | DIFF-PASS ×4 |

Gates: workspace 73 suites green, kernel clippy at the 8-warning
baseline, x86_64-unknown-none check clean.
