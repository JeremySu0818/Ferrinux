# `acpi_processor_tstate_has_changed`

Unit id `tstate-change`. Image `8d20ed43…`
(`dist/build-record-tstate-change.json`).

## What landed

`acpi_processor_tstate_has_changed` in
`acpi-parse::throttling`
(drivers/acpi/processor_throttling.c:291-340): `_TPC`
limit enforcement with thermal/user limit raising.

## Verification

- Host cells (`acpi-parse/tests/throttling.rs`, 10/10).
- Matrix: `tstate-change pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.
