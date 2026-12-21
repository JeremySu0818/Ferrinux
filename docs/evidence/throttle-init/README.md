# `acpi_processor_throttling_init` wrapper

Unit id `throttle-init`. Image `f9d5de4e…`
(`dist/build-record-throttle-init.json`).

## What landed

`acpi_processor_throttling_init` in
`acpi-parse::throttling` (processor_throttling.c:200):
delegates to `acpi_processor_update_tsd_coord`.

## Verification

- Host cells (`acpi-parse/tests/throttling.rs`, 12/12).
- Matrix: `throttle-init pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
