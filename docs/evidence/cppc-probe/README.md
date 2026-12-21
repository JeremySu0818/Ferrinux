# CPPC `_CPC` probe

Unit id `cppc-probe`. Image `6bc1725a…`
(`dist/build-record-cppc-probe.json`).

## What landed

`acpi-parse::cppc_probe` (drivers/acpi/cppc_acpi.c:777-1010):
`acpi_cppc_processor_probe` — `_CPC` package validation
(short package → -ENODEV; NumEntries range/type; revision
> U8_MAX → -EINVAL; rev < 2; per-revision num-ent rules
with the > v4 superset clamp), per-register integer/GAS
classification (EPP width → -EOPNOTSUPP, PCC subspace
extract/consistency, SystemMemory flexible-address gate,
SystemIO width/address checks, FFH gate, resource-priority
package leg), tail fill, DESIRED_PERF mandatory warning.

## Verification

- Host cells (`acpi-parse/tests/cppc_probe.rs`, 8/8):
  header gates, revision rules, v4 population, PCC
  subspace, EPP width, SystemIO/unsupported space,
  resource-priority, v2 tail fill.
- Matrix: `cppc-probe pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean for the module.

## Recorded absences

`_PSD` parsing, `pcc_data_alloc`, `ioremap`,
`cpc_mark_rmw_lock_users`, the OSC ack / CPU-capability
probes (caller-supplied seams), `cpc_set_desc` per-CPU
store, `_CPC` AML dispatch.
