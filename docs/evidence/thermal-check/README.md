# `acpi_thermal_check_fn` count gate

Unit id `thermal-check`. Image `1ac4d08e…`
(`dist/build-record-thermal-check.json`).

## What landed

`ThermalCheckCount::run_check` in
`acpi-parse::thermal_zone` (drivers/acpi/thermal.c:747):
the `refcount_dec_not_one` bail + decrement/update/
re-increment cycle.

## Verification

- Host cells (`acpi-parse/tests/thermal_zone.rs`, 6/6).
- Matrix: `thermal-check pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.
