# F.10b — ACPI fixed-button objects, platform enumeration, input core

Adopted 2026-12-19. Baseline: pinned Linux 7.3.9
(`/home/jeremy/ferrinux-ref/linux`, d88db0afb). Golden targets:
reference boot log L300-L301 (`input: Power Button as
/devices/platform/LNXPWRBN:00/input/input0` + `ACPI: button: Power
Button [PWRF]`), replacing the mb46f PARTIAL-model synthesis.

## 1. The sleep-button mystery — RESOLVED (FADT flags offset bug)

The mb46f synthesis evidence recorded "live FADT flags = 0x801,
bits 4+5 clear" from `rd32(fadt_addr + 116)`. **Offset 116 is not
`flags`.** In the pinned packed layout (`struct acpi_table_fadt`,
include/acpi/actbl.h:199-256) `flags` is at **offset 112 (0x70)**;
offsets 116-119 are the first four bytes of `reset_register`
(`acpi_generic_address`: space_id=1 SystemIO, bit_width=8,
bit_offset=0, access_size=0 = `0x00000801`) and 120-127 carry the
address `0xCF9`. The look-alike value misled the earlier read.

Correct decode of the captured fixture
`tests/fixtures/acpi/fadt-2048.bin` (byte-exact capture, checksum
validated per tests/fixtures/acpi/PROVENANCE.md; every field lands
on the known QEMU q35 value — facs 0x7ffe0000, dsdt 0x7ffe0040,
sci_int 9, smi 0xb2, enable/disable 2/3, PM blocks
0x600/0x604/0x608/0x620, c2/c3 latencies 0xfff, century 50,
boot_flags 0x2 = ACPI_FADT_8042, reset SystemIO 0xCF9):

    flags @112 = 0x84A5 = WBINVD(0) | C1_SUPPORTED(2) |
                 SLEEP_BUTTON(5) | S4_RTC_WAKE(7) |
                 RESET_REGISTER(10) | PLATFORM_CLOCK(15)
    (bit names per include/acpi/actbl.h:276-296)

- bit4 `ACPI_FADT_POWER_BUTTON` (1<<4) CLEAR ⇒
  `acpi_bus_scan_fixed` (scan.c:2869-2877) creates the fixed
  `ACPI_BUS_TYPE_POWER_BUTTON` object ⇒ the golden pair. ✓
- bit5 `ACPI_FADT_SLEEP_BUTTON` (1<<5) **SET** ⇒ NO fixed
  `SLEEP_BUTTON` object is ever created ⇒ no Sleep Button input,
  no second button pair — exactly what ALL goldens show
  (golden `input1` = AT keyboard confirms input0 is the only
  pre-serio input). Mystery closed; no deeper leg needed.

The acpi-parse crate was already correct: `fadt.rs` defines
`FLAGS = 0x70`, and host test `tests/parse.rs:245` has asserted
`f.flags == 0x84A5` since F.10a. Only the payload's ad-hoc
`rd32(fadt_addr + 116)` gate (main.rs, mb46f synthesis) read the
wrong offset; that entire synthesis block is replaced by this unit.
Historical evidence text carrying "0x801" is preserved
(docs/evidence/mb46f-level6-devicerun-20261218/README.md); this
document is the correction of record.

