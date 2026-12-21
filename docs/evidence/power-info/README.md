# C-state power-info legs

Unit id `power-info`. Image `d2de0397…`
(`dist/build-record-power-info.json`).

## What landed

`acpi-parse::power_info`
(drivers/acpi/processor_idle.c:218-330):
`acpi_processor_get_power_info_fadt` (P_LVL2/P_LVL3
IOPORT states, latency caps, SMP C2_MP gate),
`acpi_processor_get_power_info_default` (C1 HLT +
C0 filler), and the `_CST` dispatch wrapper
(`nocst`/`count` gates, `has_cst`).

## Verification

- Host cells (`acpi-parse/tests/power_info.rs`, 5/5):
  FADT states/desc, latency invalidation, SMP gate,
  default preservation, CST dispatch.
- Matrix: `power-info pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_processor_power_verify` count, `_CST` eval
(separate `processor_cst` module), LPI/FFH legs,
cpuidle registration.
