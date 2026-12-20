# F.15b — `acpi_boot_init` era (golden L59-L68 cluster)

Design: `docs/design/f15b-acpi-boot-init.md` (§5 implementation
record incl. the MADT-enum census-probe finding and the checker
contract migration). Maps: unit `f15b-acpi-boot-init`.

## Artifacts

- `build-record-f15b.json` — the recorded build: image
  `5e2dcf64…` (the matrix `f15b2` image; `image-sha.txt`).
- `spot4096.log` / `spot2048.log` — the F.15b spot boots
  (`ferrinux.meminfo` regime): ZERO sentinels, reached-model; the
  10-line cluster window BYTE-EXACT vs golden (`windows/` pairs:
  spot4096↔reference-m4096 L59-L68, spot2048↔reference-defconfig,
  diffs empty); the `ACPI: HPET id` line EXACTLY ONCE at the true
  acpi_boot_init position.
- `madt-census-probe.log` — the temporary-probe boot that pinned
  the fixture MADT subtable layout (4×LAPIC 8B @44, IOAPIC 12B @76,
  5×OVERRIDE 10B @88-137, LAPIC_NMI 6B @138 TYPE-4, mlen 144) and
  caught the guessed-enum first attempt (LAPIC_NMI silently
  dropped). Superseded by the fixed build; kept as the finding's
  evidence.
- `f15b1-intermediate/` — the SUPERSEDED first matrix launch:
  `FAIL [10] anchors: golden [246]/[249], replacement [210]/[48]`
  — `check_rcu_window.py` [10] was anchored to the MISPLACED
  `ACPI: HPET id:` replay print that F.15b retired. The contract
  was MIGRATED (golden-symmetric inclusive terminator
  `clocksource: Switched to clocksource tsc-early`, never
  weakened); `flag-256-RECHECKED-migrated-checker.txt` shows the
  same valid boot **DIFF-PASS rc=0** under the migrated checker.
  Mixed-version continuation ⇒ superseded by the clean `f15b2`
  (f15a1→f15a2 precedent).

## Matrix `f15b2` (image `5e2dcf64…`, migrated checker)

`f15b2/matrix-f15b2.out`: **pass=20 fail=0 (of 20)**; all 20 cmp
files rc=0 (4 reg whole-log compare_boot + 16 flag×4 window
checks); `attempts.txt`: 8/8 reached-model; flag2048
attempts=3 = TWO sanctioned `tsc era pit-fail` platform flakes
(`logs/attempts/flag2048.try{1,2}.log`, both the recorded sentinel
class), every other boot first-try.

## Verification totals

cluster window byte-exact both geometries; reg-4096 `compare_boot`
DIFF-PASS; workspace **1028/0**; payload clippy exactly the 8
baseline sites (canonical panic=abort gate); fmt clean; the F.7b
mp_irq/gsi_top golden gates carried UNCHANGED through the
restructure.
