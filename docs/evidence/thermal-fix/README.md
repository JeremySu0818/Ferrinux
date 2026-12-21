# Thermal AML dependency fix + offset heuristic

Unit id `thermal-fix`. Image `eded2fba…`
(`dist/build-record-thermal-fix.json`).

## What landed

`acpi_thermal_aml_dependency_fix` + `acpi_thermal_guess_offset`
in `acpi-parse::thermal_zone` (drivers/acpi/thermal.c:711-747):
the `_CRT`/`_HOT`/`_PSV`/`_ACx`/`_TMP` evaluation order
and the 273.1/273.2 Kelvin-offset heuristic.

## Verification

- Host cells (`acpi-parse/tests/thermal_zone.rs`, 5/5).
- Matrix: `thermal-fix pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
