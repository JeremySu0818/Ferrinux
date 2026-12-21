# `acpi_processor_power_init_bm_check`

Unit id `bm-check`. Image `46cee268…`
(`dist/build-record-bm-check.json`).

## What landed

`acpi_processor_power_init_bm_check` in
`acpi-parse::bm_check`
(arch/x86/kernel/acpi/cstate.c:32-108): UP/Intel
bm_check, Intel Merom+ bm_control clear, Centaur
family/model/stepping gate, Zhaoxin, Zen feature.

## Verification

- Host cells (`acpi-parse/tests/bm_check.rs`, 4/4).
- Matrix: `bm-check pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`cpu_data` / CPUID feature detection (caller-supplied
inputs), C-state entry itself.
