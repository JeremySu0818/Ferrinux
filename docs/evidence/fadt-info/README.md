# FADT throttling info parse

Unit id `fadt-info`. Image `7e4699ad…`
(`dist/build-record-fadt-info.json`).

## What landed

`acpi_processor_get_fadt_info` in
`acpi-parse::fadt_throttling`: address/duty-width/
bit-4-span validation, `state_count = 1 << duty_width`
linear `performance`/`power` state table.

## Verification

- Host cells (`acpi-parse/tests/fadt_throttling.rs`,
  7/7 incl. linear values and all rejection gates).
- Matrix: `fadt-info pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
