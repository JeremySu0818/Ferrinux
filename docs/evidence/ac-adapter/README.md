# AC adapter `_PSR` state

Unit id `ac-adapter`. Image `39e02cba…`
(`dist/build-record-ac-adapter.json`).

## What landed

`acpi_ac_get_state` in `acpi-parse::ac_adapter`
(drivers/acpi/ac.c:54-77): `ac_only` override,
unknown-state fallback on `_PSR` failure.

## Verification

- Host cells (`acpi-parse/tests/ac_adapter.rs`, 1/1).
- Matrix: `ac-adapter pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`_PSR` AML evaluation, power-supply registration,
notify handling.
