# F.25b — device-mapper + hid + i801_smbus + usbhid + i2c (FINAL design)

Landed unit: `f25b-cluster` (maps/upstream-map.toml unit 85).
Golden witnesses: L350-L355 (device-mapper version print,
raw HID events driver, i801_smbus probe, usbhid registration
pair, i2c SPD type line) after the banner cluster.

## 1. The C call chain (line-verified, 7.3.9)

Initcall order (link order, device_initcall level):

1. **device-mapper** (`dm.c:269` `dm_init` → `_inits[]` →
   `dm_register_ioctl` (dm-ioctl.c:2310-2325)):
   `misc_register(&_dm_misc)` (minor 253, "control") +
   `DMINFO("%d.%d.%d%s initialised: %s", 4, 50, 0,
   "-ioctl (2025-04-28)", "dm-devel@lists.linux.dev")`.
2. **hidraw** (`hidraw.c:680-695`): class_register + cdev_add
   + `pr_info("raw HID events driver (C) Jiri Kosina")`.
3. **i801_smbus** (`i2c-i801.c` `i801_probe`): pci_enable_device,
   SMBBAR resource check, `i801_enable_host` (SMBHSTCFG bit 0),
   FEATURE_IRQ determination (id-table driver_data ICH9
   FEATURES_ICH5 AND `dev->irq != IRQ_NOTCONNECTED` — the IRQ
   is assigned by `pci_assign_irq` before probe), then
   `pci_info(dev, "SMBus using %s", FEATURE_IRQ ? "PCI
   interrupt" : "polling")`.
4. **usbhid** (`usbhid/hid-core.c:1710` `hid_init`):
   `hid_quirks_init` + `usb_register(&hid_driver)` (the
   `usbcore:` print) + `pr_info("usbhid: USB HID core
   driver")`.
5. **SPD probe** (`i2c_register_spd`, i2c-smbus.c:369+):
   walks the DMI memory devices (`dmi_memdev_handle` /
   `dmi_memdev_size` / `dmi_memdev_type`); the memory type
   comes from DMI, NOT from an SMBus read. Common type 0x07
   (the fixture's DMI type) is not in the switch → `dev_info(
   "Memory type 0x%02x not supported yet, not instantiating
   SPD")`. (An initial SMBus-transaction implementation was
   wrong — the host never completes; the DMI walk is the
   pinned C path.)

## 2. Implementation

- `rust/drivers/md` — `dm_register_ioctl` (misc 253/"control"
  via the `block` crate's MiscRegistry + the version line).
- `rust/drivers/hid` — `HidrawState` + `hidraw_init` (print) +
  `usbhid_init_print`.
- `rust/drivers/i2c` — `I801_ID_TABLE` (ICH9 FEATURES_ICH5),
  `i801_probe` (enable, SMBHSTCFG host enable, BAR check,
  FEATURE_IRQ determination, print line), `i801_read_byte`
  (the SMBus byte-read transaction, host-tested), `spd_mem_type_line`
  (the known/unknown switch).
- Payload `f25b_cluster` after `f25a_driver_banners`: dm →
  hidraw → i801 (devfn 0xfb, `pci_assign_irq` pin 1 → GSI 17
  pinned fixture entry) → usbhid (into the F.25a USB registry)
  → the DMI memdev walk over the F.16c model → the SPD print.

## 3. Honest absences (recorded)

- The i2c adapter's full transaction engine (block/I2C modes,
  PEC, host notify).
- The SPD instantiation paths (DDR/DDR4/DDR5 device creation).
- hidraw/usbhid probe paths (no HID devices attach).

## 4. Harness impact: NONE

The cluster sits after the banner cluster, outside every
checker window (verified: 8 window-checker runs +
compare_boot DIFF-PASS unchanged; identity diffs vs the
matrix-f25a baselines are permitted classes only).

## 5. Verification plan

- fmt clean; clippy exactly the 8 baseline payload sites + clean
  new crates; workspace tests.
- Spot boots (zero sentinels, reached-model, the six lines in
  order): reg/flag × 4096 + 2048, reg × 512/256.
- compare_boot DIFF-PASS (m4096 + defconfig); 8 window-checker
  runs rc=0.
- Matrix f25b: 8 boots × {reg,flag} × {256,512,2048,4096},
  20 comparisons.
