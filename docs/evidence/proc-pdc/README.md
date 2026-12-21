# _PDC handshake

Unit id `proc-pdc`. Image `1d0c0caa…`
(`dist/build-record-proc-pdc.json`).

## What landed

`acpi-parse::processor_pdc` (processor_pdc.c):
`acpi_set_pdc_bits`, `acpi_processor_alloc_pdc`,
`acpi_processor_eval_pdc`, `acpi_processor_set_pdc`
with the `arch_has_acpi_pdc` gate.

## Verification

- Host cells (`acpi-parse/tests/processor_pdc.rs`, 2/2):
  buffer layout, gate/eval/failure legs.
- Matrix: `proc-pdc pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`arch_acpi_set_proc_cap_bits` Intel flag computation
(caller-supplied bits), AML `_PDC` dispatch,
`acpi_early_processor_set_pdc` namespace walk.
