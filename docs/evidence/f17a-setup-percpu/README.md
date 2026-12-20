# F.17a — functional `setup_per_cpu_areas` announce

Design: `docs/design/f17a-setup-percpu.md`.
Payload: `rust/arch/x86/kernel/kernel-x86-64/src/main.rs`
`f17a_setup_per_cpu_areas` (replaces `mb28_setup_percpu_announce`,
whose pinned VM constants were the compute-for-log antipattern) +
the node-id state chain (`F17A_NODE_POSSIBLE` written by the M-B.9
dummy-NUMA era, `f17a_setup_nr_node_ids` hooked at the C
`free_area_init`:1826 position inside the mb9 zone model).

Producers now LIVE: `nr_cpu_ids` ← `F16D3_STATE.nr_cpu_ids` (the
F.16d-3 `set_nr_cpu_ids(allowed)` result), `nr_cpumask_bits` ≡ the
cpumask.h:79 alias, `nr_node_ids` ← `setup_nr_node_ids` over the
modeled `node_possible_map`. Era C order corrected: announce
(setup_percpu.c:117) before the embed first-chunk body (:146) —
the old pair ran announce-last.

## Verification (image `c9c5fe8afb03124a…`, dist/f17a record)

- fmt clean; clippy exactly the 8 baseline warnings (zero new,
  zero new clippy sites at all); workspace `cargo test --workspace`
  1028/0.
- `f17a-spot4096.log`: announce line
  `setup_percpu: NR_CPUS:64 nr_cpumask_bits:4 nr_cpu_ids:4 nr_node_ids:1`
  BYTE-EXACT from live state (window diff vs golden: only the
  tolerated `ferrinux.meminfo` cmdline token); zero sentinels.
- `f17a-spot2048.log`: NUMA fallback + zone + announce window
  BYTE-EXACT; zero sentinels.
- `f17a-reg4096.log` + `f17a-reg-compare.txt`: compare_boot
  DIFF-PASS.
- `f17a-cmp-{4096,2048}-*.txt`: 8 window-checker runs rc=0 —
  `check_cmdline_logbuf` [3] setup_percpu anchor contract unweakened
  (same bytes, new producer; checker docstring records the
  migration).
- Matrix `f17aa/`: **pass=20 fail=0 (of 20)** — 8/8 boots
  reached-model FIRST-TRY (PIT conditions clean this run), all 20
  comparators DIFF-PASS.

## Follow-on (registered)

`docs/design/f17b-degate-mb5c.md` + inventory 08: the whole-region
`ferrinux.meminfo` gate (reg 22 vs flag 299 vs golden 400 lines) —
the F.17b de-gating unit executes next.
