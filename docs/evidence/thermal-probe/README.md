# Thermal probe trip-table build

Unit id `thermal-probe`. Image `ac245ea4…`
(`dist/build-record-thermal-probe.json`).

## What landed

`acpi_thermal_probe_trip_table` in
`acpi-parse::thermal_zone` (drivers/acpi/thermal.c:856-888):
critical, hot, passive, then actives until the first
invalid one.

## Verification

- Host cells (`acpi-parse/tests/thermal_zone.rs`, 8/8
  incl. order, hole-stop, empty table).
- Matrix: `thermal-probe pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.

## Recorded absences

`_CRT`/`_HOT` evaluation (`acpi_thermal_get_critical_trip`
/ `get_hot_trip`), `_SCP` cooling-mode set, zone
registration.
