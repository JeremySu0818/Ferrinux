# `_PPC` platform limit + `ppc_has_changed`

Unit id `ppc`. Image `8ae09ef5…`
(`dist/build-record-ppc.json`).

## What landed

`acpi_processor_get_platform_limit` +
`acpi_processor_ppc_has_changed` in
`acpi-parse::perflib` (processor_perflib.c:51-152):
`AE_NOT_FOUND` handling, current/out-of-range
no-ops, QoS value derivation, `_OST` notification
gating.

## Verification

- Host cells (`acpi-parse/tests/perflib.rs`, 10/10).
- Matrix: `ppc pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`_PPC` AML evaluation, `freq_qos_update_request`
and `cpufreq_update_limits` (seams), `_OST`
evaluation.
