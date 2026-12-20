# F.24a — the AHCI probe cluster (evidence)

Unit id `f24-ahci` (maps/upstream-map.toml unit 82). Design:
`docs/design/f24-ahci.md`. Image `609b3eef…`.

## What landed

The golden L315-L330 AHCI cluster is FUNCTIONAL, produced by
the live probe of the 00:1f.2 device over the F.9b-2 scan
record:

- New crate `rust/drivers/ata` (ahci + libata subset):
  `ahci_reset_controller` (HOST_CTL reset poll), 
  `ahci_init_controller` (HCTRL.FRE|IE), `ahci_banner_lines`
  (the three banner lines from live version/cap/cap2/port_map +
  class string), `AtaPortDesc` (ata_port_desc accumulation,
  pbar_desc, desc_misc, info_line), `ScsiHostRegistry`
  (host_no counter), `ahci_probe` (enable → BAR gate →
  register reads → reset → init → banner → IRQ → descs →
  scsi hosts → port reports); 5 host tests.
- Payload `f24_ahci_probe`: devfn 0xfa in the live scan, BAR5
  shape gate, conf1 + physical-MMIO `ProbeIo` adapter, and a
  live hba-drift endstate gate (version 0x00010000, mask 0x3f,
  6 ports, 6 hosts, IRQ 24, 32 slots, 1.5 Gbps).

## Functional witnesses (this run)

- m4096 reg boot: all 15 cluster lines (banner trio + scsi
  host0-5 + ata1-6) byte-identical to the golden, zero
  sentinels, reached-model. The live hba-drift endstate gate
  (version 0x00010000, mask 0x3f, 6 ports, 6 hosts, IRQ 24,
  32 slots, 1.5 Gbps) passed on every boot — the prints come
  from live HBA register reads, not constants.
- Debug note (the register-layout correction): an initial
  spec-layout assumption (VERSION@0x00, CAP@0x10,
  PORTS_IMPL@0x24) read garbage on the live device; the pinned
  `ahci.h` layout (CAP 0x00, CTL 0x04, IRQ_STAT 0x08,
  PORTS_IMPL 0x0c, VERSION 0x10, CAP2 0x24) matches QEMU's
  ich9 device — confirmed by live register dumps. The IRQ
  comes from `pci_assign_irq` (driver-core, before probe),
  not config space.
- All six spot boots: the cluster present, zero sentinels.
- compare_boot DIFF-PASS ×2; 8 window-checker runs rc=0 (no
  harness change — the cluster is outside all windows);
  identity diffs vs the matrix-f23 baselines = permitted
  classes only (build stamp, TSC measured frequency,
  Memory: live-size, the F.23 loop line, the new cluster).
- Matrix: label **f24a pass=20 fail=0 (of 20)** on image
  `609b3eef…` (`/tmp/opencode/matrix-f24a/`; all 8 boots
  reached-model on first attempt).

## Files

- `f24a-{reg,flag}{4096,2048}.log`, `f24a-reg{512,256}.log` —
  spot boots (flag = bare `ferrinux.meminfo`).
- `f24a-cmp-4096-compare_boot.txt`,
  `f24a-cmp-2048-compare_boot.txt` — DIFF-PASS ×2.
- `f24a-cmp-{4096,2048}-check_{meminfo,zonemap,rcu_window,cmdline_logbuf}.txt`
  — 8 window-checker runs rc=0.
- `f24a-reg{256,512}-identity.diff` — vs the matrix-f23
  baselines, permitted classes only.

## Honest absences

Device detection (`ata_port_start` / async_port_probe — no
devices attached on the fixture); `ahci_configure_dma_masks`
etc. (no observable output); the ACPI GSIA line (L314,
GPE-method era); the e100/e1000/e1000e cluster (F.24b).
