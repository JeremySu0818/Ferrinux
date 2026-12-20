# F.17b evidence — de-gate the M-B.5c region (`ferrinux.meminfo` → unconditional)

Design: `docs/design/f17b-degate-mb5c.md`. Unit id (maps):
`f17b-degate-mb5c`. Image: `dist/f17b` record, sha256
`437e30efb27be8dc08d4dbf543dfc56b076ce4472677303e6916238e97ae5ae8`.

## What changed

1. `rust/arch/x86/kernel/kernel-x86-64/src/main.rs`: the entry gate
   `if !cmdline_has(zp, b"ferrinux.meminfo") { return; }` deleted at
   the head of `mb5c_memory_accounting`; ~21 producer comments
   migrated opt-in→unconditional. No logic change inside the region.
   Pre-de-gate audit (design doc): the region contains NO
   project-only output — the gate was pure behavior suppression of
   ~277 unconditional golden lines on plain boots.
2. `tools/tests/compare_boot.py`: the record-order check aligned to
   its DOCUMENTED protocol-subset contract — both sides' kind
   sequences truncated at each side's last mem/gap record. The
   pre-F.17b all-records comparison silently demanded the
   replacement emit NOTHING after the e820 table (an artifact of the
   flag-gate era). The GLOBAL checks (exactly-one cmdline/header,
   full e820 line-set byte-compare) are preserved: the de-gated tail
   cannot smuggle protocol re-emissions. Self-test still ALL OK.

## Measured results

- **reg4096 (no flag)** `f17b-reg4096.log`: FULL-MODEL boot, 299
  normalized lines (was 22), zero sentinels, shutdown sentinel
  reached; `f17b-reg-compare.txt` compare_boot **DIFF-PASS**.
- **flag boots inert**: `f17b-spot4096.log`/`f17b-spot2048.log`
  byte-identical windows vs the f17a flag logs (de-gating only
  affects no-flag boots). reg-vs-flag normalized diff = exactly the
  cmdline-token echo pair + one live-measured TSC value (3686.273 vs
  3686.260 MHz) — reg=flag=299 lines.
- `f17b-cmp-{4096,2048}-check_*.txt`: 8 window-checker runs rc=0
  (check_meminfo/check_zonemap/check_rcu_window/check_cmdline_logbuf;
  flag4096 vs m4096 golden, flag2048 vs defconfig golden).
- `f17b-missing.txt`: post-de-gate golden-gap audit (109 missing
  golden lines) — the tail roadmap (drivers/initcall era, initmem
  free, Run /init, SMP-entangled clusters).
- `clippy-f17b-pass1.txt`: exactly the 8 baseline warning sites
  (103/2823/3549/3550/4367/4453/4560/4992), zero new.
- `cargo test --workspace`: 1028 passed / 0 failed. `cargo fmt
  --check -p kernel-x86-64`: clean.

## Matrix `f17ba` (`f17ba/`)

`MATRIX f17ba pass=20 fail=0 (of 20)` — 8 boots
(reg/flag × {256,512,2048,4096}), 4 reg compare_boot + 16
flag×checker comparisons, all DIFF-PASS; every boot reached the
modeled era (shutdown sentinel). Attempt counts (PIT-calibration
host flakes absorbed by the runner retry policy): reg256=1 flag256=3
reg512=2 flag512=2 reg2048=1 flag2048=1 reg4096=1 flag4096=2.
All 20 cmp verdicts + `attempts.txt` + boot logs preserved.
