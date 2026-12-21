# `acpi_processor_setup_lpi_states` mapping

Unit id `cpuidle-lpi`. Image `6fbab116…`
(`dist/build-record-cpuidle-lpi.json`).

## What landed

`acpi_processor_setup_lpi_states` in
`acpi-parse::power_exit` (processor_idle.c:924):
`LPI-%d` naming, residency/latency copy, arch flags,
RCU_IDLE for non-zero FFH states, safe_state_index
tracking.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 5/5).
- Matrix: `cpuidle-lpi pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`arch_get_idle_state_flags` (seam), `acpi_idle_lpi_enter`,
driver state-table registration.
