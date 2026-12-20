# F.16a — NX report + APIC static calls (golden L26-L27 / L25-L26)

Design: `docs/design/f16a-nx-apic-static-calls.md` (impl record incl.
the WRONG-first `f7a_lapic_base()` gate finding and the mb5c-after-
RAM-map stream-order mechanic). Spec: `docs/design/f16-e820-to-
ramdisk-cluster.md` §F.16a. Maps unit: `f16a-nx-apic-static-calls`.

## Artifacts

- `build-record-f16a.json` — the recorded build: image `6e005847…`
  (the matrix `f16a1` image; `image-sha.txt`).
- `spot4096.log` / `spot2048.log` — spot boots (meminfo regime):
  ZERO sentinels, full slice to orderly-shutdown; the NX/APIC pair
  at the golden position per geometry, each line EXACTLY ONCE
  (`windows/` pair files vs reference-m4096 L26-27 and
  reference-defconfig L25-26, diffs empty).
- `reg4096.log` — reg-cmdline boot; `chk-f16a-compare.out` =
  `compare_boot` VERDICT DIFF-PASS.
- `chk-f16a-check_*.out` / `chk-f16a2048-check_*.out` — the four
  window checkers on BOTH geometries (8 runs, all rc=0).
- `clippy-f16a.txt` — canonical payload clippy: exactly the 8
  baseline warnings (fmt clean gate recorded in PROGRESS).

## Matrix `f16a1` (image `6e005847…`)

`f16a1/matrix-f16a1.out`: **pass=20 fail=0 (of 20)**; all 20 cmp
files clean (4 reg whole-log compare_boot + 16 flag×4 window
checks); `attempts.txt`: 8/8 reached-model; flag4096 attempts=2 =
ONE sanctioned `tsc era pit-fail` platform flake
(`logs/attempts/flag4096.try1.log`, recorded sentinel class), every
other boot first-try.

## Verification totals

pair byte-exact both geometries + exactly-once; reg-4096
compare_boot DIFF-PASS; workspace **1028/0**; payload clippy exactly
the 8 baseline sites; fmt clean; cross-leg gates
(`calls-after-native`, `native-base`) run silently in every
meminfo boot (mb29 window precedes nothing they gate).
