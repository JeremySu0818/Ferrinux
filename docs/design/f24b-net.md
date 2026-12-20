# F.24b — the Intel Ethernet registration + e1000e probe (FINAL design)

Landed unit: `f24b-net` (maps/upstream-map.toml unit 83). Golden
witnesses: L331-L336 (e100/e1000/e1000e banners) + L338-L340
(e1000e probe lines). Pinned device: bus 0, devfn 0x10
(00:02.0, Intel 82575/82576-family e1000e, MAC
52:54:00:12:34:56, PCIe link 2.5GT/s x1).

## 1. The C call chain (line-verified, 7.3.9)

`module_init` device_initcalls, in link order:

- **e100** (`e100.c:3183`): banner gated on `((1 << debug) - 1) &
  NETIF_MSG_DRV` (debug default 3 → prints), then
  `pci_register_driver`. No fixture device matches.
- **e1000** (`e1000_main.c:217`): unconditional banner +
  copyright, then `pci_register_driver`. No fixture match.
- **e1000e** (`netdev.c:8217`): unconditional banner +
  copyright, then `pci_register_driver` → `pci_device_probe`
  matches 00:02.0 → `e1000_probe`:
  `pci_enable_device_mem` → `pci_request_selected_regions`
  (BAR0 MEM) → `alloc_etherdev` → `e1000e_check_options`
  (param.c:224: the ITR default `DEFAULT_ITR` = 3 → case 3
  prints `%s set to dynamic conservative mode`) → `e1000e_ptp_init`
  (ptp.c:333: `ptp_clock_register` succeeds for HWTS types →
  `e_info("registered PHC clock")`, netdev uninitialized) →
  `register_netdev` (name "eth0") → `e1000_print_device_info`
  (netdev.c:7252: `(PCI Express:2.5GT/s:%s) %pM`, width from
  `e1000e_get_bus_info_pcie`'s PCIe Link Status read, MAC from
  `e1000_read_mac_addr_generic`'s RAR0 registers).
- The MAC: `e1000_read_mac_addr_generic` (nvm.c:518) reads
  `er32(RAH(0))`/`er32(RAL(0))` — BAR0 MMIO 0x5404/0x5400
  (regs.h:108-110). QEMU populates RAR0 on device reset, so
  the probe's `e1000_reset_hw` global reset (CTRL.RST bit 26)
  precedes the read.

## 2. Implementation

New crate `rust/drivers/net/ethernet/intel`:

- `PciDriverRegistry` (`pci_register_driver` /
  `pci_unregister_driver` / `pci_match_id`).
- `e100_init_module` / `e1000_init_module` /
  `e1000_init_module` (e1000e): banner + copyright lines +
  registration (e100's debug gate evaluated).
- `e1000e_probe_lines`: enable_device_mem → the ITR line
  (DEFAULT_ITR=3 leg) → the PHC line (HWTS id gate) →
  `pcie_link_width` (capability walk to PCI_EXP_LNKSTA) →
  `e1000_reset_device` (CTRL.RST poll) → `read_mac_addr`
  (RAR0) → `print_device_info_line`.
- Payload `f24b_net_init`: the three inits over the global
  `F24B_DRIVERS` registry (count gate), then the 00:02.0
  probe over the LIVE F.9b-2 record (identity gate: Intel
  vendor + HWTS device id).

## 3. Honest absences (recorded)

- Transmit/receive, interrupt, reset_hw, EEPROM/NVM access —
  never exercised at boot.
- The ACPI GSIG line (golden L337, GPE-method era).
- `loop_probe`-style major-probe hooks and the e100/e1000
  probe paths (no fixture hardware matches them).

## 4. Harness impact: NONE

The cluster sits after the AHCI lines, outside every checker
window (verified: 8 window-checker runs + compare_boot
DIFF-PASS unchanged; identity diffs vs the matrix-f24a
baselines are permitted classes only).

## 5. Verification plan

- fmt clean; clippy exactly the 8 baseline payload sites + clean
  new crate; workspace tests.
- Spot boots (zero sentinels, reached-model, the cluster
  byte-identical): reg/flag × 4096 + 2048, reg × 512/256.
- compare_boot DIFF-PASS (m4096 + defconfig); 8 window-checker
  runs rc=0.
- Matrix f24b: 8 boots × {reg,flag} × {256,512,2048,4096},
  20 comparisons.
