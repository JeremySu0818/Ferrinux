# F.9c-2 — ACPI PCI interrupt-link objects (golden #17, L217-L232)

Date: 2026-12-19. Unit: F.9c-2 (inventory 08 F.9c); design
docs/design/f9-pci-notes.md §11 (+ implementation record appended at
landing).

## What landed

- Crate half (commit `5d31e79`): `rust/drivers/acpi/acpi-parse/`
  - `link.rs` — the drivers/acpi/pci_link.c object mirror
    (acpi_pci_link_init scan-handler attach in namespace DFS order;
    per-device add() split add_prepare/render/add_finish preserving
    the intra-add() order _STA → _PRS → _CRS → pr_info(:736) →
    pr_info(:746) → list_add_tail(:748) → _DIS status-ignored(:752)).
  - `exec.rs` — F.9c-2 interpreter extension (NameString method
    calls with serialized args + argc = flags & 7; frame-local
    Name/Buffer decls; CreateDWordField byte offsets per
    dsopcode.c:168-175; namespace Field R/W through caller
    `RegionOps` — PCI_Config space 2 with the `_ADR`-chain-to-bridge
    resolution, `AmlUnsupportedRegion` otherwise; NullName-target
    And/Or; OutVal buffer materialization).
  - `resources.rs` — `link_possible` mirroring
    acpi_pci_link_check_possible including the
    fill-at-raw-index/continue-on-zero hole quirk
    (acpi_rs_decode_bitmask, rsutils.c:28-47).
  - `tests/link_devices.rs` — 4 cells (see Verification).
- Payload half (this commit, `rust/arch/x86/kernel/kernel-x86-64/src/main.rs`):
  - `PirqCfgOps` = `acpi_os_read/write_pci_configuration` over the
    raw conf1 ports (endpoint pin adrs == [0x001F0000]).
  - `mb38f_interrupt_link_window` now runs
    `link::acpi_pci_link_init_all` over the LIVE parsed DSDT
    (MB36F_NS) and renders the 16 golden lines from the OBJECT
    state; functional state gates: list.count == 16, per-link
    name/_UID/possible[]/registered/dis_evaluated, post-_DIS PIRQRC
    bit7 read-back on all eight routing registers.
  - The ENTIRE mb38f ad-hoc evaluator (~700 lines: Mb38fEnv/V/Ret/
    View, eval_term/eval_body/eval_method/store/field_reg/
    reg_read/write, pkglen/by_seg/seg/busid + its fail-loud arms)
    DELETED; only the shared `mb38f_child` namespace helper (10
    other consumers) and the window sentinel remain — the sentinel
    now wraps genuine crate AML errors and the object-state gates,
    no synthetic message derivation anywhere remains.

## Verification

- Host differential (`acpi-parse/tests/link_devices.rs`, all FOUR
  live DSDT fixtures): 16-link census names/order LNKA..H GSIA..H,
  _UID 0..7/0x10..0x17, possible {5,10,11}/{16+i}, active
  {10,10,11,11,10,10,11,11,16..23} = golden L217-L232,
  render-before-register, region access census 24 reads + 8 writes,
  post-_DIS PIRQRC bit7 with low nibble kept, gap bytes untouched;
  disabled-status leg (_STA 9 → BOTH pr_info lines, active kept);
  link_possible descriptor legs (mask/ExtIRQ/blank/IRQ-0-hole/
  terminate).
- Crate gates: `cargo test -p acpi-parse` 30/30; clippy 0 on host +
  x86_64-unknown-none; fmt clean; workspace 138 suites green.
- Payload clippy: exactly the 8 baseline sites (103 2285 3003 3004
  3785 3871 3978 4359); fmt clean.
- Image: `dist/ferrinux-mb1-x86_64.bin` sha256
  2b020d6666c34956913c89fd040477cfd67202de699e53878050f8efdcbcd888
  (build-record-f9c2.json here).
- Boot matrix **f9c2 pass=20 fail=0** (matrix-f9c2.out): all four
  -m sizes reg+flag reached the model gate; flag256 recorded
  attempts=2 (harness retry; the retained FINAL log shows no panic
  and all comparisons green — attempt-1 logs are not kept by the
  harness; the same config flaked-and-passed identically in the
  f9c1b run); golden comparisons incl. the check_rcu_window
  [5] anchored contract and full-log diffs in matrix-f9c2/cmp-*.txt.
  The sixteen #17 lines re-earned byte-exact from the functional
  objects at all four sizes (image 2b020d66…).

## Artifacts

- matrix-f9c2.out — verdict + per-config attempts.
- matrix-f9c2/ — cmp captures (20) + logs/ (8 boots).
- build-record-f9c2.json — toolchain + input/output hashes.
