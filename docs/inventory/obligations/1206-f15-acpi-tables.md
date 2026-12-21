- **F.15 — ACPI early table lifecycle** (rust/drivers/acpi/acpica
  tbtables + decompress-boot RSDP stage): the golden L37-L53
  lifecycle (checksum-verification line, 8 header lines, 7 Reserving
  lines) + the table state every later ACPI era reads.
  - **F.15a LANDED 2026-12-20** (matrix f15a2 **20/20**; evidence
    `docs/evidence/f15a-acpi-table-lifecycle/`): FUNCTIONAL — the
    full ACPICA locate/parse/install/reserve state machine
    (`acpi_boot_table_init` → `acpi_locate_initial_tables` →
    `acpi_initialize_tables` → `acpi_tb_parse_root_table` →
    `acpi_tb_install_standard_table` (index-target legs, SILENT
    full-array no-op, enabled-path dup/VERIFIED, DSDT
    install-on-FACP-leg + re-install-compare leg) → FACP hook
    (pinned acpi-parse fadt model) → `acpi_reserve_initial_tables`
    over the REAL MB5C memblock reserved list (RegionList::add =
    memblock_reserve mirror). Golden-values endstate gates every
    boot (DISABLED family: count 7, fadt/dsdt/facs indices +
    xfacs INVALID +
    dsdt_revision, sig order == golden install order, flags,
    reserve-COVERAGE, DSDT cross-check vs FADT reparse, header
    drift). Decompressor `get_rsdp_addr` stage fills
    boot_params.acpi_rsdp_addr (@0x070) — the payload's
    rsdp-bootparam CONTRACT gate. Consumer migration: `acpi_rsdp()`
    prefers the latched root pointer (osl.c), `acpi_find_table()`
    consults the INSTALLED descriptors (acpi_table_parse ⇒
    acpi_get_table — one-place migration of every era consumer),
    mb36f FACP/DSDT/SSDT-load/FACS legs read descriptors
    (walk_root leg retired). Crate seams generic for payload
    monomorphization (x86_64-unknown-none core is panic=abort —
    `dyn` calls fail payload codegen; canonical payload gates
    now run with the xtask RUSTFLAGS + --target none). RECORDED
    (design f15 §7): D-15-1 dmi_check_system quirk era, D-15-2
    kexec acpi_rsdp, D-15-3 EFI legs, D-15-4 legacy scan
    host-pinned, D-15-5 map-failure unreachable, D-15-6 table
    upgrade installs nothing, D-15-7 ACPI_EXCEPTION rendering —
    `disable_acpi` lineage stays fail-loud.
  - **F.15b LANDED 2026-12-20** (matrix f15b2 **20/20**; the
    f15b1 launch exposed and drove the check_rcu_window [10]
    anchor-contract migration (migrated checker re-passes the
    valid f15b1 boot rc=0); evidence
    `docs/evidence/f15b-acpi-boot-init/`): FUNCTIONAL — the
    `acpi_boot_init` era (golden L59-L68) at the TRUE setup.c:1241
    position (NUMA→cluster→refined-jiffies bracket), replacing the
    state-only F.7b probe placement. All legs real: PM-Timer
    FADT-select leg + `pmtmr_ioport` state; per-leg type-filtered
    MADT walks (actbl2.h:1276-1286 enums — pinned by BOOT-OBSERVED
    census probe after a guessed-enum first attempt dropped the
    type-4 LAPIC_NMI silently, documented in design §5): LAPIC
    census + `acpi_lapic`, LAPIC_NMI printer, IO_APIC →
    mp_register_ioapic (live MMIO VER) + the golden `IOAPIC[0]`
    print from live state, INT_SRC_OVR print→SCI arm (compat
    rewrite 0→3/0→3 modeled)→mp_override_legacy_irq→
    `acpi_sci_override_gsi`, mp_config_acpi_legacy_irqs, NMI_SRC
    print+TBD, Using-ACPI from REAL acpi_lapic&&acpi_ioapic, HPET
    space_id/seq/address decode + `hpet_address`/`hpet_blockid`
    + the print MOVED to this era (exactly-once verified). New
    state gates: lapic-census {0..3}, pmt==model==0x608,
    int_src_ovr bits, sci-gsi 9, PCAT_COMPAT + 0xFEE00000,
    HPET facts, f7b mp_irq/gsi gates carried. Sentinel family
    `f15b` incl. cmdline refusals at the first consumer point
    (noapic/nolapic/acpi_noirq/acpi=/acpi_sci=/
    acpi_skip_timer_override) and unmodeled-leg detection
    (synthetic-sci, x2apic, sapic, broken-HPET, extra BOOT/BGRT/
    SPCR tables). DEBTS (design §4/§5): generic_processor_info
    ownership (mb33), acpi_penalize_sci_irq (F.9 consumers pin
    effects), hpet_res late-era, NODE_DATA gap, DMI D-15-1.
    Cluster window byte-exact both geometries; workspace 1028/0.
