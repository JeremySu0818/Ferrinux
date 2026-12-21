- **F.10 — ACPI subsystem core** (rust/drivers/acpi): namespace
  objects over the existing acpi-parse crate, tables lifecycle,
  events/SCI, processor; pnpacpi/glue/button lines re-earned.
  - **F.10a — scan device objects + pnpacpi objects (golden #19) —
    LANDED 2026-12-19** (crate `62195fd` + payload half this commit):
    acpi-parse devices.rs (namespace DFS = acpi_walk_namespace order,
    Method `_STA` evaluated through the interpreter — LNKA-H
    IQST/conf1 + HPET VEND/PRD_/SystemMemory, ids,
    acpi_ex_eisa_id_to_string, per-HID BUS-ID ida), pnpids.rs
    (251-id acpi_pnp table + matching_id), resources.rs
    walk_pnp_crs (pnpacpi rsparser consumer + the
    acpi_dev_get_irqresource override chain behind an
    `IrqOverridePolicy` the payload backs with the LIVE mp_irqs/
    io-apic/INT_SRC_OVR/Zen model), exec.rs SystemMemory regions +
    LAnd/LOr/LGreater/LLess + ShiftLeft/ShiftRight, aml.rs ACPICA
    node identity (scope re-entry 279→267, pinned). New
    `drivers/pnp` crate: PnpDev/PnpBus + ispnpiacpi +
    pnpacpi_add_devices (gate order 1-12, in-walk warning sink).
    Payload: golden #19 (L259-L262) re-earned — leg 1 claims from
    the scan-set objects (bid from acpi_device_add), leg 2 from
    pnpacpi_add_devices; the registry persists for the level-6
    serial8250 pnp probe (its ad-hoc replay DELETED, as were the
    mb42f ids/_STA/CRS-walker/matching_id/ispnpidacpi/irq_leg
    helpers ≈620 lines). 7 host cells pin the census + golden #19
    differentially. STILL OPEN in F.10: pnp *driver* match/probe
    objects (the 8250 pnp driver re-earn, F.11), tables
    lifecycle/events/SCI/processor, acpi glue.
  - **F.10b — fixed power-button pair (golden #20, L300-L301) via
    the REAL scan-fixed + default-enumeration + input core + button
    probe — LANDED 2026-12-19** (this commit; design
    docs/design/f10b-button-input.md): base crate DriverType
    .acpi_ids + DeviceRec .acpi_hid companion (+ platform_match
    :1450 acpi_driver_match_device exact-strcmp leg, companion set
    between device_initialize/device_add); acpi-parse: shared
    HidCounters + devices::add_fixed_device (acpi_bus_scan_fixed
    object legs: PWRF/SLPF bus ids, forced LNXPWRBN/LNXSLPBN hid,
    _STA 0xF), fadt.rs ACPI_FADT_POWER/SLEEP_BUTTON (+ the FADT
    `flags` OFFSET CORRECTION: 0x70/112, not 116 — the M-B.46-F-era
    "live 0x801" reading was offset-116 reset_register-head; real
    flags 0x84A5, bit4 clear bit5 set, fully validated against
    QEMU q35), fixed_events.rs (acpi_install_fixed_event_handler
    slot table), DevIds.hid_valid (platform_id gate); NEW crates
    drivers/input (input core era: class_register, device alloc/
    capability/register over the base device core, input_no, the
    :2440 event, class-glue path) + drivers/acpi/button (probe
    :672-768: table match, type switch, phys snprintf, fixed-event
    install, devm-unwind modeling; LID + control-method notify/GPE
    legs are EXPLICIT out-of-model errors, never fake success);
    payload: mb42f window gains the acpi_bus_scan_fixed objects,
    input_init (level-4 deviation documented), the REAL
    acpi_default_enumeration loop (scan-handler/pnp-table/system-
    dev/forbidden legs, _DEP + video-method sentinels, walk_pnp_crs
    decode-gate with second-override-line sentinel,
    platform_device_register with companion — 5 platform devices
    real: PNP0A08/QEMU0002/PNP0B00/PNP0103/LNXPWRBN), the scan set
    persists (MB42F_SCANSET), and the mb46f button synthesis block
    is DELETED — replaced by the real platform_driver_register +
    probe trampoline at the golden slot. 4 button cells + 3
    extended scan cells pin the chain. RECORDED UNMODELED (all
    console-silent on this family, explicit sentinels where they
    could print): container/processor/processor_container/link
    scan-handler SUBSYSTEM devices (their objects are consumed,
    not platform-enumerated — the container_subsys/LNXCPU/pci_link
    device bodies), the pdevinfo .res resource ATTACHMENT (device
    created resource-less; F.10 resource-model obligation —
    RESOLVED by F.10c below),
    physical-node attach (PCI/processor companions), EC opregion
    registration, device_init_wakeup (pure PM state), the PM1
    event-enable REGISTER WRITE of acpi_enable_event (lands with
    the events/SCI runtime), _DEP deferred-probe machinery, the
    video bus device, button remove/init sysfs legs, the input
    core's handlers/multiprotocol legs.
