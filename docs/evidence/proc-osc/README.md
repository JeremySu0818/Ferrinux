# Processor _OSC

Unit id `proc-osc`. Image `610d220d…`
(`dist/build-record-proc-osc.json`).

## What landed

`acpi-parse::processor_osc` (acpi_processor.c:520-635,
bus.c:199-326): `processor_physically_present`,
`acpi_eval_osc` packing, `acpi_run_osc` (reusing
`crate::osc`'s `guid_le`/`osc_error_check`),
`acpi_processor_osc` context build.

## Verification

- Host cells (`acpi-parse/tests/processor_osc.rs`, 3/3):
  presence by type, param packing, error-bit gating.
- Matrix: `proc-osc pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean. The
  pre-existing F.9c-1 `osc.rs` is untouched.

## Recorded absences

AML `_OSC` dispatch via `exec.rs` (closure seam here),
`acpi_early_processor_osc` namespace walk, Xen
dom0 presence override.
