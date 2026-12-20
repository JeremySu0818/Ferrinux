# F.27a — AHCI port probe: link status + IDENTIFY

Golden window: L381–L390 (reference-m4096-boot.log):

```
ata1: SATA link down (SStatus 0 SControl 300)
ata2: SATA link down (SStatus 0 SControl 300)
ata3: SATA link up 1.5 Gbps (SStatus 113 SControl 300)
ata3.00: ATAPI: QEMU DVD-ROM, 2.5+, max UDMA/100
ata3.00: applying bridge limits
ata3.00: configured for UDMA/100
```

(plus ata4–ata6 down lines, in the same window.)

## Functional chain (pinned source)

`ata_port_probe` (libata-core.c) → per-port `ata_eh_reset`
(libata-eh.c) → `ahci_hardreset` (libahci.c: COMRESET, wait
PxSSTS DET=3 + IPM=1) → `ahci_postreset` → `sata_print_link_status`
(the L381–L386 lines, printed unconditionally from the *post-reset*
PxSSTS/PxSCTL) → `ata_dev_identify` → IDENTIFY DEVICE via the AHCI
command path (`ahci_qcmd` → command header + Register-H2D FIS in
the command table → PxCI issue; data FIS collected from the
256-byte FIS receive buffer) → `ata_dev_info` (the ata3.00 trio,
`ata_dev_xfer_setup` UDMA mask + the `ata_read_log_dma`/`bridge
limits` print).

## Implementation

`rust/drivers/ata/src/lib.rs` (crate `drivers-ata`):

- Register constants per `drivers/ata/ahci.h` (CAP 0x00, CTL 0x04,
  IRQ_STAT 0x08, PORTS_IMPL 0x0c, VERSION 0x10, CAP2 0x24; port
  registers at BAR5+0x100+port*0x80; `ProbeIo::mmio_*` takes
  BAR5-relative offsets).
- `ahci_port_start`: program PxCLB/PxFB (+64-bit hi), PxCMD
  FIS_RX then START (ahci_start_fis_rx/ahci_start_engine), then
  `ahci_power_up` (SSS spin-up, ICC active).
- `ahci_hardreset`: PxSCTL DET=COMRESET; poll PxSSTS DET=3 +
  IPM=1; then PxSCTL IPM=active (3<<8) — the follow-up that
  makes the postreset SControl read 0x300 on the up port.
- `ata_identify_device`: slot-0 command header
  (`cfl=5 | ATAPI | PREFETCH`), Register-H2D FIS in the
  `ata_tf_to_fis` byte layout (byte0 0x27, byte1 command bit
  0x80, byte2 command 0xA1, control 0), PxCI issue; completion
  on PxCI bit 0 clearing (PxTFD idles transiently between FIS).
  Data FIS (type 0x47) payload dwords 1..4 reassembled into
  the 512-byte IDENTIFY block; `filled != 512` → `-EIO`.
- `parse_identify` / `ata_dev_info_lines` / `sata_print_link_status_line`
  / `ata_sstatus_online` / `udma_mode_string`: IDENTIFY word
  parsing (ATAPI class word 0, model words 27–46, firmware
  words 23–26, UDMA mask word 63) and the three print renderers.
- Host tests: `rust/drivers/ata/tests/ata_port_probe.rs`
  (link lines, golden IDENTIFY parse + dev-info lines,
  hardreset poll, port-start register programming).

Payload `f27a_port_probe` (`rust/arch/x86/kernel/kernel-x86-64/src/main.rs`,
wired after `f26b_tail_remainder()`): for each of the six ports,
`ahci_port_start` → best-effort `ahci_hardreset` → read
PxSSTS/PxSCTL and print the link line → if online, IDENTIFY +
the device prints, with a fixture gate (ATAPI QEMU DVD-ROM
2.5+ UDMA/100, exactly one up port: port 2) via
`panic_model_portprobe`. The DMA buffers are a
`#[repr(align(1024))]` static (`F27A_SCRATCH`: command list
1024 B + FIS receive buffer 256 B + command table 256 B),
identity-mapped so virtual == physical; alignment is
required by the AHCI spec (PxCLB 1024 B, PxFB 256 B).

