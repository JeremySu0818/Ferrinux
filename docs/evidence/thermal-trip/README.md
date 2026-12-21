# `_CRT`/`_HOT` trip evaluation

Unit id `thermal-trip`. Image `395ea8f3…`
(`dist/build-record-thermal-trip.json`).

## What landed

`acpi_thermal_get_critical_trip` + `acpi_thermal_get_hot_trip`
in `acpi-parse::thermal_zone` (thermal.c:347-390),
with `celsius_to_deci_kelvin` (units.h): crt override,
`crt == -1` disable, ≤2732 dK invalid gate.

## Verification

- Host cells (`acpi-parse/tests/thermal_zone.rs`, 9/9).
- Matrix: `thermal-trip pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_critical_trip_temp` / `acpi_hot_trip_temp`
AML evaluation (caller-supplied results).