## 2. Pinned producer chain (line-verified)

    acpi_scan_init (scan.c, subsys_initcall; acpi_bus_scan THEN)
      acpi_bus_scan_fixed ()                        scan.c:2869-2877
        iff !(flags & (1<<4)): acpi_bus_add_fixed_device_object(POWER_BUTTON)
        iff !(flags & (1<<5)): acpi_bus_add_fixed_device_object(SLEEP_BUTTON)
      acpi_bus_add_fixed_device_object              scan.c:2860-2866
        acpi_add_single_object(&adev, handle=NULL, type, false)
          acpi_init_device_object (scan.c:1876-1906):
            parent = acpi_find_parent_acpi_dev(NULL) = acpi_root
            device->dev.bus = &acpi_bus_type
            acpi_device_get_busid (:1252-1256): bus_id = "PWRF"/"SLPF"
            acpi_set_pnp_ids (:1532-1536): forced HID
              ACPI_BUTTON_HID_POWERF "LNXPWRBN" / _SLEEPF "LNXSLPBN"
              (include/acpi/acpi_drivers.h:24-25)
        acpi_device_add (scan.c:770-800): dev name = hid + ":%02x"
          via acpi_bus_id_list per-HID ida ⇒ "LNXPWRBN:00" (shares the
          id_list counters with the namespace scan — modeled by
          threading the devices.rs HidCounters through both passes)
        acpi_default_enumeration (scan.c:2304+) →
          acpi_create_platform_device (drivers/acpi/acpi_platform.c:144+):
            forbidden_id_list gate (:30-38; fixed hid not listed)
            device_type != ACPI_BUS_TYPE_DEVICE ⇒ NO _CRS walk
            name = dev_name(&adev->dev) = "LNXPWRBN:00"
            id = PLATFORM_DEVID_NONE, parent =
              acpi_bus_get_primary_device(acpi_root) = NULL ⇒
              platform_device_add defaults dev.parent = &platform_bus
              (platform.c) ⇒ /devices/platform/LNXPWRBN:00 (golden ✓)
            pdevinfo.fwnode = &adev->fwnode ⇒ the platform device
              carries the ACPI companion (hid) — feeds
              platform_match's acpi leg and ACPI_COMPANION(dev) in probe

    acpi_default_enumeration runs for EVERY enumerated device
    (namespace set included): match_string(acpi_system_dev_ids =
    {"PNP0C01","PNP0C02"}) ⇒ NO platform device (system-dev list leg,
    resource reservation deferred — recorded absent); else
    acpi_create_platform_device with the forbidden_id_list gate.
    On the fixture family: 14× PNP0C01 → system-dev leg; PNP0000,
    PNP0100, PNP0200 → forbidden; the remainder (PNP0A03 host,
    PNP0B00, PNP0303, device-class nodes) get platform devices;
    no _DEP ⇒ enumeration_by_parent false everywhere (grep-verified
    0 `_DEP` in the DSDT fixtures); no backlight devices.
    Button-id safety: the DSDT fixtures contain NO PNP0C0C/0D/E
    string or EISA form and no PRP0001 (scan-verified) ⇒ the only
    device matchable by button_device_ids is the fixed LNXPWRBN
    object. A control-method button (notify/GPE legs) is therefore
    an explicit out-of-model sentinel, never a silent skip.

    drivers/base: platform_match leg 2 (platform.c:1450)
      acpi_driver_match_device (acpi/bus.c:1106-1117):
        acpi_ids = drv->acpi_match_table; None ⇒ OF leg (0, no OF)
        __acpi_match_device(companion, ids, ...) (bus.c:998-1036):
          !device || !status.present ⇒ false   (our companions are
          always present: pnpacpi sets companions only for present
          devices (core.c:230-238 gate) and default enumeration only
          enumerates present devices)
          per device id (pnp.ids): exact strcmp vs id->id
            (id->cls leg: no cls entries in this era — recorded absent)
          PRP0001/DT leg: no PRP0001 on the fixtures — recorded absent
      driver_register → bus_add_driver autoprobe → driver_attach
      (bus.rs modeled) ⇒ probe fires for the single matching device.

    drivers/acpi/button.c probe (acpi_button_probe :672-768):
      acpi_match_acpi_device(button_device_ids, adev) + exact
        hid==id->id check (:683-685) — LID w/ init_state disabled
        :687-689 (lid_init_state defaults to ACPI_BUTTON_LID_INIT_
        METHOD=2, not DISABLED ⇒ leg passes for a LID; LID remains
        out-of-model: proc-fs/quirk legs)
      input = devm_input_allocate_device(dev) — sets input->dev.parent
        (drivers/input/input.c devm wrapper)
      POWER leg (:719-723): name "Power Button",
        input_set_capability(EV_KEY, KEY_POWER 116), (EV_KEY,
        KEY_WAKEUP 143); SLEEP leg (:725-728): "Sleep Button",
        KEY_SLEEP 142.
      phys = "<hid>/button/input0" (:741-742); id.bustype = BUS_HOST;
      input_register_device (:2395+):
        __set_bit(EV_SYN); dev_set_name "input%lu" from
          static atomic_t input_no = ATOMIC_INIT(-1) (input.c:1957)
          ⇒ first device is input0 (golden ✓)
        device_add → get_device_parent (core.c:3316+): class "input"
          glue class_dir under the class-less platform parent ⇒
          /devices/platform/LNXPWRBN:00/input/input0
        pr_info("%s as %s", name, kobject_get_path) (:2440) —
          pr_fmt KBUILD_BASENAME ⇒ "input: " (line L300)
      devm_acpi_button_init_wakeup (:573-577):
        device_init_wakeup(dev, true) — pure dev->power state;
        recorded absent leg (no consumer in this window)
      devm_acpi_button_add_event_handler (:660-670) →
        acpi_button_add_event_handler (:619-657): fixed POWER object ⇒
        acpi_button_add_fixed_event_handler(ACPI_EVENT_POWER_BUTTON)
        → acpi_install_fixed_event_handler (ACPICA evxface: registers
        acpi_gbl_fixed_event_handlers[evt] + enables the PM1 event
        bit). FAILURE ⇒ -ENODEV ⇒ generic dd probe-fail print — the
        golden has none, so the install must succeed. Modeled as the
        acpi-parse fixed-events table state (slot + enabled mask);
        the PM1-enable I/O write belongs to the F.10 events/SCI
        runtime obligation (recorded).
      pr_info("%s [%s]", input->name, acpi_device_bid(adev)) (:766)
        ⇒ "ACPI: button: Power Button [PWRF]" (L301; bid literal
        from the get_busid switch, NOT the hid:%02x dev name)
    acpi_button_init = device_initcall (:835 platform_driver_register)
      ⇒ the pair prints inside the modeled level-6 device run, at the
      existing golden slot between the drm_connector line and the
      serial8250 banner.

