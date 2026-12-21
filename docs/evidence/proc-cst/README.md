# acpi_processor_evaluate_cst

Unit id `proc-cst`. Image `bcd79f2b…`
(`dist/build-record-proc-cst.json`).

## What landed

`acpi-parse::processor_cst` (acpi_processor.c:819-940):
_CST package validation, per-state parsing, the
missing-C1 gap-fill, FFH probe polarity, SYSTEM_IO
leg, latency/power validation.

## Verification

- Host cells (`acpi-parse/tests/processor_cst.rs`, 4/4):
  SYSTEM_IO + FFH states, C1 gap, FFH-skip, validation.
- Matrix: `proc-cst pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_processor_ffh_cstate_probe` body (closure seam),
_CST AML dispatch, `info->power` bookkeeping.
