# F.25b — device-mapper + hid + i801_smbus + usbhid + i2c (evidence)

Unit id `f25b-cluster` (maps/upstream-map.toml unit 85). Design:
`docs/design/f25b-cluster.md`. Image `6e62c9a1…`.

## What landed

The golden L350-L355 cluster is FUNCTIONAL, in order:

- `rust/drivers/md` — `dm_register_ioctl` (misc 253/"control"
  + the 4.50.0-ioctl version line).
- `rust/drivers/hid` — `hidraw_init` (raw HID events driver
  print) + `usbhid_init_print` (USB HID core driver).
- `rust/drivers/i2c` — `i801_probe` (enable, SMBHSTCFG host
  enable, FEATURE_IRQ determination, print line) + the
  SMBus byte-read transaction + `spd_mem_type_line`.
- Payload `f25b_cluster`: dm → hidraw → i801 (devfn 0xfb,
  `pci_assign_irq` pin 1 → GSI 17) → usbhid (F.25a USB
  registry) → the DMI memdev walk over the F.16c model for
  the SPD type line.

## Functional witnesses (this run)

- m4096 reg boot: all six lines byte-identical to the golden,
  in order, zero sentinels, reached-model. The SPD type 0x07
  comes from the live DMI memdev model (not a hardcoded
  constant — the walk skips size-0 and type <= 0x02 entries).
- All six spot boots: the cluster present, zero sentinels.
- compare_boot DIFF-PASS ×2; 8 window-checker runs rc=0 (no
  harness change); identity diffs vs the matrix-f25a
  baselines = permitted classes only.
- Matrix: label **f25b pass=20 fail=0 (of 20)** on image
  `6e62c9a1…` (`/tmp/opencode/matrix-f25b/`; all 8 boots
  reached-model on first attempt).

## Files

- `f25b-{reg,flag}{4096,2048}.log`, `f25b-reg{512,256}.log` —
  spot boots (flag = bare `ferrinux.meminfo`).
- `f25b-cmp-4096-compare_boot.txt`,
  `f25b-cmp-2048-compare_boot.txt` — DIFF-PASS ×2.
- `f25b-cmp-{4096,2048}-check_{meminfo,zonemap,rcu_window,cmdline_logbuf}.txt`
  — 8 window-checker runs rc=0.
- `f25b-reg{256,512}-identity.diff` — vs the matrix-f25a
  baselines, permitted classes only.

## Honest absences

The i2c transaction engine (block/I2C modes, PEC, host
notify); SPD instantiation paths; hidraw/usbhid probe paths.
