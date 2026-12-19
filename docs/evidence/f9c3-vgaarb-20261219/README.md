# F.9c-3 — VGA arbiter objects (golden #18, L251-L254)

Date: 2026-12-19. Unit: F.9c-3 (inventory 08 F.9c); design
docs/design/f9-pci-notes.md §12 (+ pinned producer map there).

## What landed

- Crate half (commit `a5ee6d6`): `rust/drivers/pci/src/vgaarb.rs` —
  the drivers/pci/vgaarb.c object mirror (VgaDevice/VgaArb state,
  add_pci_device chain in upstream order: decodes default :764-765,
  vga_decode_count :768, LIVE PCI_COMMAND owns :774-778, the
  bridge-forwarding zeroing walk :780-794, vga_is_boot_device legs
  :587-663 in source order with explicit `OutOfModel` for the
  integrated/discrete-GPU arbitration (:630-659, needs the ACPI
  video companion), check_bridge_sharing :674-729 INCLUDING the
  root-bus NULL-bridge pointer-equality pass, event-ordered
  vgaarb_info lines, iostate_to_str :63-76) +
  `tests/vgaarb_tests.rs` 8 cells; pci crate 32/32, clippy 0 both
  targets, fmt clean.
- Payload half (this commit, main.rs mb40f rewrite):
  - `mb40f_vgaarb_window(zp)` runs the object machine over the
    MB.37-F enumerated table (`F9_PCI_OBJECTS` dev_order = the
    pci_get_subsys order), pci_is_vga class filter on the recorded
    24-bit `dev->class`.
  - `VgaConf1` = `VgaCfg` over the raw conf1 ports (PCI_COMMAND
    0x04; BRIDGE_CONTROL 0x3e leg present, inert on this fixture —
    census gate: all six records header type 0).
  - Firmware-default out-of-model gate: a zeropage framebuffer
    (screen_info orig_video_isVGA ∈ {0x23,0x70} or lfb_base ≠ 0)
    would make `vga_is_firmware_default` (sysfb comparison) live ⇒
    sentinel B-40-1; text-mode screen_info ⇒ modeled legs.
  - The OLD mb40f ad-hoc window (bus re-walk, local iostate
    strings, pinned-out posture) is DELETED — golden #18 now
    renders from the object event stream; only the sentinel
    remains (wrapping genuine machine errors + state gates).
  - Endstate functional gates: count 1, decode_count 1, nevts 3,
    default devfn 0x08 (golden 0000:00:01.0), registered/flags/
    decodes 0x0f/locks 0/owns LEGACY_MASK, plus a FRESH conf1
    PCI_COMMAND re-read still showing IO|MEM (owns re-earned).

## Verification

- Host differential: `rust/drivers/pci/tests/vgaarb_tests.rs` —
  live q35 single-legacy-VGA shape (= golden trio + strings
  decodes=io+mem,owns=io+mem,locks=none), non-legacy ⇒ OutOfModel,
  bridge-forwarding both directions (BRIDGE_CONTROL 0/8),
  second-root-VGA (legacy incumbent kept; NULL==NULL pass clears
  the FIRST device's bridge flag while device 1 prints "bridge
  control possible"), duplicate (BUG_ON leg ⇒ Err), firmware-
  default supersession (later candidates rejected :596-603),
  iostate strings, pci_is_vga class filter.
- Crate gates: pci 32/32; clippy 0 both targets; fmt; workspace
  139 suites green.
- Payload clippy: exactly the 8 baseline sites (103 2285 3003 3004
  3785 3871 3978 4359); fmt clean.
- Image: `dist/ferrinux-mb1-x86_64.bin` sha256
  be434b43d5ee6e8babb6400d226e55749e162cfe31f46a1605922ce60133545c
  (build-record-f9c3.json here).
- Boot matrix **f9c3 pass=20 fail=0** (matrix-f9c3.out): all four
  -m sizes reg+flag reached the model gate; flag4096 recorded
  attempts=2 (harness retry; the retained FINAL log shows no panic
  and all comparisons green — attempt-1 logs are not kept by the
  harness; a single flag-config retry-then-pass was likewise
  observed in the f9c2 run on flag256); golden comparisons incl. the
  check_rcu_window anchored contract and full-log diffs in
  matrix-f9c3/cmp-*.txt. The four #18 lines re-earned byte-exact
  from the functional objects at all four sizes (e.g.
  matrix-f9c3/logs/flag-256.log lines 188-191).

## Artifacts

- matrix-f9c3.out — verdict + per-config attempts.
- matrix-f9c3/ — cmp captures (20) + logs/ (8 boots).
- build-record-f9c3.json — toolchain + input/output hashes.
