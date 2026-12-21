  - **F.24a LANDED 2026-12-21** (matrix f24a **pass=20 fail=0** (of 20);
    image 609b3eef…; evidence `docs/evidence/f24-ahci/`;
    design `docs/design/f24-ahci.md`): the AHCI probe cluster
    is FUNCTIONAL (golden L315-L330 — all 15 lines byte-
    identical). New crate `rust/drivers/ata` (ahci + libata
    subset): `ahci_reset_controller` + `ahci_init_controller`
    register writes, `ahci_banner_lines` from LIVE
    version/cap/cap2/port_map + class string, `AtaPortDesc`
    accumulation, `ScsiHostRegistry` host_no counter,
    `ahci_probe` (enable → enable_ahci → register reads →
    reset → init → banner → IRQ → descs → scsi hosts → port
    reports); payload `f24_ahci_probe` over the LIVE F.9b-2
    devfn-0xfa record with an hba-drift endstate gate +
    `pci_assign_irq` (driver-core, before probe; pinned Q35
    _PRT entry). The pinned `ahci.h` layout (CAP 0x00 /
    PORTS_IMPL 0x0c / VERSION 0x10 / CAP2 0x24) was
    load-bearing — an initial spec-layout assumption read
    garbage on the live device. Honest absences: device
    detection (no devices attached); the ACPI GSIA line
    (L314, GPE-method era); e100/e1000/e1000e (F.24b).
    Verification: fmt clean, clippy exactly 8 (payload) +
    clean new crate, workspace tests, 6 spot boots zero-
    sentinel, 8 window-checker runs rc=0 (no harness
    change), compare_boot DIFF-PASS ×2, identity diffs vs
    the matrix-f23 baselines permitted-only.
  - **F.24b LANDED 2026-12-21** (matrix f24b2 **pass=20 fail=0** (of 20) on the
    print_device_info-complete image 1019a828…; evidence `docs/evidence/f24b-net/`;
    design `docs/design/f24b-net.md`): the Intel Ethernet
    cluster is FUNCTIONAL (golden L331-L340, all nine lines
    byte-identical). New crate `rust/drivers/net/ethernet/
    intel`: the three `*_init_module` banners + PCI driver
    registry, and the e1000e probe legs (enable, ITR default
    leg, PHC registration print, PCIe Link Status width,
    CTRL.RST reset, RAR0 MAC, eth0 line); payload
    `f24b_net_init` over the LIVE F.9b-2 00:02.0 record with
    registry-count + identity gates. Verification: fmt clean,
    clippy exactly 8 (payload) + clean new crate, workspace
    tests, 6 spot boots zero-sentinel, 8 window-checker runs
    rc=0 (no harness change), compare_boot DIFF-PASS ×2,
    identity diffs vs the matrix-f24a baselines permitted-
    only. Honest absences: TX/RX/interrupt/reset_hw/EEPROM
    paths; the ACPI GSIG line (L337); e100/e1000 probe paths.
