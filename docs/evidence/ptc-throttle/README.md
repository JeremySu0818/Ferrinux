# PTC throttling get/set

Unit id `ptc-throttle`. Image `c32f2419…`
(`dist/build-record-ptc-throttle.json`).

## What landed

`acpi-parse::ptc_throttling`
(drivers/acpi/processor_throttling.c:772-1050):
SystemIO status decode / control encode, MSR seams,
`acpi_get_throttling_state` / `acpi_get_throttling_value`
(incl. the `state <= state_count` quirk),
`acpi_processor_get_throttling_ptc` (reset-on-invalid)
and `acpi_processor_set_throttling_ptc` gates.

## Verification

- Host cells (`acpi-parse/tests/ptc_throttling.rs`,
  5/5): decode/encode, MSR seams, mapping + quirk,
  get reset paths, set gates.
- Matrix: `ptc-throttle pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.

## Recorded absences

`__acpi_processor_set_throttling` multi-CPU
coordination, `acpi_throttling_rdmsr`/`wrmsr` Intel
feature checks, notifier dispatch.
