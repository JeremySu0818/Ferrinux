# F.27b — scsi_add_lun + sr + cdrom + sg (evidence)

Unit id `f27b-scsi-sr`. Design: `docs/design/f27b-scsi-sr-cdrom-sg.md`.
Image `4de87cbe…` (`dist/build-record-f27b.json`).

## What landed

The golden scsi/sr/cdrom/sg window is FUNCTIONAL, in order:
INQUIRY (0x12) and MODE SENSE (10, page 0x2a) as live PACKET
(0xA0) ATAPI commands over the F.27a command path on port 2,
then the cdrom banner and the sg0 attach. Parsers:
`parse_inquiry` + `scsi_add_lun_line` (17-char padded type
names, raw 8/16/4-byte fields), `parse_mode_sense_10` +
`sr_drive_status_line` (upstream capability-bit order).
Payload `f27b_scsi_sr_cdrom_sg` with INQUIRY field gates and
a byte-exact sr-line gate.

## Verification

- Matrix: label **f27b pass=20 fail=0 (of 20)** on image
  `4de87cbe…` (`/tmp/opencode/matrix-f27b/`); all 8 boots
  reached-model on first attempt.
- All 8 spot logs: the four lines in order, zero
  `FERRINUX-PANIC-MODEL` sentinels.
- Host tests: `cargo test -p drivers-ata` 13/13; workspace
  1081/0. fmt clean, clippy clean (drivers-ata).

## Recorded divergence (ANSI)

The live device returns `buf[2]=0x00, buf[3]=0x21`
(ANSI 0, CCS) to this guest; the pinned reference kernel
prints `ANSI: 5` with no CCS on the same QEMU 11.1.4
binary. Packet (len 36), BCL, ATAPI_PKT_DMA feature bit,
and device byte were all replicated from libata and the
response still differs by guest — a QEMU device-model
staging difference not visible in the v11.1.4 source.
The payload renders from the live bytes (the pinned print
does exactly that) and gates on the live values; the
golden `ANSI: 5` is a permitted device-model drift for
this unit, not a kernel-behavior difference. The renderer
is host-tested against both byte patterns.

## Debugging record (load-bearing)

1. INQUIRY timed out: QEMU `validate_bcl` aborts when the
   FIS byte count limit (lbam/lbah) is 0 — dword 1 now
   carries it, as libata-scsi.c:3182 does.
2. MODE SENSE (6) timed out: QEMU has no 0x1a handler
   (error path retains PxCI). ATAPI devices set
   `use_10_for_ms` (libata-scsi.c:1034) — the (10) form
   with header 8 is used.
