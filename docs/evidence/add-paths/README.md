# `acpi_processor_add` error-path ladder

Unit id `add-paths`. Image `d8acccdb…`
(`dist/build-record-add-paths.json`).

## What landed

`acpi_processor_add_paths` in `acpi-parse::processor_add`
(acpi_processor.c:419-472): the unwind ladder
(device → alloc → cpumask → get_info → cpu device →
bind → attach) with the return-1 success contract.

## Verification

- Host cells (`acpi-parse/tests/processor_add.rs`, 5/5).
- Matrix: `add-paths pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
