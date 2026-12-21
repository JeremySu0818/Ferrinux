# acpi_processor_get_info identity half

Unit id `proc-info`. Image `302e730a…`
(`dist/build-record-proc-info.json`).

## What landed

`acpi-parse::processor_info` (acpi_processor.c:276-415):
HID dispatch (LNXCPU proc_id / ACPI0007 _UID), the
duplicate gate, `acpi_get_phys_id` → `acpi_map_cpuid`,
the UP no-MADT fallback, first-processor _PCT leg,
PBLK/throttling + _SUN.

## Verification

- Host cells (`acpi-parse/tests/processor_info.rs`,
  3/3): Processor-object leg, _UID + duplicate gate,
  UP fallback + first-processor legs.
- Matrix: `proc-info pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`_PDC`/`_OSC` probes, idle-state probing, cpu-device
binding (`acpi_processor_add`), `_PCT` cpufreq
registration body.
