# `acpi_processor_stop` sequence

Unit id `proc-stop`. Image `85e900c2…`
(`dist/build-record-proc-stop.json`).

## What landed

`acpi_processor_stop` in `acpi-parse::power_exit`
(drivers/acpi/processor_driver.c:186): notify
removal, power/CPPC/thermal exit order, no-device
gate.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 13/13).
- Matrix: `proc-stop pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
