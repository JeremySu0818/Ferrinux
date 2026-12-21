# `acpi_processor_get_performance_info` orchestration

Unit id `perf-info`. Image `0a95282f…`
(`dist/build-record-perf-info.json`).

## What landed

`acpi_processor_get_performance_info` in
`acpi-parse::perflib` (processor_perflib.c:420-465):
`_PCT` presence gate, control/states legs, `_PPC`
limit once unless ignored, BIOS-update warn leg.

## Verification

- Host cells (`acpi-parse/tests/perflib.rs`, 11/11).
- Matrix: `perf-info pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
