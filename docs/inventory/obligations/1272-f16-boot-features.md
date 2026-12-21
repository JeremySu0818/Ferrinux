- **F.16 — e820→RAMDISK setup-features cluster** (arch/x86/kernel
  setup.c :975-1076 legs; spec `docs/design/f16-e820-to-ramdisk-
  cluster.md`, golden gap L28-L37 m4096): NX configure/report, APIC
  static calls, DMI/SMBIOS, MTRR/PAT, SMP MP-table — the stream
  families between the e820 table and RAMDISK.
  - **F.16a LANDED 2026-12-20** (matrix f16a1 **20/20**, one
    sanctioned `tsc era pit-fail` retry; evidence `docs/evidence/f16a-nx-apic-static-calls/`; design
    `docs/design/f16a-nx-apic-static-calls.md`): FUNCTIONAL —
    `x86_configure_nx`+`x86_report_nx` (setup.c:848-870) with the
    exact generic_identify extended-CPUID chain (common.c:1061-
    1065) + `apic_setup_apic_calls` (apic/init.c:83-89, native-
    driver wiring FACT, 15 slots pinned) at the golden L26-L27
    position; `acpi_mps_check` documented MPPARSE=y config-gated
    no-op. Gates: nx-absent (after faithful NOTICE arm),
    `calls-after-native`+`native-base` cross-legs IN
    f7a_setup_local_apic (the initial in-era f7a_lapic_base gate
    was WRONG — F.7a latch not yet established; recorded),
    endstate. Windows BYTE-EXACT both geometries; windows checkers
    8/8 rc=0; reg compare_boot DIFF-PASS; workspace 1028/0.
    DEBTS: pte-mask word + static-call machinery to the
    page-table/APIC-driver-object eras.
  - **F.16e LANDED 2026-12-20** (matrix f16e1 **20/20**, all 8
    boots first-try; evidence `docs/evidence/f16e-mp-table/`;
    design `docs/design/f16e-mp-table.md`): FUNCTIONAL —
    `mpparse_find_mptable` + `smp_scan_config` (mpparse.c:556-636,
    setup.c:1076 position between max_low_pfn and the memblock
    ingestion): real 3-range 16-stride scan + EBDA leg over the
    identity-mapped low 1 MiB, the exact match predicate on the
    7.3.9 `mpf_intel` layout (physptr@4/length@8/spec@9/checksum
    @10 — an earlier spec sketch had the WRONG layout/length
    semantics, corrected from source pre-coding), the print byte-
    exact vs golden L37/L35 (fixture anchor 0x000f66c0 found LIVE
    in the third scan), memblock fp+mpc reserves idempotent in the
    REAL reserved list (check_meminfo rc=0 re-VERIFIED both
    geometries); `smp_found_config`/`mpf_base`/`mpf_found` state
    facts for the mpparse/topology era; `mp-absent` fixture-shape
    gate only.
  - **F.16b LANDED 2026-12-20** (matrix f16b1 **20/20**;
    evidence `docs/evidence/f16b-mtrr-pat/`; design
    `docs/design/f16b-mtrr-pat.md`): FUNCTIONAL — `cache_bp_init`
    (cacheinfo.c:751-757) + `mtrr_bp_init`/`get_mtrr_state`/
    `mtrr_build_map` + the full cache_map overlap engine (generic.c
    add/clr/rm/get_effective — literal translate incl. the merge
    scan-index corrections) + `pat_bp_init`/`init_cache_modes` +
    the REAL cache_cpu_init bracket (CR0.CD, SELFSNOOP-gated wbinvd,
    CR4.PGE save/clear, CR3 reload, mtrr_disable/enable, compare-
    only set_mtrr_state ⇒ zero fixture writes, pat_cpu_init wrmsr
    0x277 + flush). Golden L34/L35 render LIVE from the MSRs
    (fixture cap@0xFE=0x508, defType 0xC06, full-PAT
    0x0407050600070106). TWO spec corrections pre-landing
    (spec-corrections.md): `MSR_MTRRcap` is **0xFE** per the pinned
    msr-index.h:125 (NOT architectural 0xFE0 — the anomaly boot +
    reference-bzImage probe proved the baseline read); X86_FEATURE_
    MTRR = CPUID.01H:EDX[12] (not the extended word). Cleanup
    engine honestly ABSENT per `# CONFIG_MTRR_SANITIZER is not set`
    (stub + unregistered early_params); trim pre-trim legs faithful
    (defType≠UC live-return taken), real trim out-of-model sentinel.
    - **F.16c LANDED 2026-12-20** (matrix f16c1 **pass=20 fail=0**,
    8/8 boots reached-model (flag2048 attempts=3, flag4096
    attempts=5, sanctioned pit flakes), 20/20 comparators
    DIFF-PASS;
    evidence `docs/evidence/f16c-dmi-smbios/`; design
    `docs/design/f16c-dmi-smbios.md`): FUNCTIONAL — the DMI trio
    (golden L28-30) is decoded LIVE: the rolling-32B-window scan
    of [0xF0000,0xFFFFF] (_SM3_ then legacy _SM_/_DMI_ pair),
    dmi_walk_early + the literal dmi_decode_table walker (count/
    127 stops, FW_BUG corrupted-break, dmi_len TRIM as real
    state), dmi_decode idents types 0/1/2/3 (+release/uuid/type
    legs), the type-17 count+save memdev walks (exact-count arena
    array, size decode arms), print_filtered (\x%02x — the
    cluster-doc's space-replacement sketch corrected from source)
    + dmi_format_ids; extend_brk-equivalent arena (brk-overflow
    = BUG_ON analogue); pr_fmt "DMI: " caught missing at first
    spot boot and fixed pre-landing (evidence
    dbg-trio-missing-prfmt.log); Legacy + _SM3_ arms implemented
    (no sentinel), dmi_devices legs honest ABSENT (no boot-stream
    effect; tracked debt incl. dump_stack arch-desc + sysfs
    dmi_init). Spot zero-sentinel byte-exact same-position trio;
    reg compare_boot DIFF-PASS; 8 checker runs rc=0.
