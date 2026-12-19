# F.10a — ACPI scan device objects + pnpacpi objects (golden #19, L259-L262)

Date: 2026-12-19. Unit: F.10a (inventory 08 F.10); design
docs/design/boot-mid-window-slice.md §23 (window) + the crate
producers documented in the sources themselves.

## What landed

- Crate half (commit `62195fd`):
  - `rust/drivers/acpi/acpi-parse/src/devices.rs` — the scan-time
    `struct acpi_device` slice: namespace preorder DFS
    (`acpi_walk_namespace`/`acpi_get_devices` order), `_STA` via
    `acpi_bus_get_status` INCLUDING Method evaluation through the
    F.9c-2 interpreter (LNKA-H `Return(IQST(PIRQ))` over conf1,
    HPET VEND/PRD_ over the SystemMemory `^HPTM` region — QEMU
    `build_hpet_aml`/`hpet_realize`-pinned), `_HID`/`_CID` ids
    lists, `acpi_ex_eisa_id_to_string`, per-HID BUS-ID ida
    (`acpi_device_add`).
  - `rust/drivers/acpi/acpi-parse/src/pnpids.rs` — the deduped
    251-row `acpi_pnp_device_ids` table + `matching_id` semantics
    (first-3 exact, upper-hex bytes 3-6, `X` wildcard).
  - `rust/drivers/acpi/acpi-parse/src/resources.rs` —
    `walk_pnp_crs`: the pnpacpi rsparser consumer over `_CRS`
    including the `acpi_dev_get_irqresource` override chain
    (`acpi_dev_irq_override` + x86 `IrqOverridePolicy`) and the
    `ACPI: IRQ N override ...` warning DERIVATION (rendering is
    the caller's, at the moment the walk derives each leg).
  - `rust/drivers/acpi/acpi-parse/src/exec.rs` —
    `RegionOps::sys_mem_read/write` (SystemMemory space-0 field
    access) + LAnd/LOr/LGreater/LLess + ShiftLeft/ShiftRight
    (`acpi_ex_do_logical_int_op`/`acpi_ex_do_math_op`, >=64-count
    zero).
  - `rust/drivers/acpi/acpi-parse/src/aml.rs` — ACPICA node
    identity: a `Device` re-entered via `Scope` keeps ONE node
    (fixture namespace 279→267 nodes, Scope 15→3; the parse.rs
    pinned contract updated WITH provenance, not weakened).
  - NEW `rust/drivers/pnp` crate — `PnpDev`/`PnpBus` objects
    (core.c subset), `ispnpidacpi`, `pnpacpi_add_devices`
    (pnpacpi_init's add chain, gate order 1-12 verified line-wise
    against core.c:210-293, in-walk override-warning sink).
- Payload half (this commit, main.rs mb42f rewiring):
  - The window builds the scan set ONCE
    (`devices::enumerate_devices` over the LIVE MB36F_NS with
    `PirqCfgOps` extended with `sys_mem_read` = the identity-
    mapped HPET MMIO window, everything else fail-loud) and BOTH
    legs consume it: leg 1 (`acpi_reserve_motherboard_resources`)
    claims from the scan objects' `walk_pnp_crs` lists rendering
    `acpi <bid>: Reserved [mem ...]`; leg 2 renders
    `pnp: PnP ACPI init` / `pnp: PnP ACPI: found N devices` around
    `pnp::pnpacpi_add_devices`, whose IRQ-override warnings render
    inside the walk (add order).
  - `Mb42fIrqPolicy` implements the crate's `IrqOverridePolicy`
    from the payload's LIVE model: synthesized mp_irqs + io-apic
    pin tables (existing Mp/Ioapic model kept), `acpi_int_src_ovr`
    from the MADT walk, `mb42f_zen()`, DMI rows never matching
    (QEMU board strings).
  - The pnp registry (`MB42F_PNP`) PERSISTS past the window —
    the level-6 serial8250 pnp leg now reads the registered
    PNP0501 OBJECT (number + `_CRS`-derived io/irq resources)
    instead of replaying the walk; its ~90-line ad-hoc replay is
    DELETED.
  - DELETED ad-hoc helpers (≈620 lines): `MB42F_PNP_ACPI_IDS`
    (251-row duplicate table), `mb42f_eisa_id_str`,
    `mb42f_matching_id`, `mb42f_ispnpidacpi`, `mb42f_walk_crs` +
    `Mb42fCrs`/`Mb42fDesc`, `mb42f_ids`/`Mb42fIds`, `mb42f_sta`,
    `mb42f_irq_leg` (the remaining two host-bridge `_HID` decode
    sites migrated to `devices::eisa_id_to_string`).

## Verification

- Host differential (live DSDT fixtures, all four sizes):
  - `acpi-parse/tests/devices_scan.rs` 5 cells — the 35-row
    enumeration CENSUS (path/BUS-ID/scan-time `_STA`/ids) pinned
    identical across 256/512/2048/4096; DFS order; Method `_STA`
    legs (LNKA sta=0xb IQST, HPET sta=0xf VEND=0x8086a201) incl.
    the VEND=0 negative leg (34 devices, no HPET entry — proves
    the interpreter RAN the QEMU method, not a constant);
    `eisa_id_to_string` on the fixture `_HID` dwords; no duplicate
    DFS visits (scope-dedup).
  - `pnp/tests/pnpacpi_cells.rs` 2 cells — golden #19: found 4,
    per-device name/number/bus-id/active/capabilities(PNP_READ)/
    ids/resources (kinds, starts, gsis, FINAL trig/pol edge-high,
    COM1 share=1 vs KBD exclusive) in DFS order + the single
    `ACPI: IRQ 4 override to edge(!), high(!)` warning struct;
    `ispnpidacpi` forms.
- Crate gates: acpi-parse 35 + pnp 2 host tests green; new/edited
  files clippy 0 (lib + `--all-targets`); fmt clean; `#![deny
  (warnings)]` on the pnp crate; workspace 142 result-lines green.
- Payload clippy: exactly the 8 baseline sites (103 2285 3003
  3004 3785 3871 3978 4359); fmt clean.
- Image: `dist/ferrinux-mb1-x86_64.bin` sha256
  5a212600463557ce86f8f894d37c9875e3f53b0c616707a7ae682af99c6c5ab3
  (build-record-f10a.json here).
- Boot matrix **f10a pass=20 fail=0** (matrix-f10a.out): all four
  -m sizes reg+flag reached the model gate; flag4096 attempts=2
  (documented platform-flake retry; final log clean, all its
  comparisons green); golden comparisons incl.
  check_rcu_window `[12] all 6 pnp-window messages
  byte-identical` at ALL four sizes and the level-6 window's
  `00:03: ttyS0 ... (irq = 4 ...)` line (the persisted-registry
  consumer) byte-exact (e.g. matrix-f10a/logs/flag-256.log lines
  197-200, 241).

## Artifacts

- matrix-f10a.out — verdict + per-config attempts.
- matrix-f10a/ — cmp captures (20 + 16 check contracts) + logs/.
- build-record-f10a.json — toolchain + input/output hashes.
