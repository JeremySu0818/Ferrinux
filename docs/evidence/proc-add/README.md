# acpi_processor_add binding shell

Unit id `proc-add`. Image `be7be3a0…`
(`dist/build-record-proc-add.json`).

## What landed

`acpi-parse::processor_add` (acpi_processor.c:199-224,
419-472): `ProcessorRegistry` per-cpu publication,
`acpi_processor_set_per_cpu` (duplicate-device gate),
`acpi_processor_add` binding shell (identity half →
per-cpu publish → bind, hotadd as honest `-ENODEV`).

## Verification

- Host cells (`acpi-parse/tests/processor_add.rs`, 3/3):
  duplicate gate, bind-on-cpu-device, hotadd absence.
- Matrix: `proc-add pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_processor_hotadd_init`, `_PDC`/`_OSC` probes,
idle-state probing, the processor driver's `.probe()`.