## Debugging record

1. Pre-reset link print: SControl read 0 (pre-hardreset) vs
   golden 0x300 — fixed by printing after start+hardreset
   (the C postreset order).
2. PxTFD-idle completion: transient idle between FIS returned
   before data arrived — fixed by PxCI-clear completion.
3. Register-H2D FIS dword layout: command was placed in dword
   4 with no command bit — fixed to the `ata_tf_to_fis` byte
   layout (command byte 2, dword0 = 0x8027).
10. (2026-12-21, landed) The #3 fix was never actually in the
    code: `ata_identify_device` stored the command in dword 1
    (byte 4, LBA-low) and left dword 0 = 0x8027 (command byte
    0); the host test asserted the same wrong dword. Live
    QEMU trace (`ide_bus_exec_cmd cmd 0x00`, tfdata 0x441
    ERR, PxCI retained) proved it; physical readback after
    the failure showed correct memory (fis1 = 0xa1 in the
    wrong dword), ruling out cache coherency (wbinvd +
    compiler_fence + volatile read-back added anyway for the
    DMA ordering). Correct: dword0 = 0x27 | (1<<15) |
    (command << 16), dword1 = device byte 0xA0 << 24
    (ata_tf_init, devno 0).
4. Stack DMA buffer: 16-byte alignment only — fixed by the
   1024-byte-aligned static.
5. PxCMD FRO: QEMU ich9 initializes PxCMD to 0x6 (FRO bit 2
   + SPIN_UP) and the read-modify-write start sequence
   preserved the freeze bit, so PxCI was never processed
   (PxTFD 0x441, PxIS TFIS, FIS buffer empty) — fixed by
   writing PxCMD=0 first in `ahci_port_start`. SControl
   read 0x301 for up / 0x1 for down ports — fixed by the
   `sata_link_resume` restore `(sctl & 0x0f0) | 0x300` on
   both hardreset success and timeout.
6. No PRDT: the header/FIS were verified correct on the
   wire (hdr0=0xa5, cmdFis=0x8027/0x12) but PxCI never
   cleared because IDENTIFY is a PIO data command and,
   with n_elem=0, no data path exists — fixed with a
   one-entry PRDT pointing at a 512-byte data buffer,
   data read back from there.
7. ATAPI opts bit: with `AHCI_CMD_ATAPI` set, QEMU copies
   the (zero) ACMD area into the IDE CDB and errors the
   0x12 command (PxTFD ERR, PxCI retained on error) —
   IDENTIFY is `ATA_PROT_PIO`, so opts carry only
   `cfl | n_elem<<16` (header dword 0 also encodes
   prdtl in its upper half).
8. PRDT location: the entry belongs at command-table
   offset `AHCI_CMD_TBL_HDR_SZ` (0x80), not at offset
   32/48 inside the header — `ahci_populate_sglist`
   reads `cfis_addr + 0x80` with `prdtl` from the
   header; with the entry misplaced, PIO data never
   transfers and the device errors.
9. Cache coherency / store ordering: the QEMU trace
   showed our PxCI dispatching `ide_bus_exec_cmd cmd
   0x00` — the HBA read a zero command byte from the
   command table (FIS dword 0 visible, dword 1 not).
   Plain stores may be reordered across the volatile
   PxCI write / `clflush` and may sit in the CPU cache
   while the HBA reads RAM directly. Fixed with
   volatile `store32`/`load32` for all scratch
   programming and read-back, plus `clflush` of the
   header + command table before PxCI issue and of the
   data buffer before read-back (`flush_dma_range`).

## Verification

LANDED: matrix **f27a pass=20 fail=0 (of 20)** on image
`775b2d62…` (all 8 boots first attempt); evidence
`docs/evidence/f27a-port-probe/`; workspace 1081/0;
`cargo test -p drivers-ata` 13/13. The debug record above
grew by item 10 (the dword-0 command-byte bug) during this
landing cycle — the #3 claim was not in the code as first
written.
