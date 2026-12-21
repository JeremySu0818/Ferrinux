# Thermal trip init + passive params

Unit id `thermal-init`. Image `4f921f7c…`
(`dist/build-record-thermal-init.json`).

## What landed

`passive_trip_params_init` + `acpi_thermal_init_trip`
in `acpi-parse::thermal_zone` (thermal.c:380-459):
`_TC1`/`_TC2` required, `_TFP` preferred over
`_TSP*100`; psv/act overrides and disable gates.

## Verification

- Host cells (`acpi-parse/tests/thermal_zone.rs`, 11/11).
- Matrix: `thermal-init pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.

## Recorded absences

`update_trip_devices` device binding (callback seam),
`_TC1`/`_TC2`/`_TFP`/`_TSP`/`_PSV`/`_ACx` AML
evaluation.
