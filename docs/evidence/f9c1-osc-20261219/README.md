# F.9c-1 — AML `_OSC` evaluator + platform/host-bridge negotiation + OSC_OWNER (2026-12-19)

Mission unit F.9c-1 (docs/inventory/08; docs/design/f9-pci-notes.md §9):
the golden L177 platform `_OSC` support-mask line, the L185-L187
`acpi PNP0A08:00: _OSC:` support/missing/granted trio and the L196
`OS native features` line, produced FUNCTIONALLY by executing the
LIVE firmware `_OSC` AML — replacing the B-36-2 deferrals (which the
earlier windows anchored *around*, never faked).

## Commits
- Crate half: `7945c2a` (acpi-parse `exec.rs` + `osc.rs` + 10
  live-fixture-anchored cells; crate gates: 26/26 tests, clippy 0
  both targets, fmt clean; workspace 874/0).
- Payload half: this commit (mb36f wiring + `host_bridge_osc_owner`
  + native_* defaults + the f9c1 pci cell + `uid2` render helper;
  workspace 875/0; payload clippy = exactly the 8 baseline sites
  (+8 line shift from the uid2 helper); fmt clean per crate).

## Artifacts
- `build-record.json` — image
  `e2ad1929206947a62b3596a0f7f29ef4cc6be18c9bb1353fc778f264c6a9ed63`
  (xtask build `--milestone f9c1`).
- `logs/boot-{256,512,2048,4096}.log` — raw per-size boots
  (append `console=ttyS0 panic=-1 ferrinux.meminfo`; harness logs
  preserved here; zero panics).
- `persize-window-comparison.txt` — the 23-line L176-L198 window
  vs each size's OWN reference golden, timestamps stripped:
  BYTE-EXACT at all four sizes (this window newly carries the five
  F.9c-1 lines).
- `matrix.out` + `matrix/` — the confirming 20-check boot matrix
  **f9c1b 20/20** (raw cmp captures + logs + attempts ledger).
- `f9c1-prior-contract/` — the pre-migration matrix **f9c1
  16/20**: the four preserved `check_rcu_window` cmp captures
  document that the ONLY failures were the [5] 16-line deferred
  model vs the new 21-line functional window (contract migration,
  not a behavior mismatch).

## Functional contract (what actually runs)
- `exec.rs`: scoped AML interpreter (CreateDWordField/If/Else/Store/
  And/Or/LEqual/LNot/Return/LocalN/ArgN/inline Buffer over the LIVE
  parsed namespace with ACPICA field-copy-in semantics). Every
  unsupported opcode/operand is an explicit error
  (`AmlBadOpcode`/`AmlOperandType`/`AmlNotInit`/`AmlNoReturnValue`)
  — never a fabricated success. The QEMU 11.1.4 `aml_touuid` emits
  an inline mixed-endian BUFFER (no ToUUID opcode), so the
  evaluator needs no ToUUID (live-fixture verified).
- `osc.rs`: bus.c `acpi_eval_osc`/`acpi_osc_error_check`/
  `acpi_osc_handshake` + pci_root.c query-loop/req-gate/set with the
  `PciRootOsc` cross-call state and `OscEvent` emissions for the
  decode prints. `guid_le` = lib/uuid.c mixed-endian layout,
  verified byte-wise against the live inline GUID buffer.
- Platform leg: config-derived feature mask == 0x2a7eee (gate;
  decode documented in mb36f), LIVE `\_SB_` namespace probe, support-
  mask `%08x` render, handshake — the q35 namespace has NO
  `\_SB_._OSC` (all four fixtures + crate cell
  `live_platform_leg_has_no_sb_osc`), so the Err arms return silently
  exactly like `if (acpi_osc_handshake(...)) return;`; an Ok
  (firmware ACKing platform `_OSC`) is out of the byte-exact
  contract → explicit detection.
- PCI leg: support from SEGMENTS|HPX + the LIVE ext-cfg fact
  (`t.raw_pci_ext_ops != None`, arch/x86/pci/common.c:718-724) +
  PCIEASPM/PCI_MSI config constants, EDR absent; REQ-support gate
  (deleted-golden detector); control = CAP|PME|LTR; the LIVE
  `_SB_.PCI0._OSC` AND-mask (aml_int(0x1E)) grants 0x14 and flags
  LTR missing → the exact golden trio. Granted 0x14 + support_set
  read-back gates; FADT `ACPI_FADT_NO_ASPM` drift check.
- OSC_OWNER: `pci_init_host_bridge` all-native defaults
  (probe.c:672-677) set inside `pci_create_root_bus`, cleared per
  ungranted bit by `host_bridge_osc_owner(0x14)` (the pinned
  clear-only macro, pci_root.c:996-1000); the FLAG render + the
  native-BITS state gate (only PME) assert the real object state,
  not the message.
- L181/L182 now RENDER from the MB36F_USE_CRS/MB36F_USE_E820
  mirrors (upstream's pr_info ternaries); MB36F_USE_CRS is consumed
  by the pcicfg-drop leg (pci_acpi_root_prepare_resources branch).
- GATE_TOKENS += `pcie_ports`, `pcie_aspm` (cmdline legs that flip
  the negotiate stream or the port-services overrides).

## Verification
- Host cells: 10 (`rust/drivers/acpi/acpi-parse/tests/exec_osc.rs`,
  PRIMARY anchor = the LIVE DSDT fixtures executing the actual
  117-byte `_SB_.PCI0._OSC` body) + 1 (`f9c1_host_bridge_native_bits_
  _osc_owner` in probe_tests.rs). Workspace 875 passed / 0 failed.
- Per-size boots: the five new lines render byte-exact vs all four
  reference goldens (see persize-window-comparison.txt).
- Boot matrices on image e2ad1929…: **f9c1 16/20** — the four
  failures were EXCLUSIVELY `check_rcu_window` [5], whose model
  still pinned the pre-F.9c-1 16-line ACPI-window contract (the
  raw cmp captures are preserved under `f9c1-prior-contract/`;
  every REG-CMP and the other flag checks were green, i.e. zero
  behavioral mismatches). The [5] harness contract was then
  MIGRATED (21 anchored lines, golden cut at the first PCI device
  line — strictly stronger), and the confirming matrix **f9c1b
  20/20** (see `matrix.out` + `matrix/`, zero flake retries).

## Explicitly out of model (panic gates, honest absence — see
maps/upstream-map.toml `crate-acpi-osc`)
full-opcode AML, CXL `_OSC`, x86_apple_machine, pcie_ports native
overrides, the negotiate failure-branch render trio, the platform
`_OSC` Ok-path control-mask line, APEI/ghes platform bits, the
`osc_sb_*_acked` downstream ack consumers (CPPC/LPI eras).
