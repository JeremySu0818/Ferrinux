  - **F.16d-1 LANDED 2026-12-20** (matrix f16d1a **pass=20
    fail=0**, 8/8 reached-model [flag256 attempts=3, flag512
    attempts=2, sanctioned pit flakes], 20/20 comparators
    DIFF-PASS; evidence `docs/evidence/f16d1-nosave-pci-gap/`;
    design `docs/design/f16d1-nosave-pci-gap.md`): FUNCTIONAL —
    `e820__register_nosave_regions(max_pfn)` (setup.c:1257) walks
    the LIVE post-trim kernel table (the trim_bios_range page-0
    split IS the golden's first line); `register_nosave_region`
    literal (silent start>=end, adjacency-merged list state =
    hibernate-era debt, ARGUMENT-range Report print, nosave-cap
    = memblock_alloc_or_panic analogue);
    `e820__setup_pci_gap` (:1261) literal `e820_search_gap`
    (all entry types, SZ_4M seed, `>=` ties last, next-entry-start
    clamp, beyond-last leg) + faithful pr_err arm +
    `pci_mem_start` state (PCI-resource era debt). The final
    register call SILENT per-geometry (start==end==max_pfn,
    0xffdf/0x1ffdf/0x7ffdf/0x180000). PER-GEOMETRY gap line
    byte-exact all four goldens — INDEPENDENT host model
    `derive-nosave-gap.py` ALL MATCH pre-code (and caught the
    BIOS-constants + constant-gap-line author errors). Spot
    4096/2048/512/256 zero-sentinel byte-exact; reg4096
    compare_boot DIFF-PASS; 8 checker runs rc=0.
  - **F.16d-2 LANDED 2026-12-20** (matrix f16d2a **pass=20 fail=0**
    — 16 original + 4 after the flag256 boot exhausted 5 sanctioned
    pit-flake attempts and was re-run under the identical boot_model
    policy, reaching-model on try 8; all 7 flake logs preserved +
    verified sentinel-pure, evidence
    `docs/evidence/f16d2-paravirt/f16d2a/`; design
    `docs/design/f16d2-paravirt.md`): FUNCTIONAL —
    `init_hypervisor_platform()` (setup.c:1019, hypervisor.c:64-112)
    over the fixture-compiled table {vmware, ms_hyperv, kvm}
    (hypervisor.c:28-47 under the reference .config): live
    cpuid.1:EDX[31] gate, `nopv` early-token leg, table-order
    detectors (real CPUID sigs, F.16c DMI-serial strstr + REAL
    inl(0x5658) probe for vmware's else-if leg, kvm's
    0x40000000..0x40010000 step-0x100 scan), STRICT `pri >` merge;
    fixture = TCG native ⇒ honest silence (guest sig ⇒ C's
    `Hypervisor detected:` rendered FIRST then
    `f16d2-guest-era` fail-loud — init_platform/guest_late_init/
    pv_info-name/paravirt-patching/x2apic-hooks recorded as guest
    DEBT). `x86_init.oem.banner()` (:1269, x86_init.c:94 ⇒
    default_banner paravirt.c:42-46) prints the golden `Booting
    paravirtualized kernel on bare hardware` (L82 m4096/L79 others)
    exactly once; `F16D2_X86_HYPER`/`F16D2_BANNER_DONE` state.
  - **F.16d-3 LANDED 2026-12-20** (matrix f16d3a **pass=20 fail=0**,
    8/8 boots reached-model — flag512 try3 after two sanctioned
    `tsc era pit-fail` flakes, both logs preserved sentinel-pure;
    evidence `docs/evidence/f16d3-cpu-topo/`; design
    `docs/design/f16d3-cpu-topo.md`): CPU topology FUNCTIONAL at
    setup.c:1247 — the 9-line golden `CPU topo:` cluster derived
    LIVE: CPUID **0xB** ext walk (topology_ext.c:46-144, THE fixture
    shift source — proven live by the `f16d3-xtopo` sentinel detail
    `0xb` on image 82c51558…, both sentinel logs preserved as
    evidence) with parse_8000_0008 (topology_amd.c:14-46) as C's
    short-circuit fallback arm; the acpi_parse_lapic MADT walk →
    topo_register_apic with all check_for_real_bsp arms; silent boot-
    APIC registration on the C-early `apic_bsp_addr` MADT decode
    (the `lapic-base-unlatched` sentinel on image b1693bb4… forced
    modeling early_setup_apic_mappings' early decode — payload now
    SHARES one apic_bsp_addr() decode across the F.16d-3 boot-id
    read and the F.7a era); nr_assigned_cpus=1 reserved-CPU#0
    semantics (topology.c:66); MAX_LOCAL_APIC=32768 recorded with
    the 256-bit modeled window + f16d3-apiccap sentinel. Live-probe
    fail-loud legs PROVEN inactive on this fixture: 0x1F, 0x80000026,
    TOPOEXT (0x80000001:ECX[22]), NODEID (bit 19), x2APIC
    (APICBASE[10]); guest-era/future-fixture activation of any =
    honest sentinel, XTOPOLOGY MSR-boot-id variants unmodeled debt.
    Host model `derive-cpu-topo.py` ALL MATCH pre-code both goldens.
    `set_nr_cpu_ids(4)` state is the F.17 feed.
