# `acpi_processor_reevaluate_tstate`

Unit id `reeval-tstate`. Image `09aec200…`
(`dist/build-record-reeval-tstate.json`).

## What landed

`acpi_processor_reevaluate_tstate` in
`acpi-parse::throttling`
(drivers/acpi/processor_throttling.c:356-390): dead
CPU / zero state count invalidation, re-read and
crank-to-zero, flag clear on error.

## Verification

- Host cells (`acpi-parse/tests/throttling.rs`, 9/9).
- Matrix: `reeval-tstate pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.
