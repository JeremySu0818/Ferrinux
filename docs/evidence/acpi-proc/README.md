# ACPI scan-handler registry + processor glue

Unit id `acpi-proc`. Image `b66fdbe4…`
(`dist/build-record-acpi-proc.json`).

## What landed

`acpi-parse::scan_handlers` (drivers/acpi/scan.c:89-109,
drivers/acpi/acpi_processor.c:640-800):

- `ScanHandlerRegistry`: registration order, null
  refusal, hotplug profile recording, first-match HID
  lookup.
- `processor_handler` (LNXCPU/ACPI0007, hotplug) and
  `processor_container_handler` (ACPI0010).
- `ProcessorIdTracker`: unique/duplicate bookkeeping
  over NR_CPUS=64.
- `acpi_processor_init` orchestration (duplicate check,
  both registrations, PCC probe outcome).

## Verification

- Host cells (`acpi-parse/tests/scan_handlers.rs`, 3/3):
  registration/match/profile, duplicate bookkeeping,
  init orchestration.
- Matrix: `acpi-proc pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_processor_add` attach body (_PDC/_OSC/idle
states), the namespace walk + AML evaluation feeding
the duplicate check, PCC cpufreq registration, and the
hotplug `post_eject` leg.
