- **F.10c — `_CRS` → `struct resource` conversion + platform-device
    resource attachment + tree claims (golden L259 re-earned from
    the real tree) — LANDED 2026-12-19** (this commit; the F.10
    resource-model obligation closing F.10b's recorded pdevinfo
    .res delta): acpi-parse resources.rs gains the generic-device
    converter `acpi_dev_resources` (≙ `__acpi_dev_get_resources` +
    the acpi_dev_process_resource table: memory/io/address_space/
    interrupt legs, wire layouts pinned to drivers/acpi/acpica/
    amlresrc.h + aclocal.h:1126-1137 and the LIVE fixture dumps —
    small-IO bounds from `min + address_length - 1`
    (acpi_dev_get_ioresource), address-space flags incl. the
    producer bit0→IORESOURCE_WINDOW + translation-offset legs,
    granularity==0xfff⇒DECODE_10, caching==3⇒PREFETCH,
    write_protect⇒IORESOURCE_MEM_WRITEABLE, sparse bit5,
    IRQ-per-mask-bit through the policy's NEW `register_gsi` leg
    (x86 IO-APIC identity for ISA gsids; ≥16 fail-loud) with the
    valid_IRQ/irqresource_disabled COUNTED leg, DISABLED mem/io/
    address drops vs DISABLED-IRQ keep, and the fixture-absent
    descriptor shapes (0x81-0x85/0x89/0x8B/0x8C+) FAIL-LOUD —
    notably the LARGE 0x82 is GenericRegister, NOT an EndTag: the
    frozen walk_pnp_crs 0x82-EndTag convention is deliberately NOT
    reproduced, devres tests pin it); `adjust_resources`
    (acpi_platform_adjust_resources crossing-union); the resource
    crate gains the PnP IRQ/mem/io subtype constants; base crate
    `platform_device_add`'s REAL resource loop (name=dev_name fill,
    iomem/ioport root routing by resource_type, `insert_resource`
    against the LIVE tree with the conf1 ABSORPTION, the
    :835-841 unwind + -EBUSY, MAX_DEV_RES≙kzalloc -ENOMEM),
    DeviceRec .nres/.res stores with tree links (BUS/IRQ entries
    counted, never inserted); payload mb42f: the enum loop converts
    each DEVICE-type object's _CRS through the real chain (nwarn/
    adjust-merge/capacity sentinels) and registers with resources,
    leg 1 (acpi_scan_claim_resources) runs the SAME converter +
    the real `__request_region` against the LIVE iomem root with
    the scan.c:2743 BUSY-clear (the golden "acpi PNP0C01:00:
    Reserved [mem 0xb0000000-0xbfffffff]" line now prints from a
    genuine claim; the ad-hoc busy-seed model is DELETED), and a
    full tree endstate gate (ioport/iomem censuses, nesting,
    names, flags, conf1 absorption, events()==0; window bounds
    derived from the LIVE e820 RAM totals). Host cells:
    acpi-parse/tests/resources_devres.rs (4: per-mib expected
    tables for all 5 resource-bearing namespace devices decoded
    INDEPENDENTLY of the converter, adjust-noop, out-of-model
    shapes, disabled-IRQ leg) + drivers-base/tests/
    platform_res_tests.rs (4: fixture endstate incl. absorption +
    DeviceRec stores, -EBUSY rollback, resource-less unchanged,
    capacity ENOMEM). RECORDED UNMODELED: the e820 System-RAM/ACPI
    tree inserts and ioapic_insert_resources (a CLAIM-COLLISION
    sentinel guards DRAC vs the IOAPIC windows; the DRAC success
    holds either way — the ECAM/e820 device region is non-busy and
    MMCONFIG insertion is late_initcall), the "%pR expanded due to
    overlap" dev_info renderer (merge>0 sentinel), the
    "failed to claim resource %d" dev_err renderer (no fixture
    leg), IO-claims ≥ 0x100, and the fixture-absent descriptor
