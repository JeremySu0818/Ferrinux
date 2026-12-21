# PLATFORM_DEVID_AUTO

Unit id `devid-auto`. Image `4f58af69…`
(`dist/build-record-devid-auto.json`).

## What landed

- `drivers/base/ida.rs`: the `ida` allocator subset
  (bitmap, lowest-free `ida_alloc`, `ida_free`,
  `ida_destroy`).
- `DeviceModel.devid_ida` = the global
  `platform_devid_ida`.
- `PlatformDeviceInit.id_auto` + the
  `"<name>.<id>.auto"` naming and ida-free unwind on
  every failure path (platform.c:792-803, 835-841).

## Verification

- Host cells: lowest-free ids 0, 1 with `.auto`
  names (`drivers/base/tests/devcore_tests.rs`).
- Matrix: `devid-auto pass=20 fail=0 (of 20)`; workspace
  tests green; clippy clean.
