# F.16b — MTRR cache map + x86/PAT (golden L34/L35)

Design: `docs/design/f16b-mtrr-pat.md` (pinned producers, engine
translate notes, harness facts, sentinel family). Cluster spec:
`docs/design/f16-e820-to-ramdisk-cluster.md` §F.16b (corrected pins
there). Maps unit: `f16b-mtrr-pat`. Spec corrections:
`spec-corrections.md` (this dir).

## Artifacts

- `build-record-f16b.json` — recorded build: image `d55016ef…`
  (the matrix `f16b1` image; `image-sha.txt`).
- `spot4096.log` / `spot2048.log` — spot boots (meminfo regime):
  ZERO sentinels; the `MTRR map: 4 entries (3 fixed + 1 variable;
  max 19), built from 8 variable MTRRs` + `x86/PAT: Configuration
  [0-7]: WB  WC  UC- UC  WB  WP  UC- WT␠␠` pair byte-exact vs the
  goldens (`windows/` raw-byte anchor files; ours L31-32/L30-31,
  exactly-ONCE both sides); the boot runs the REAL CR0/CR4/CR3/MSR
  bracket to orderly shutdown.
- `reg4096.log` + `chk-f16b-compare.out` — compare_boot VERDICT
  DIFF-PASS.
- `chk-f16b-check_*.out` / `chk-f16b2048-check_*.out` — four window
  checkers × both geometries, 8/8 rc=0.
- `clippy-f16b.txt` — canonical payload clippy: exactly the 8
  baseline warnings.
- `configs.txt` — BOTH reference builds:
  `# CONFIG_MTRR_SANITIZER is not set`, `CONFIG_X86_PAT=y`,
  `CONFIG_MTRR=y`.

## Spec corrections (live evidence)

- `refprobe-default.log` — the REFERENCE defconfig bzImage under
  this harness (2026-12-20): prints the golden pair verbatim
  (L35-36) ⇒ platform supplies the baseline's reads; default boot is
  TCG (no `Hypervisor detected` line; `-accel kvm` also renders the
  pair identically).
- `dbg-boot-anomaly.log` — the payload reading the ARCHITECTURAL
  0xFE0: `cap0000000000000000` ⇒ wrong `1 entries (1 fixed + 0
  variable; max 1)` line (the flag-gated MSR dump, captured during
  bring-up; the DBG block was removed before landing).
- `dbg-boot-corrected.log` — pinned `MSR_MTRRcap`=0xFE (msr-index.h:
  125): `cap0000000000000508`, defType `0xc06`, PAT reset
  `0x0007040600070406`, fixed WB ⇒ golden pair LIVE.

## Matrix `f16b1` (image `d55016ef…`) — GREEN 2026-12-20

`MATRIX f16b1 pass=20 fail=0 (of 20)` (`f16b1/matrix-f16b1.out`).
All 8 boots `reached-model` (flag4096 on attempt 3 — two sanctioned
`tsc era pit-fail` platform flakes, raw logs under `logs/attempts/`
per the matrix policy); all 16 comparator outputs DIFF-PASS
(`f16b1/cmp-*.txt`, zero failures). Regime note: reg boots carry the
protocol-prefix stream (the compare_boot contract); the MTRR/PAT pair
itself is verified in the flag-regime stream (spot + flag boots).
