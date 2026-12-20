# F.25a — the driver-banner cluster (FINAL design)

Landed unit: `f25a-banners` (maps/upstream-map.toml unit 84).
Golden witnesses: L341-L343 (`driver version 1.30`, `usbcore:
registered new interface driver usblp`, `usbcore: registered new
interface driver usb-storage`), the first device_initcall-era
registrations after the e1000e probe.

## 1. The C call chain (line-verified, 7.3.9)

- **sky2** (`drivers/net/ethernet/marvell/sky2.c:5140-5154`):
  `pr_info("driver version " DRV_VERSION "\n")` (DRV_VERSION
  "1.30") + `sky2_debug_init()` + `pci_register_driver`. The
  fixture has no Marvell Yukon device — registration is the
  whole boot effect.
- **usblp** (`drivers/usb/class/usblp.c`): `module_usb_driver`
  → `usb_register_driver(&usblp_driver)` → the print at
  `drivers/usb/core/driver.c:1089`:
  `"%s: registered new interface driver %s"` (usbcore_name,
  driver name).
- **usb-storage** (`drivers/usb/storage/usb.c`):
  `module_usb_stor_driver` → `usb_stor_init` →
  `usb_register_driver(&usb_storage_driver)` (same print).

Order is the link order of the device_initcall table: sky2
(net) before the USB class/storage drivers.

## 2. Implementation

- `rust/drivers/net/ethernet/marvell` — `sky2_init_module`
  (version print line + the `sky2_driver` record with the
  Yukon-2 id table) + `pci_match_id`.
- `rust/drivers/usb` — `UsbDriverRegistry` (`usb_register_driver`
  / `usb_deregister`, duplicate-name -EINVAL) + `usblp_register`
  + `usb_storage_register` (returning the driver name for the
  print).
- Payload `f25a_driver_banners` (after `f24b_net_init`): the
  sky2 print re-earned from the init call, then the two USB
  registrations with the `usbcore:` print per successful
  registration; registry-count gate (2).

## 3. Honest absences (recorded)

- The probe/disconnect paths of all three drivers (no fixture
  hardware matches any of them).
- `sky2_debug_init` (debugfs — no observable output).

## 4. Harness impact: NONE

The cluster sits after the e1000e probe, outside every
checker window (verified: 8 window-checker runs + compare_boot
DIFF-PASS unchanged; identity diffs vs the matrix-f24b2
baselines are permitted classes only).

## 5. Verification plan

- fmt clean; clippy exactly the 8 baseline payload sites + clean
  new crates; workspace tests.
- Spot boots (zero sentinels, reached-model, the three banner
  lines in order): reg/flag × 4096 + 2048, reg × 512/256.
- compare_boot DIFF-PASS (m4096 + defconfig); 8 window-checker
  runs rc=0.
- Matrix f25a: 8 boots × {reg,flag} × {256,512,2048,4096},
  20 comparisons.
