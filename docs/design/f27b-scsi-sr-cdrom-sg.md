# F.27b — scsi_add_lun + sr + cdrom + sg (golden L391–L394)

Golden window (reference-m4096-boot.log):

```
scsi 2:0:0:0: CD-ROM            QEMU     QEMU DVD-ROM     2.5+ PQ: 0 ANSI: 5
sr 2:0:0:0: [sr0] scsi3-mmc drive: 4x/4x cd/rw xa/form2 tray
cdrom: Uniform CD-ROM driver Revision: 3.20
sr 2:0:0:0: Attached scsi generic sg0 type 5
```

## Functional chain (pinned source)

- `scsi_add_lun` (drivers/scsi/scsi_scan.c:880): after the
  INQUIRY exchange, `sdev_printk("%s %.8s %.16s %.4s PQ: %d
  ANSI: %d%s\n", scsi_device_type(type), vendor, model, rev,
  PQ, ANSI, CCS?)`. INQUIRY layout (scsi_common.h): vendor
  bytes 8–15, model 16–31, revision 32–35; type from byte 0
  (5 = CD/DVD), PQ `(inq[0] >> 5) & 7`, ANSI `inq[2] & 7`.
- `sr_probe` → `get_capabilities` (drivers/scsi/sr.c:813):
  TEST UNIT READY, then `scsi_mode_sense(db=0, page 0x2a,
  len 128)` (scsi_lib.c:2364 — MODE SENSE (6) 0x1a, CDB[4]=len
  when len ≤ 255 and !use_10_for_ms). Parse: data.length =
  buffer[0]+1, header 4, block-descriptor length buffer[2];
  n = 4 + bdl; `scsi3-mmc drive: %dx/%dx %s%s%s%s%s%s` from
  be16(buffer[n+14])/176, be16(buffer[n+8])/176, capability
  bits at n+2/n+3/n+4/n+5, loadmech = buffer[n+6] >> 5.
  Prints via `sr_printk` → `sdev_printk` prefix `sr 2:0:0:0:`.
- `cdrom_init` (drivers/cdrom/cdrom.c:596): `Uniform CD-ROM
  driver Revision: 3.20` (REVISION macro, cdrom.c:238).
- `sg_add` (drivers/scsi/sg.c:1544): `Attached scsi generic
  sg%d type %d` (sdp->index, sdev->type).

All four lines are produced from live ATAPI exchanges over
the F.27a command path, not from constants: INQUIRY and
MODE SENSE are issued as PACKET (0xA0) commands with the CDB
in the command table at offset 32 (libahci.c `ahci_qc_prep`),
data collected from the FIS receive buffer.

## Implementation plan

`rust/drivers/ata/src/lib.rs`:

- `ata_atapi_command(io, bar, port_no, scratch_dma, scratch,
  cdb: &[u8; 12], max_polls) -> Result<[u8; 256], i32>`:
  slot-0 header (cfl=5 | ATAPI | PREFETCH), Register-H2D FIS
  with command 0xA0, CDB copied to command-table offset
  `AHCI_CMD_TBL_CDB` = 0x40 (pinned ahci.h — 32 was a design
  error, corrected before coding), PxCI issue, PxCI-clear
  completion, PRDT data collection (≤ 256 bytes).
- `parse_inquiry` + `scsi_add_lun_line`: type/vendor/model/
  revision/PQ/ANSI → the scsi line (host-tested against the
  QEMU DVD-ROM fixture values).
- `parse_mode_sense_2a` + `sr_drive_status_line`: the
  capabilities parse + loadmech table → the sr line
  (host-tested with a synthesized QEMU-shaped mode page;
  the boot gate pins `4x/4x cd/rw xa/form2 tray`).

Payload `f27b_scsi_sr_cdrom_sg` (after `f27a_port_probe`):
reuse the F.27a scratch/BAR5 setup for port 2; INQUIRY →
scsi line; MODE SENSE → sr line; cdrom banner (registration
state); sg line (sg0, type 5). Fail-loud fixture gates via
`panic_model_scsi`.

## Verification

(pending — filled after boot + matrix f27b)
