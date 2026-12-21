# `_LPI` first-level extraction

Unit id `lpi-extract`. Image `da1c4bb3…`
(`dist/build-record-lpi-extract.json`).

## What landed

`extract_lpi_first_level` in `acpi-parse::lpi`
(acpi_processor.c:1277-1300): skip disabled /
integer-entry states, cap at `ACPI_PROCESSOR_MAX_POWER`.

## Verification

- Host cells (`acpi-parse/tests/lpi.rs`, 6/6 incl.
  FFH kept / integer skipped / disabled skipped).
- Matrix: `lpi-extract pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.

## Recorded absences

Hierarchy flattening (`flatten_lpi_states`), composite
states, `acpi_processor_get_lpi_info` orchestration.
