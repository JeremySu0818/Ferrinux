# F.15a — ACPI early table lifecycle (`acpi_boot_table_init` era)

Design: `docs/design/f15-acpi-table-lifecycle.md` (pinned chain,
fixture facts, model, deviations D-15-1..7, implementation record).
Maps: `maps/upstream-map.toml` unit `f15a-acpi-table-lifecycle`.

## Artifacts

- `build-record-f15a-pre.json` — image `1a7ad915…` (lifecycle
  landed, consumers NOT yet migrated).
- `build-record-f15a-post.json` — image `425f5aa8…` (consumer
  migration: `acpi_rsdp` latch preference, `acpi_find_table`
  descriptor path, mb36f FACP/DSDT/SSDT/FACS legs).
- `build-record-f15a-final.json` — image `d9655c7f…` (two-family
  gate for the enabled-validation config; matrix `f15a2` image).
- `image-sha.txt` — sha ladder incl. the superseded
  `37afa458…` (pre-enabled-family gate).

## Boots

- `f15a-spot4096/spot2048` (PRE-migration): zero sentinels,
  reached-model; lifecycle window byte-exact
  (`windows/golden-win-*.txt` vs `windows/ours-win-*.txt` diffs
  empty; m4096 L39-L55, defconfig L37-L53).
- `f15a-mig4096/mig2048` (POST-migration): zero sentinels; boot
  TEXT IDENTICAL to the pre-migration pair except the known-
  nondeterministic lines (build timestamp, TSC-calibration jitter,
  ±1K `Memory:`/code-size) — descriptor reads equal the retired
  RSDT re-walks.
- `f15a-g2-{4096,2048}` (FINAL image): zero sentinels,
  reached-model, windows byte-exact vs the same goldens.
- `f15a-g2-ver4096` (`acpi_force_table_verification`): "…enabled"
  line, 6 tables + 6 Reserving (fixture FACS bad checksum ⇒ C's
  ignored tbfadt install-leg failure ⇒ `facs_index` INVALID —
  gate family 2), proceeds to the recorded-honest `facs-absent`
  fail-loud sentinel (NULL-FACS continuation legs unmodeled).
- `f15a-g2-f32` (`acpi_force_32bit_fadt_addr=1`): terminates at
  the `cmdline-32bit-fadt` fail-loud sentinel (unmodeled FADT
  X-select flip) — the leg is DETECTED, never misprinted.
- `f15a-facsdump*` — monitor-probe attempts (sandbox netns
  blocked); superseded by the BOOT-OBSERVED FACS rejection above.
- `f15a1-intermediate.*` — the first matrix launch, superseded by
  the gate fix (kept for provenance).

## Matrix `f15a2` (image `d9655c7f…`)

`f15a2/matrix-f15a2.out`: **pass=20 fail=0 (of 20)**; all 20 cmp
files rc=0 (4 reg whole-log + 16 flag×4 window checks);
`attempts.txt`: 8/8 reached-model, flag256
attempts=2 = ONE sanctioned `tsc era pit-fail` flake
(`logs/attempts/flag256.try1.log`), every other boot first-try.

## Verification totals

crate `acpi-acpica` 47/0 (13 new `tbtables_cells.rs` cells incl.
the golden 17-line byte-exact chain, descriptor/globals endstate,
SILENT 128-array, XSDT-select, scan legs, enabled-path flags);
workspace **1028/0**; payload clippy exactly the 8 baseline sites
(under the NEW canonical gate: `RUSTFLAGS="-C relocation-model=
static -C panic=abort" cargo clippy -p kernel-x86-64 --target
x86_64-unknown-none` — see design §8 toolchain finding); fmt
clean on all touched crates.
