# faux_device_create / destroy

Unit id `faux-dev`. Image `686f9c4f…`
(`dist/build-record-faux-dev.json`).

## What landed

`drivers/base/faux.rs`: `FauxHooks` (init/exit) on the
device record, `faux_bus_probe` / `faux_bus_remove`
dispatching the hooks, `faux_device_create_with_groups`
/ `faux_device_create` (initialize → add → driver-bound
verify, teardown on failure) and `faux_device_destroy`
(drivers/base/faux.c:126-233).

## Verification

- Host cells (`drivers/base/tests/devcore_tests.rs`,
  4 faux tests): bind-on-success, probe-failure
  teardown, no-root refusal, destroy exit hook.
- Matrix: `faux-dev pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-base` clippy-clean.

## Recorded absences

Sysfs attribute groups (`groups` param), `dev_set_name`
vsprintf leg (name arrives pre-set), PM-not-required
state.
