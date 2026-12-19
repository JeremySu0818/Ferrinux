# F.10b — fixed power-button pair (golden #20, L300-L301) from the REAL scan-fixed + default-enumeration + input core + button probe

Date: 2026-12-19. Unit: F.10b (inventory 08 F.10); design
`docs/design/f10b-button-input.md` (pinned producer chain §2,
placement/deviation §3, the FADT `flags` offset correction §1).
Replaces the M-B.46-F announcement-era synthesized button pair.

## Key derivations (docs/design/f10b-button-input.md)

- **FADT `flags` is at offset 0x70 (112), NOT 116** — the
  M-B.46-F-era live read `rd32(fadt+116)` decoded the
  `reset_register` GAS head and printed "live 0x801"; the real
  fixture flags are **0x84A5** (bit4 POWER_BUTTON CLEAR → fixed
  power object; bit5 SLEEP_BUTTON **SET** → NO sleep object —
  matching every golden; cross-validated field-by-field against
  QEMU q35's FADT builder). PROGRESS.md's historical record
  corrected in place.
- The `acpi_pnp` **scan handler** (`acpi_pnp.c:348`, attach
  returns 1) is what keeps the legacy ISA devices (KBD_/MOU_/
  LPT1/COM1) off the platform bus — the single golden "ACPI: IRQ
  4 override" line is thus derived ONCE (leg 2's pnpacpi walk),
  with no second default-enumeration walk printing.
- The default-enumeration dispatch per `acpi_bus_attach`
  :2437-2467 + `acpi_default_enumeration` :2315-2352 +
  `acpi_create_platform_device` (acpi_platform.c): fixture
  family platform devices = **PNP0A08:00** (PCI0),
  **QEMU0002:00** (FWCF), **PNP0B00:00** (RTC_), **PNP0103:00**
  (HPET — no _CRS IRQ, Memory32Fixed only; RTC IRQ8 has no MADT
  override ⇒ no second warning line, faithful `walk_pnp_crs`
  decode + nwarn==0 gate) and **LNXPWRBN:00** (the fixed object).
  Skip legs: pnp table (leg 2's objects), link/container/
  processor/processor-container/memory/generic scan-handler ids,
  PNP0C01/PNP0C02 (system-dev list → leg 1), forbidden_id_list,
  `!hid_valid` (no _HID), SMB0001+CRS.

## What landed

- Base crate (`drivers/base`): `DriverType.acpi_ids` (the
  `acpi_match_table` leg), `DeviceRec.acpi_hid` companion (set
  between device_initialize/device_add), `platform_match`'s
  :1450 `acpi_driver_match_device` exact-strcmp leg (host cell
  `f10b_platform_match_acpi_companion_leg`); devices/pnp: the
  `dev->name = bus_id` semantics fix + `dev_name`/`bus_id`/
  `device_type` field split in `acpi_parse::devices` (golden
  claim-pass bytes unchanged).
- `drivers/acpi/acpi-parse`: shared `HidCounters` threaded into
  `enumerate_devices` + `add_fixed_device` (acpi_bus_scan_fixed
  :2860-2877 object legs: PWRF/SLPF bus ids, forced
  LNXPWRBN/LNXSLPBN hid, _STA 0xF, shared instance counters),
  `fadt.rs` flags consts (offset-corrected), `fixed_events.rs`
  (`acpi_install_fixed_event_handler` slot table + enable leg +
  AE_ALREADY_EXISTS), `DevIds.hid_valid` (platform_id gate).
  Pre-existing test-target clippy drift fixed (exec_osc/parse —
  6 warnings, F.10a gate gap).
- NEW `rust/drivers/input` crate: the input core era —
  `class_register(input_class)`, device alloc (devm leg) /
  capability / register over the base device core, `input_no`
  ATOMIC_INIT(-1) numbering, the :2440 print event with the
  kobject class-glue path.
- NEW `rust/drivers/acpi/button` crate: `acpi_button_probe`
  (button.c:672-768 — table match, type switch, phys snprintf
  `%s/button/input0`, BUS_HOST/product, input register,
  fixed-event install by device_type, :766 event; devm-unwind
  on the notify leg modeled as slot release);
  `ButtonErr::LidNotModeled`/`NotifyNotModeled` explicit
  out-of-model (never a fake success).
- Payload (main.rs): the mb42f window gains
  the fixed-scan objects, `input_init`, the REAL default-
  enumeration loop (gates above + `_DEP`/video-method/second-
  override sentinels, `platform_device_register` with companion)
  and persists `MB42F_SCANSET`; the mb46f synthesis block (the
  offset-116 FADT read + two hardcoded `record()` lines) is
  DELETED — the golden slot now runs
  `driver_register(&F10B_BUTTON_DRIVER)` → `bus_add_driver` →
  `driver_attach` → `platform_match` (acpi leg) → the probe
  trampoline, rendering L300 (input core event) + L301 (button
  event) from the probe's real state; endstate gates assert the
  button/input/fixed-event/pdev-companion objects.

## Verification

- Host tests: acpi-parse 8 cells (incl. f10b_fixed_button_scan,
  f10b_fixed_instance_shares_id_list, f10b_fixed_event_table);
  acpi-button 4 cells (golden pair bytes + object endstate, full
  sleep leg, out-of-model legs, plain input core); pnp 2 cells
  unchanged; base driver-model cell; workspace `cargo test
  --release` green.
- Clippy: every crate lib + `--all-targets` 0; payload clippy
  EXACTLY the 8 baseline sites; all touched crates fmt-clean;
  new crates `#![deny(warnings)]` + `#![no_std]`.
- Build: `build-record-f10b.json` (xtask), image
  `d15bb69d90663db5caac0e2003621af3a43d6bff98816888b53372e547408cc4`.
- Boot matrix **f10b: `MATRIX f10b pass=20 fail=0 (of 20)`** — see
  `matrix-f10b.out` + `matrix-f10b/` (copied). 19/20 boots reached
  the model on attempt 1; flag4096 took 2 attempts (attempt 1 = the
  known `tsc era pit-fail` host flake, preserved at
  `matrix-f10b/logs/attempts/flag4096.try1.log`, retried per the
  documented policy; no other sentinel or retry). **Capture-family
  note (investigated, not an anomaly):** the four `reg-*` logs are
  the short (~1.8 KB) protocol-subset captures — the documented
  `ferrinux.meminfo` gating design since M-B.13e ("the reg boots
  emit only the protocol subset", PROGRESS 2026-12-17); their byte
  shape is identical to the f10a matrix's reg logs (diff-verified
  modulo build timestamps). The button pair + single IRQ-4 override
  appear exactly once in EACH of the four full `flag-*` boots
  (grep-verified), and all 20 boots passed the in-boot endstate
  gates (every log ends with the MB5A sentinel; a gate failure
  panics before it).

## Honest status

FUNCTIONAL for the modeled slice: the button pair now originates
from a real namespace-scan → fixed-scan → default-enumeration →
platform device + companion → driver bind → probe → input core
registration + ACPICA fixed-event install chain; the boot line is
a byproduct. RECORDED UNMODELED (inventory 08 F.10b): handler
subsystem device bodies (container/LNXCPU/pci_link), pdevinfo
resource ATTACHMENT (device created resource-less), physical-
node attach, EC opregions, device_init_wakeup PM state, the PM1
enable-register WRITE (events/SCI era), _DEP deferral, video bus
devices, button remove/init legs, input handlers/mt legs. The
sleep-button leg is real in the model (host cells) but
unobservable on this FADT family.
