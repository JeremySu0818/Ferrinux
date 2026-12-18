# PCI/IRQ + AHCI live facts (derived 2026-12-18, retained for the functional track)

These facts were derived by a temporary debug probe (`mb47f-debug-probe-source.rs`)
during the (now cancelled) golden-window unit "M-B.47-F". Under the
2026-12-19 functional-first enforcement (AGENTS.md), the ahci/GSI-link
boot lines are NOT a milestone target; they are outputs that the real
ACPI PCI-IRQ + libata + SCSI subsystems must eventually produce. The
live facts below pin what those future functional implementations face
on this VM family, so the work is not re-derived from scratch later.

## Live boots / artifacts

- Debug boot: `pci-irq-facts-debug-boot.log` (image ec0b0a2d…,
  /home/jeremy/ferrinux-ref/qemu-logs/mb47f-dbg-20261218T130004Z.log).
- Live DSDT image: `dsdt-live.bin` (0x21fc bytes @ 0x7ffe0040,
  byte-identical to the golden's table).

## Bus-0 inventory (conf1, live)

| slot.devfn | vend:dev | class | int pin | notable |
|---|---|---|---|---|
| 00:00.0 | 8086:29c0 | 060000 | 0 | Q35 host |
| 00:01.0 | 1234:1111 | 030000 | 0 | std VGA |
| 00:02.0 | 8086:10d3 | 020000 | 1 (INTA) | e1000e |
| 00:1f.0 | 8086:2918 | 060100 | 0 | ICH9 LPC |
| 00:1f.2 | 8086:2922 | 010601 | 1 (INTA) | ICH9 AHCI: BAR4 io 0xc060, BAR5 mem 0xfebd5000 len 0x1000 |
| 00:1f.3 | 8086:2930 | 0c0500 | 1 (INTA) | SMBus |

## AHCI MMIO (live reads @ BAR5 0xfebd5000)

- CAP = 0xc0141f05  → HOST_CAP_64 (31) + NCQ (30) + ONLY (18) set,
  PI ((cap>>24)&0x3f)=5 → nr_ports 6, SCLK ((cap>>20)&0xf)=1 → 1.5
  Gbps, cmd slots ((cap>>8)&0x1f)+1 = 32; SNTF/ILCK/STAG/PM/LED/CLO/
  PMP/FBS/PIO_MULTI/PART/CCC/EMS/SXS all clear.
- VERSION (0x10) = 0x00010000 → "AHCI vers 0001.0000"; vers < 0x10300
  ⇒ the ahci_save_initial_config port_map FABRICATION leg runs.
- CAP2 (0x24) = 0.
- PORTS_IMPL (0x2c) = 0 ⇒ port_map fabricated as (1<<6)-1 = 0x3f
  (why the golden prints "6/6 ports implemented (port mask 0x3f)").

## ACPI PCI link devices (namespace order = driver registration order)

idx 0-7: \_SB_.LNKA..LNKH (PNP0C0F UID 0-7) — _CRS and _PRS are
Method objects (not statically decodable), _SRS present.
idx 8-15: \_SB_.GSIA..GSIH (PNP0C0F UID 16-23) — _CRS is a Name Buffer
whose walk fails the mb42f walker (contains non-IO/IRQ descriptors —
the GSI links carry a 0x0A00-style IO window + a large IRQ/QWord
descriptor; exact descriptor decode pending in the functional work).
_PrS is a Name Buffer (walk failed the same way). _SRS present.

## PCI0 interrupt routing (\_SB_.PCI0._PRT)

_PRT is a Method: `If (LEqual(PICF, 0)) { Return (PRTP) } Else {
Return (PRTA) }`. The LIVE package PRTA (Name under PCI0, 128
entries, fn=0xff "all functions") decodes (offline from dsdt-live.bin)
to the link assignment below — this is the table the golden's
"ACPI: \_SB_.GSIA: Enabled at IRQ 16" (ahci, slot 31 INTA) and
"\_SB_.GSIG: Enabled at IRQ 22" (e1000e, slot 2 INTA) lines come from:

- slot s (0..24, 30): pin p → letter ((s % 4) + p) % 4 mapped onto
  the EFGH+ABCD cycle per the raw table: rows 0-23,30 cycle
  [E,F,G,H] windows per QEMU's build_q35_routing_table("GSI");
  - slot rows 25-29 and 31: pins A-D → GSIA, GSIB, GSIC, GSID.
  - Concrete: slot 2 INTA → GSIG; slot 31 INTA → GSIA (ahci and,
    shared, slot 31's SMBus INTA → GSIA — enabled once); slot 18
    INTA → GSIG; slot 24 INTA → GSIE.
  - The full 128-entry table (JSON, from the decode):
    saved live-decoded content:
    {"0,0":"GSIE","0,1":"GSIF","0,2":"GSIG","0,3":"GSIH",
     "1,0":"GSIF","1,1":"GSIG","1,2":"GSIH","1,3":"GSIE",
     "2,0":"GSIG","2,1":"GSIH","2,2":"GSIE","2,3":"GSIF",
     "3,0":"GSIH","3,1":"GSIE","3,2":"GSIF","3,3":"GSIG", …
     (4-slot cyclic rotation of E,F,G,H for slots 0..24 and 30;
      slots 25..29,31 = A,B,C,D for pins A..D)}
  - The exact GSI number per link device still comes from the link's
    own _CRS IRQ descriptor at runtime (golden facts: GSIA→16,
    GSIG→22; consistent with GSIA..H UID 16..23 = GSI 16..23, which
    the functional PCI-IRQ implementation must READ, not assume).

## Kernel producer pins (reference source, v7.3.9)

- "Enabled at IRQ %d": drivers/acpi/pci_link.c:591
  (acpi_pci_link_allocate; active-from-_CRS-if-in-_PRS else
  possible[] selection; acpi_handle_info prefix "\_SB_.GSIA").
- "scsi hostN: ahci": drivers/scsi/hosts.c:227 (shost_printk,
  sht->name) ×6 from ata_scsi_add_hosts.
- "ataN: SATA max UDMA/133 abar m4096@0x… port 0x… irq N lpm-pol 1":
  libata-core.c:6320 "%cATA max %s %s" with the desc built by
  libata-eh.c:287 ata_port_pbar_desc ("abar m%llu@0x%llx",
  "port 0x%llx") + include/linux/libata.h:1655 ata_port_desc_misc
  ("irq %d", "lpm-pol %d"). The golden irq 24 = hpriv->irq from
  pci_irq_vector after ahci_init_msi (first MSI vector — the INTx
  link gsi is 16; the ata irq is NOT the link gsi).
- "AHCI vers/ports/flags": drivers/ata/libahci.c:2624-2705
  ahci_print_info (CAP/CAP2/version/port_map per the decode above);
  HOST_CAP_* bit defs drivers/ata/ahci.h:85-110.
- "loop: module loaded": drivers/block/loop.c:2316.
