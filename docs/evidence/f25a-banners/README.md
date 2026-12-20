# F.25a — the driver-banner cluster (evidence)

Unit id `f25a-banners` (maps/upstream-map.toml unit 84). Design:
`docs/design/f25a-banners.md`. Image `253d8b32…`.

## What landed

The golden L341-L343 banner cluster is FUNCTIONAL:

- `rust/drivers/net/ethernet/marvell` — `sky2_init_module`
  (version print + Yukon-2 id table) + `pci_match_id`.
- `rust/drivers/usb` — `UsbDriverRegistry` +
  `usblp_register` / `usb_storage_register`.
- Payload `f25a_driver_banners` after the e1000e probe:
  registration-count gate; the prints re-earned from
  successful registration.

## Functional witnesses (this run)

- m4096 reg boot: `driver version 1.30` + the usblp +
  usb-storage `usbcore:` lines in golden order, zero
  sentinels, reached-model.
- All six spot boots: the three banner lines present, zero
  sentinels. compare_boot DIFF-PASS ×2; 8 window-checker
  runs rc=0 (no harness change); identity diffs vs the
  matrix-f24b2 baselines = permitted classes only.
- Matrix: label **f25a pass=20 fail=0 (of 20)** on image
  `253d8b32…` (`/tmp/opencode/matrix-f25a/`; all 8 boots
  reached-model on first attempt).

## Files

- `f25a-{reg,flag}{4096,2048}.log`, `f25a-reg{512,256}.log` —
  spot boots (flag = bare `ferrinux.meminfo`).
- `f25a-cmp-4096-compare_boot.txt`,
  `f25a-cmp-2048-compare_boot.txt` — DIFF-PASS ×2.
- `f25a-cmp-{4096,2048}-check_{meminfo,zonemap,rcu_window,cmdline_logbuf}.txt`
  — 8 window-checker runs rc=0.
- `f25a-reg{256,512}-identity.diff` — vs the matrix-f24b2
  baselines, permitted classes only.

## Honest absences

Probe/disconnect paths of all three drivers (no fixture
hardware matches); `sky2_debug_init` (debugfs).
