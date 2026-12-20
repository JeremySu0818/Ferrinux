# F.24b — the Intel Ethernet registration + e1000e probe (evidence)

Unit id `f24b-net` (maps/upstream-map.toml unit 83). Design:
`docs/design/f24b-net.md`. Image `1019a828…` (the
print_device_info second/third lines completed the cluster;
the earlier `c03f4a7d…` image printed only the bus/MAC line).

## What landed

The golden L331-L340 Intel Ethernet cluster is FUNCTIONAL:

- New crate `rust/drivers/net/ethernet/intel`: the three
  `*_init_module` banners + `pci_register_driver` registry,
  and the e1000e probe legs (enable, ITR default leg, PHC
  registration print, PCIe link width, device reset, RAR0
  MAC, eth0 line); 3 host tests.
- Payload `f24b_net_init`: the three inits over the global
  registry (count gate) + the 00:02.0 probe over the LIVE
  F.9b-2 record (identity gate).

## Functional witnesses (this run)

- m4096 reg boot: all nine cluster lines byte-identical to
  the golden (banners, ITR, PHC, eth0 with the live MAC
  52:54:00:12:34:56 read from RAR0 after CTRL.RST), zero
  sentinels, reached-model.
- All six spot boots: the cluster present, zero sentinels.
- compare_boot DIFF-PASS ×2; 8 window-checker runs rc=0 (no
  harness change); identity diffs vs the matrix-f24a
  baselines = permitted classes only.
- Matrix: label **f24b2 pass=20 fail=0 (of 20)** on image
  `1019a828…` (`/tmp/opencode/matrix-f24b2/`; all 8 boots
  reached-model on first attempt; the earlier f24b run
  passed 20/20 on the pre-fix image `c03f4a7d…`).

## Files

- `f24b-{reg,flag}{4096,2048}.log`, `f24b-reg{512,256}.log` —
  spot boots (flag = bare `ferrinux.meminfo`).
- `f24b-cmp-4096-compare_boot.txt`,
  `f24b-cmp-2048-compare_boot.txt` — DIFF-PASS ×2.
- `f24b-cmp-{4096,2048}-check_{meminfo,zonemap,rcu_window,cmdline_logbuf}.txt`
  — 8 window-checker runs rc=0.
- `f24b-reg{256,512}-identity.diff` — vs the matrix-f24a
  baselines, permitted classes only.

## Honest absences

Transmit/receive/interrupt/reset_hw/EEPROM paths (never
exercised at boot); the ACPI GSIG line (L337, GPE-method
era); e100/e1000 probe paths (no fixture hardware matches).
