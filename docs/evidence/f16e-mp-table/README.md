# F.16e — SMP MP-table (`mpparse_find_mptable`, golden L37/L35)

Design: `docs/design/f16e-mp-table.md` (pinned producers, the
WRONG-first spec-sketch correction, placement + idempotency
analysis). Spec: `docs/design/f16-e820-to-ramdisk-cluster.md`
§F.16e. Maps unit: `f16e-mp-table`.

## Artifacts

- `build-record-f16e.json` — recorded build: image `5055b67d…`
  (the matrix `f16e1` image; `image-sha.txt`).
- `spot4096.log` / `spot2048.log` — spot boots (meminfo regime):
  ZERO sentinels; `found SMP MP-table at [mem
  0x000f66c0-0x000f66cf]` byte-exact vs golden (`windows/` anchor
  files vs reference-m4096 L37 / reference-defconfig L35; ours
  L32/L30), exactly-ONCE both sides. The fixture anchor was found
  LIVE by the third scan range with the real checksum + spec
  legs — no literal.
- `reg4096.log` + `chk-f16e-compare.out` — `compare_boot`
  VERDICT DIFF-PASS.
- `chk-f16e-check_*.out` / `chk-f16e2048-check_*.out` — four
  window checkers × both geometries, 8/8 rc=0 (check_meminfo
  re-verifies the reservation idempotency against the mb8 BIOS
  cover).
- `clippy-f16e.txt` — canonical payload clippy: exactly the 8
  baseline warnings.

## Matrix `f16e1` (image `5055b67d…`)

`f16e1/matrix-f16e1.out`: **pass=20 fail=0 (of 20)**; `attempts.txt`
8/8 reached-model ALL FIRST-TRY (no flake retries); all 20 cmp
files clean.
