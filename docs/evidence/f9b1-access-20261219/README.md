# F.9b-1 — PCI access layer (`rust/drivers/pci`) — LANDED 2026-12-19

Obligation: docs/inventory/08-functional-obligations.md (F.9b row,
access-layer half); design: docs/design/f9-pci-notes.md §4.
Landed in two commits: part 1/2 `9a5dc2d` (the crate + 14 host
differential cells), part 2/2 (payload wiring, this evidence).

## Scope

`arch/x86/pci/{direct,init,mmconfig-shared,mmconfig_64,pcbios}.c`
transcribed leg-by-line (all cites line-verified against
`/home/jeremy/ferrinux-ref/linux` v7.3.9 on 2026-12-19):

* conf1/conf2 `raw_pci_ops` with the :24-28/:103-116 guards
  (value=!0, -EINVAL, PCIBIOS_DEVICE_NOT_FOUND on dev&0x10), the
  CF8 `slot<<11|func<<8` layout, conf2 CF8=0xF0|fn / CFA=bus
  staging + restore (:119-133);
* `pci_sanity_check` (:197-224) + `pci_check_type1` port dance
  (:226-241) + `pci_check_type2` (:243-259);
* `pci_direct_probe` (:283-313) with the REAL
  `request_region(0xCF8, 8, "PCI conf1")` on the LIVE
  `ioport_resource` (F.9a crate tree) + conf2 fallback/release;
  `pci_direct_init` (:264-281) "Using configuration type %d";
* ECAM: `pci_mmconfig_alloc` sorted insert (:127-141) + add print
  (:113), `pci_parse_mcfg` (:630-656) + `acpi_mcfg_valid_entry`
  (:601-616), `is_mmconf_reserved` 16 MiB shrink walk (:467-513),
  `pci_mmcfg_reserved` early E820 gate (DMI year < 2016 &&
  raw_pci_ops, :537-540), `reject_broken` → `free_all_mmcfg`
  (:581-595), `pci_mmcfg_check_hostbridge` 5 real config reads
  (:340-372, dead legacy table = explicit event-bit detection),
  `__pci_mmcfg_init` (:683-707) `pcibios_last_bus` + arch-map
  identity `mapped` leg (mmconfig_64.c:133-145);
* `pci_arch_init` (init.c:11-47) ordered chain with injected
  `PciIo`/E820-predicate/DMI-year/MCFG facts; pcbios leg
  (pcbios.c:436-441) fed by the payload's REAL `$PCI` BIOS32 scan.

Payload wiring (part 2/2, mb35 device-probe window):
`F9_PCI_TABLE`/`F9_RES_TREE` static instances; the live MCFG table
walk feeds `pci_arch_init`; `ioport_resource` [0,0xffff] +
`iomem_resource` [0,~0] roots created per resource.c:35-48; the
`pci_e820_reserved` predicate mirrors `__e820__mapped_all`
(e820.c:111-143: type filter, overlap skip, prefix advance,
full-coverage); the three golden lines render from the crate print
ring (EcamAdded → EcamReservedAs(E820Entry) → DirectInitType(1));
the exact 3-print ring shape REPLACED the old `year >= 2016` panic
as the leg-shape gate (a >= 2016 DMI year now surfaces as ring
drift); the `$PCI` scan (0xE0000..0xFFFFF step 16 + BIOS32
checksum) panic-gates the out-of-model pcbios ops; `nent == 0 ||
nent > 8` panic-gates (crate NREGION=8).

## End-state gates (payload, live state — not the log)

`raw_pci_ops == Conf1`, `raw_pci_ext_ops == Mmcfg`,
`port_cf9_safe`, `!known_bridge`, `!pci_bios_present`,
`msi_default_domain`, `!mmcfg_arch_init_failed`,
`pcibios_last_bus == max(MCFG end_bus)`, `nregions == nent`,
per-region `(address, segment, start_bus, end_bus)` == live MCFG +
res math `base + bus<<20` / `base + (end+1)<<20 - 1` + `mapped`,
`pci events() == 0`, `tree events() == 0`, ioport_resource child
list == exactly [(0xCF8, 0xCFF, "PCI conf1")], iomem child list ==
empty (the ECAM iomem insert is the late_initcall leg, honestly
out of this era). Boot golden verification pass retained (MCFG ==
0xb0000000/0/0/0xff), now over the parsed entries.

## Verification (commands + outcomes)

```
cd rust/drivers/pci && cargo test          # 14/14 (access_tests.rs copied here)
cd rust && cargo test --workspace          # 855 passed / 0 failed
cd rust/drivers/pci && cargo clippy --all-targets   # 0 warnings, fmt clean
cd rust/arch/x86/kernel/kernel-x86-64 && cargo clippy --release --target x86_64-unknown-none
    # exactly the 8 baseline warning sites (main.rs 103,2285,3003,3004,3777,3863,3970,4351)
cargo run -q -p xtask -- build --record f9b1-pci-access --milestone f9b1
    # image sha256 54b866cc6400d0323a59ace35b5fee84598e9d9bb4b829ed1972209c6f90c356
sh tools/tests/run_matrix.sh f9b1          # MATRIX f9b1 pass=20 fail=0 (of 20)
```

Matrix artifacts: `matrix.out` (verdicts), `attempts.txt` (per-boot
ledger; flag4096 attempts=2 = one retryable pit-flake per the F.6d
policy, preserved under logs/attempts semantics), `logs/*.log`
(16 raw boot logs), `logs/cmp-*.txt` (16 checker outputs),
`build-record.json` (xtask image record).

Golden lines now produced by the objects (flag logs L104-L106):

```
PCI: ECAM [mem 0xb0000000-0xbfffffff] (base 0xb0000000) for domain 0000 [bus 00-ff]
PCI: ECAM [mem 0xb0000000-0xbfffffff] reserved as E820 entry
PCI: Using configuration type 1 for base access
```

## Status semantics

FUNCTIONAL + INTEGRATED + DIFFERENTIAL-PASS for the access-layer
scope. NOT claimed: ECAM region insertion into iomem (late_initcall
leg), ECAM config reads as `raw_pci_ext_ops` consumers, the
pci_subsys_init/ACPI root-bridge object layers (F.9b-2/F.9c), and
multi-segment hosts (panic-gated out of model).
