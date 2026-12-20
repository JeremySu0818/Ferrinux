# F.24a — the AHCI probe cluster (FINAL design)

Landed unit: `f24-ahci` (maps/upstream-map.toml unit 82). Golden
witnesses: L315-L330 (AHCI banner trio + scsi host0-5 + ata1-6).
Pinned device: bus 0, devfn 0xfa (00:1f.2, Intel ICH9 AHCI,
BAR5 0xfebd5000, IRQ line 24).

## 1. The C call chain (line-verified, 7.3.9)

`ahci_init` (ahci.c:2873-3145, `module_init` device_initcall):

1. `pcim_enable_device` — PCI_COMMAND |= IO | MEMORY.
2. `pcim_request_all_regions` + `pcim_iomap(pdev, BAR5)` →
   `hpriv->mmio`.
3. `ahci_save_initial_config` (ahci.c, via
   `ahci_pci_save_initial_config`): `ahci_enable_ahci` (AHCI
   mode) FIRST, then read HOST_CAP/HOST_CAP2/HOST_VERSION/
   HOST_PORTS_IMPL into `hpriv` — the register reads are only
   valid after the mode enable. (The pinned `ahci.h` layout —
   CAP 0x00, CTL 0x04, IRQ_STAT 0x08, PORTS_IMPL 0x0c, VERSION
   0x10, CAP2 0x24 — matches QEMU's ich9 device; an initial
   spec-layout assumption was wrong and was caught by the live
   register dump.)
4. `ahci_pci_reset_controller` → `ahci_reset_controller`
   (libahci.c:983): the global host reset
   (HOST_CTL.HOST_RESET set, poll to clear, 1 s).
5. `ahci_pci_init_controller` → `ahci_init_controller`
   (libahci.c:1305): HCTRL.FRE | HCTRL.IE.
6. `ahci_pci_print_info` (ahci.c:2032): config word 0x0a →
   "SATA"/"IDE"/"RAID"/"unknown" → `ahci_print_info`
   (libahci.c:2630-2690): the three banner lines from the LIVE
   `hpriv->version`/`cap`/`cap2`/`port_map` (HOST_VERSION/HOST_CAP/
   HOST_CAP2/HOST_PORTS_IMPL reads).
7. The driver core's `pci_device_probe` assigns the IRQ
   BEFORE probe (`pci_assign_irq`: PCI_INTERRUPT_PIN → arch
   `map_irq` _PRT → PCI_INTERRUPT_LINE write; the payload pins
   the Q35 fixture entry 00:1f.2 pin 1 → GSI 24 with a sentinel
   on drift — the _PRT parse era is a later unit).
8. `n_ports = max(ahci_nr_ports(cap), fls(port_map))`; per port
   `ata_port_pbar_desc` (abar = `"%s %s%llu@0x%llx"`,
   port = `"%s 0x%llx"` at `0x100 + port_no*0x80`) accumulates
   into `ap->link.eh_info.desc`.
9. `ahci_host_activate` → `ata_host_activate`:
   `ata_host_start` → `ata_port_desc_misc` (append `irq %d` +
   `lpm-pol %d`) → `ata_host_register` → `ata_scsi_add_hosts`
   (`scsi_add_host` per port: global host_no counter, print
   `scsi host%d: %s` with sht->name "ahci") → per-port
   `ata_port_info` (`"%cATA max %s %s"` = "ata%d: SATA max
   UDMA/133 <desc>").

## 2. Implementation

New upstream-aligned crate `rust/drivers/ata` (ahci + libata
subset):

- `AhciHba` (version/cap/cap2/port_map + `compute_n_ports` =
  max(ahci_nr_ports, fls(port_map))).
- `ProbeIo` trait (config read/write + BAR5 MMIO) — the payload
  implements it over the F.9b-1 conf1 ops + physical MMIO; host
  tests over a register file.
- `ahci_reset_controller` (HOST_CTL reset poll → -ETIMEDOUT),
  `ahci_init_controller` (HCTRL.FRE|IE), `ahci_banner_lines`
  (the three banner lines rendered from live state, flags table
  from the pinned ahci.h bit positions), `AtaPortDesc`
  (ata_port_desc space-join accumulation, pbar_desc, desc_misc,
  info_line), `ScsiHostRegistry` (host_no counter),
  `ahci_probe` (enable → BAR-size gate → register reads → reset
  → init → banner → IRQ line → per-port descs → scsi hosts →
  port reports).
- Payload `f24_ahci_probe`: finds devfn 0xfa in the LIVE
  F.9b-2 scan (BAR5 shape gate: MEM + len >= 0x1000), runs the
  probe, gates on the golden family (version 0x00010000, mask
  0x3f, 6 ports, 6 hosts, IRQ 24, 32 slots, 1.5 Gbps), and
  records each output line. The ACPI GSIA line (golden L314)
  is an ACPI GPE-method era — not yet modeled.

## 3. Honest absences (recorded, next sub-units)

- `ahci_enable_ahci`'s retry/WARN_ON leg: the fixture's
  AHCI_EN is already set (read-and-return leg, implemented).
- Device detection (`ata_port_start` / async_port_probe):
  no devices are attached on the fixture (all 6 ports empty).
- `ahci_configure_dma_masks`, `ahci_pci_save_initial_config`,
  `ahci_broken_*` quirk legs, `ahci_set_em_messages` — no
  observable output on this fixture; the DMA-mask state only.
- The e100/e1000/e1000e banner + e1000e probe (golden L331-340,
  F.24b): separate driver registration eras.

## 4. Harness impact: NONE expected

The AHCI cluster sits after the loop line (L313), outside every
existing checker window (the [5] window ends at the first PCI
device line; the post-Memory [4] window ends at the ACPI anchor).
Verified: 8 window-checker runs + compare_boot DIFF-PASS
unchanged; identity diffs vs the matrix-f23 baselines are
permitted classes only.

## 5. Verification plan

- fmt clean; clippy exactly the 8 baseline payload sites + clean
  new crate; workspace tests.
- Spot boots (zero sentinels, reached-model, the AHCI cluster
  byte-identical modulo the permitted classes): reg/flag ×
  4096 + 2048, reg × 512/256.
- compare_boot DIFF-PASS (m4096 + defconfig); 8 window-checker
  runs rc=0.
- Matrix f24a: 8 boots × {reg,flag} × {256,512,2048,4096},
  20 comparisons.
