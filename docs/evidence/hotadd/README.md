# `acpi_processor_hotadd_init`

Unit id `hotadd`. Image `88dc9a65…`
(`dist/build-record-hotadd.json`).

## What landed

`acpi_processor_hotadd_init` in
`acpi-parse::processor_add` (acpi_processor.c:227):
invalid phys_id gate, map → publish → arch-register
sequence with reverse unwinding (unmap, processors
slot clear).

## Verification

- Host cells (`acpi-parse/tests/processor_add.rs`, 4/4
  incl. all unwind paths).
- Matrix: `hotadd pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_map_cpu` / `arch_register_cpu` arch legs (seams),
cpu_maps lock.
