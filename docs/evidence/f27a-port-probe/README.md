# F.27a — AHCI port probe + IDENTIFY (evidence)

Unit id `f27a-port-probe`. Design: `docs/design/f27a-port-probe.md`.
Image `775b2d62…` (`dist/build-record-f27a.json`).

## What landed

The golden L381–L390 window is FUNCTIONAL, in order: six
`ataN: SATA link down/up` lines from live post-hardreset
PxSSTS/PxSCTL, then the up port's IDENTIFY DEVICE trio
(`ATAPI: QEMU DVD-ROM, 2.5+, max UDMA/100` / `applying bridge
limits` / `configured for UDMA/100`) decoded from the live
512-byte IDENTIFY block (word-88 UDMA modes, port
intersection, knobble cap).

## Verification

- Matrix: label **f27a pass=20 fail=0 (of 20)** on image
  `775b2d62…` (`/tmp/opencode/matrix-f27a/`); all 8 boots
  reached-model on first attempt.
- All 8 spot logs: 6 link lines + the IDENTIFY trio,
  zero `FERRINUX-PANIC-MODEL` sentinels.
- Host tests: `cargo test -p drivers-ata` 13/13 (5 ahci_probe
  + 8 ata_port_probe); workspace 1081/0.
- fmt clean, clippy clean for `drivers-ata`.
  (`kernel-x86-64` host clippy is the known panic=abort
  limitation; the xtask x86_64-unknown-none build is the gate.)

## Debugging record (load-bearing)

The first boot failed on IDENTIFY (PxCI retained, tfdata
ERR). Two pinned-header bugs, both encoded in the first host
test draft:

1. `ATA_CMD_ID_ATAPI` was `0x12` (GET PHYS ELEMENT STATUS);
   pinned `ata.h` says `0xA1` (IDENTIFY PACKET DEVICE).
2. The command byte was stored in FIS dword 1 (byte 4,
   LBA-low) instead of dword 0 bits 16-23; the HBA executed
   cmd `0x00` (QEMU trace witness). Physical readback after
   the failure proved memory correct, ruling out cache
   coherency; `wbinvd` + `compiler_fence` + volatile
   read-back were added anyway for the DMA ordering.

Plus the mode bug: UDMA modes are word **88** (gated by
word 53 bit 2), not word 63 (MWDMA). `parse_identify` now
implements `ata_id_xfermask` + port intersection + knobble.
