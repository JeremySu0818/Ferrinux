# `acpi_processor_init` sequence

Unit id `proc-init`. Image `4626ec99…`
(`dist/build-record-proc-init.json`).

## What landed

`acpi_processor_init` in `acpi-parse::processor_add`
(acpi_processor.c:788): duplicate check, scan-handler
registration, PCC cpufreq init.

## Verification

- Host cells (`acpi-parse/tests/processor_add.rs`, 7/7).
- Matrix: `proc-init pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
