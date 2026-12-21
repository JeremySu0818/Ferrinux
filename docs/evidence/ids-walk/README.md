# `acpi_processor_ids_walk` callback

Unit id `ids-walk`. Image `1821df36…`
(`dist/build-record-ids-walk.json`).

## What landed

`ProcessorIdTracker::processor_ids_walk` in
`acpi-parse::scan_handlers` (acpi_processor.c:720-760):
processor/device type dispatch, skip-on-error
(non-aborting walk).

## Verification

- Host cells (`acpi-parse/tests/scan_handlers.rs`, 4/4).
- Matrix: `ids-walk pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

Namespace walk itself, `acpi_processor_check_duplicates`
entry, PCC cpufreq init.
