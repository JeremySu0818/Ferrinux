# Runtime ACPI table registry lifecycle

Unit id `tbregistry`. Image `07662d31…`
(`dist/build-record-tbregistry.json`).

## What landed

`acpi-acpica::tbregistry` (tbdata.c / tbinstal.c / tbxfload.c) on
the F.15a `RootTableList`/`TableDesc` substrate:

- `parse_table_header` / `acquire_temp_table` — the 36-byte
  header read through the `TableSource` seam (physical origin;
  virtual origins take the upstream `AE_BAD_PARAMETER` legs).
- `verify_temp_table` — length + expected-signature legs,
  streaming checksum verification (allocation-free), the
  duplication check (verified-only compare; loaded →
  `AE_ALREADY_EXISTS`, verified-unloaded → `AE_CTRL_TERMINATE`),
  `TABLE_IS_VERIFIED` on success.
- `install_table` / `install_standard_table` — next-descriptor
  allocation (resize refusal → `AE_SUPPORT`), the SSDT-disable
  skip leg, the terminate-leg reinstall returning the existing
  index.
- `get_table` / `get_table_with_length` — signature+instance
  lookup with the exact-length requirement.
- `uninstall_table` (in-place invalidate), `mark_loaded`
  (namespace-load completion seam), `unload_table` (DSDT-owner
  index 1 → `AE_TYPE`), `notify_table` (no-handler no-op).

Payload: `f15a_acpi_boot_table_init` exercises the registry
over the LIVE installed list — FACP/DSDT lookups, length
gates, acquire+verify of the live FACP (family-dependent
verify outcome), reinstall on a scratch copy, DSDT-unload
refusal, scratch uninstall. Silent upstream; fail-loud
state gates only (`reg-*` sentinels).

## Verification

- Host cells (`acpi-acpica/tests/tbregistry_cells.rs`, 6/6):
  roundtrip, bad-checksum refusal, duplication both branches,
  uninstall/unload, header/acquire error legs, SSDT-disable.
- Matrix: `tbregistry pass=20 fail=0 (of 20)`.
- Workspace tests green (one pre-existing parallel-run flake
  in `kobject::cleanup_calls_release_and_frees_name`, green
  5/5 in isolation, untouched by this unit); `acpi-acpica`
  clippy-clean.

## Recorded absences

Full-body `memcmp` in the duplication compare (header
identity used — body seam), `acpi_tb_resize_root_table_list`
(non-resizable static list), `acpi_tb_override_table` (no
host override handler), `acpi_tb_unload_table` namespace
unload, table handlers (`acpi_tb_notify_table` consumers),
and virtual-origin table bodies.