## 3. Placement decisions

1. **Level-4 vs level-5 deviation (recorded).** Upstream the fixed
   scan + default enumeration run at subsys_initcall (acpi_scan_init,
   level 4) while the payload's scan-set machine lives in the
   fs_initcall pnp window (pnpacpi_init really IS fs_initcall,
   core.c:310). The window is the current modelling point for the
   ACPI scan set; fixed-scan + platform-device creation run there,
   after `enumerate_devices` and before the pnpacpi steps (the
   upstream relative order ns-scan → fixed-scan → pnpacpi is
   preserved). No observable output differs (both outputs are
   level-6 prints; pnpacpi never binds the button —
   is_pnpidacpi("LNXPWRBN"/"LNXSLPBN") is false and the crate's
   pnpacpi walk gates on it). Input class_register (upstream
   subsys_initcall input_init, input.c:2821) is modelled at the same
   point (level-4 semantics, before any level-6 consumer; ordering
   against acpi scan is unobservable — both silent).
2. **Scan objects stay crate-side** (acpi-parse devices.rs):
   `AcpiDevice` gains `bus_id` (the `pnp.bus_id` field: object-name
   for namespace devices — NOT consumed by any output yet, carried
   honestly — and the "PWRF"/"SLPF" literal for fixed objects) and a
   `device_type` tag; the fixed scan appends to the same `DeviceSet`
   threading the SAME `HidCounters` (baseline `acpi_bus_id_list` is
   global across both passes).
3. **Base-crate companion.** `DeviceRec` gains `acpi_hid`/
   `acpi_hid_len` (≙ `ACPI_COMPANION(dev)` — single-id restriction
   recorded: the objects setting companions here (fixed buttons,
   namespace platform devices via pdevinfo.fwnode, future pnp) each
   carry ≥1 id and matching reads only consult
   `acpi_device_hid`-first + the full ids list; a multi-id companion
   would need the list — explicit TODO in code). `DriverType` gains
   `acpi_ids: Option<&'static [&'static [u8]]>` ≙
   `driver.acpi_match_table`; `platform_match`'s :1450 leg becomes
   the bus.c semantics above (was a documented 0-constant).
4. **Crate layout.** `rust/drivers/input` (input core: InputDev/
   InputCore + class + numbering + register + the L300 print as an
   event; input_class ≙ input.c's class, registered through the base
   crate's class_register); `rust/drivers/acpi/button` (button.c
   probe/remove mirror + button_device_ids data, driven through an
   explicit `ButtonCtx` so no globals live in the crate);
   `acpi-parse::fixed_events` (ACPICA `acpi_gbl_fixed_event_handlers`
   table state). The payload owns the DriverType literal + a thin
   ProbeFn trampoline (orchestration), renders both console lines
   from the crates' ordered event queue (vgaarb pattern), and keeps
   the out-of-model sentinels.
5. **Namespace platform devices ARE created for real** (all
   enumerated namespace devices minus system-dev/forbidden legs) so
   `acpi_default_enumeration` is a genuine state machine, not a
   button-only special case. `_CRS` for `ACPI_BUS_TYPE_DEVICE`
   devices is walked with the existing resources.rs walker purely as
   the count/no-error gate (ERR ⇒ no platform device, upstream);
   attaching resource objects to pdevs is recorded in inventory 08
   as an F.10 obligation. `physical_node_count` is 0 for every
   device in this window (no physical-node attachments are modeled
   yet — consistent).
6. **Control-method button sentinel.** A companion hid matching any
   `button_device_ids` entry from the NAMESPACE (PNP0C0C/D/E) makes
   the payload fail loud — the notify/GPE/lid legs are unimplemented
   baseline functionality tracked in inventory 08, never a fake pass.

## 4. Verification plan

- Host cells: platform_match acpi leg (hit/miss/no-companion/
  no-table); devices.rs fixed scan (gate bit combinations, id/bid/
  bus_id strings, counter threading, DevIdsLimit); fixed_events
  table install/dup/exhaust; input register (numbering, path via
  kobject table, event content, EV_SYN set); button probe cells over
  a synthetic power + sleep DeviceSet end-to-end (names, caps,
  phys, event order, fixed-event slots, ENODEV/Unsupported shapes).
- Payload: FADT flag gates from the parsed Fadt (1<<4 / 1<<5);
  object endstate gates after the window (dev names, parent chain,
  class, input0 number, fixed-event table state, companion hids);
  level-6 pair re-earned byte-exact from the probe path; the old
  synthesis + `+116` read deleted.
- Full gates: workspace tests, clippy budgets (payload exactly the
  8 baseline sites; new crates 0 both targets), fmt, xtask build,
  20-check matrix, golden window check.
