# F.16 (era family) — the e820→RAMDISK golden cluster (L27-L38)

Gap-derivation (2026-12-20, post-F.15b): a line-set diff of
`tests/golden/reference-m4096-boot.log` vs the F.15b spot boot shows
the FIRST remaining stream-order gap between the e820 block and the
RAMDISK line:

```
NX (Execute Disable) protection: active        setup.c:863  (x86_report_nx :994)
APIC: Static calls initialized                 apic/init.c:88 (apic_setup_apic_calls setup.c:996)
DMI: SMBIOS 2.8 present.                       dmi_scan.c:631 (dmi_setup setup.c:1011)
DMI: QEMU Standard PC (Q35 + ICH9, 2009), BIOS Arch Linux 1.17.0-2-2 04/01/2014
DMI: Memory slots populated: 1/1               dmi_scan.c:838
tsc: Fast TSC calibration using PIT            (COVERED — mb6-era)
tsc: Detected 3686.233 MHz processor           (COVERED — freq jitter tolerated)
last_pfn = 0x180000 max_arch_pfn = 0x400000000 (COVERED — mb9)
MTRR map: 4 entries (3 fixed + 1 variable; max 19), built from 8 variable MTRRs   generic.c:388
x86/PAT: Configuration [0-7]: WB  WC  UC- UC  WB  WP  UC- WT   pat/memtype.c:223
last_pfn = 0x7ffdf max_arch_pfn = 0x400000000  (COVERED)
found SMP MP-table at [mem 0x000f66c0-0x000f66cf]  mpparse.c:580
RAMDISK: ...                                   (COVERED — the bracket end)
```

The pinned call order (setup.c:975-1055): `e820__memory_setup` →
`x86_configure_nx` → `parse_early_param` → `x86_report_nx` →
`apic_setup_apic_calls` → `acpi_mps_check` (silent on the fixture —
see F.16e) → `reserve_ibft_region` (no iBFT) → `dmi_setup` →
`init_hypervisor_platform` (native: silent) → `tsc_early_init` →
`probe_roms` (silent) → `max_pfn = e820__end_of_ram_pfn()` →
`cache_bp_init` (MTRR map print) → `mtrr_trim_uncached_memory`
(no trim on the fixture = silent) → … → `last_pfn` print #2
(the e820 report leg, mb9-covered) → … → `x86_init.mpparse.
get_smp_config` (MP-table print + memblock reserve) →
`reserve_initrd` (RAMDISK, mb5c) → `acpi_boot_table_init` (F.15a).

## Sub-units (stream order; all legs between the two COVERED
anchors e820-end and RAMDISK — our insertion bracket already hosts
the tsc + last_pfn prints, so each leg lands at its precise golden
slot):

### F.16a — NX + APIC static calls (setup.c:994/996)
- `x86_report_nx` (setup.c:856-870): `x86_configure_nx` (cpu/common.c
  ~260: no NX ⇒ clear X86_FEATURE_NX + pr_info pair) then
  MSR_EFER (0xC0000080) bit 11 NXE → the three-arm print:
  active (KERN_INFO, the fixture) / "enabled by BIOS" mismatch /
  "disabled by BIOS" mismatch (KERN_NOTICE pair, setup.c:859/866).
  State: `__supported_pte_mask` NX bit + cpu capability — the
  page-table era consumers.
- `apic_setup_apic_calls` (apic/init.c:60-89): `apic->native_eoi =
  apic->eoi` + the 15 update_static_calls + `pr_info "Static calls
  initialized"` (pr_fmt "APIC: "). Model: the LIVE default apic
  driver object (F.7a) — capture the 15 static-call slots as state
  (identity tags, same precedent as the F.12a socket slots) + the
  print. `apic_install_driver` (init.c:92) = the later
  apic-switch consumer (mb33-era) — recorded debt.
- `acpi_mps_check` (setup.c:998; boot.c:~1740): fixture
  `no MPS table` … — wait, F.16e adds the MP-table at 0xf66c0, so
  `acpi_mps_check` DOES find it (it calls `early_get_smp_config`
  state). C: MPS < 1.4 ⇒ disable; fixture rev 1.4 ⇒ silent
  pass-through — pin rev + checksum from the SAME floating-pointer
  object F.16e reads; assert rev >= 1.4 (else the "disabling
  MPS" arms are unmodelled = sentinel).
- Cmdline: `nx=` / `noapic` etc. — first-consumer refusals as F.15b.

### F.16b — MTRR map + PAT (`cache_bp_init()` setup.c:1050 = mtrr_bp_init + pat_bp_init, cacheinfo.c:751-754) — FULLY PINNED
- Position: AFTER last_pfn#1 (`max_pfn = e820__end_of_ram_pfn()`
  :1047 — e820.c:860-895 prints) and BEFORE last_pfn#2
  (`max_low_pfn = e820__end_of_low_ram_pfn()` :1070);
  `if (mtrr_trim_uncached_memory(max_pfn))` :1051-1052 would
  RE-DERIVE (extra last_pfn#1 print) — assert trim NO-OP on the
  fixture (golden has no third last_pfn), loud otherwise.
- MTRR print (generic.c:388-391): `"MTRR map: %u entries (%u
  fixed + %u variable; max %u), built from %u variable MTRRs"` =
  (cache_map_n, cache_map_fixed, cache_map_n − cache_map_fixed,
  get_cache_map_size() = cache_map_fixed + 2·num_var_ranges +
  (tom2≠0), num_var_ranges + (tom2≠0)) — fixture "4 entries (3
  fixed + 1 variable; max 19), built from 8 variable MTRRs" ⇒
  fixed=3, var=1, cap vcnt=8, tom2=0 ✓ arithmetic verified.
- State decode (`mtrr_bp_init` mtrr.c:546, generic path gated
  boot_cpu_has X86_FEATURE_MTRR = **CPUID.01H EDX bit 12**
  (cpufeatures.h:32 — NOT the extended word, see
  docs/evidence/f16b-mtrr-pat/spec-corrections.md §2):
  LIVE cpuid leg, reuse the F.16a chain): RDMSR **0xFE**
  (MTRRcap — the PINNED msr-index.h:125 value, NOT the
  architectural 0xFE0; correction evidence
  docs/evidence/f16b-mtrr-pat/spec-corrections.md §1:
  vcnt = cap & 0xff ⇒ 8; fixed-range presence bit 8;
  WC bit — per generic_get_mtrr_state); RDMSR **0x2FF**
  (MTRRdefType: enabled bit 11, FIXED_ENABLED bit 10, type
  bits 7:0); fixed MSRs (generic.c:32-34, get_fixed_ranges
  :584-597): 0x250 → 8 bytes (64K each, base 0), 0x258/0x259 → 16
  bytes (16K each, base 0x80000), 0x268..0x26F → 64 bytes (4K
  each, base 0xC0000) = 88 ranges; variable pairs
  0x200+2i/0x201+2i for i < vcnt (valid+enabled+size decode per
  get_var_mtrr_state).
- Map build (mtrr_build_map :350-391, translate literally): FIXED
  block only when FIXED_ENABLED: preset type = frs[0]; loop
  i=1..87 with size ladder 0x10000, `size >>= 2` at i==8 and
  i==24; emit add_map_entry on type change + final entry ⇒ the
  coalesced cache_map_fixed count (fixture 3). Then variable
  entries appended (fixture 1) ⇒ cache_map_n 4. NO cache_map
  consumer in the payload yet (the pat/memtype consumers arrive
  with page-table eras) — build the REAL map (entries vector),
  print from it, record the map as STATE (the WB-coverage
  trim-check + later consumers re-earn), never just the counts.
- PAT (pat_bp_init → the :223 print): `x86/PAT: Configuration
  [0-7]: %s` with the 8-slot name string "WB  WC  UC- UC  WB  WP
  UC- WT  " (TWO spaces between names, trailing double space —
  golden exact); decode IA32_CR_PAT **MSR 0x277** (fixture: the
  0x00070106 default family) + X86_FEATURE_PAT gate (CPUID 1
  EDX[16]) per pat_bsp_init; names per the pat_cattr table
  (memtype.c ~200).
- MSRs via the existing rdmsr_leg seam; a decode NEVER echoes an
  un-pinned MSR guess; fixture-shape drift gates (cnts/base)
  loud, golden-family facts asserted.

### F.16c — DMI/SMBIOS walk (dmi_setup, setup.c:1011; drivers/firmware/dmi_scan.c) — LANDED (see `docs/design/f16c-dmi-smbios.md`; sketch corrected from the pinned tree during implementation)
- Scan (`dmi_scan_machine` :677-766 — sketch had :720-762): remap
  [0xF0000, 0xFFFFF] (`SMBIOS_ENTRY_POINT_SCAN_START` :16-18),
  16-byte stride with a ROLLING 32-BYTE WINDOW: the current 16
  bytes load at q, the anchor tests run at buf[0] (the PREVIOUS
  offset — `_DMI_` must sit exactly +16 behind `_SM_`); `_SM3_`
  path first (buf[6] ∈ [24,32] + checksum), then legacy `_SM_`
  (buf[5] ∈ [30,32] + dmi_checksum). Fixture SMBIOS 2.8 ⇒ legacy
  `_SM_` path (dmi_present, :585-643): dmi_ver = smbios_ver (BE16
  buf+6, +weird-version fixups) or `(d[14]&0xF0)<<4|(d[14]&0x0F)`
  then `<<=8`; dmi_num = LE16 d+12; dmi_len = LE16 d+6; dmi_base
  = LE32 d+8 (d = the `_DMI_` anchor at buf+16).
- Line 1: on `dmi_walk_early(dmi_decode)` OK ⇒ `pr_info("SMBIOS
  %d.%d present.\n", dmi_ver>>16, (dmi_ver>>8)&0xFF)` ⇒ golden
  `DMI: SMBIOS 2.8 present.` (pr_fmt `DMI: ` — part of EVERY
  message body in the file, incl. the FW_BUG arms); the `Legacy
  DMI` arm is FULLY IMPLEMENTED (faithful render, no drift
  sentinel needed — the fixture takes the SMBIOS arm live).
- Line 2: `dmi_format_ids` (:554-583 — sketch had ~:500):
  SYS_VENDOR + " " + PRODUCT_NAME [+ "/" + BOARD_NAME when
  pointer-non-NULL (an EMPTY string stores dmi_empty_string and
  still prints `"/"` — the golden's absence is the fixture's
  shape)] + ", BIOS " + BIOS_VERSION + " " + BIOS_DATE, each
  print_filtered (isprint keeps; non-printable → `\x%02x` — the
  sketch's "space, collapse" was WRONG) ⇒ golden `QEMU Standard
  PC (Q35 + ICH9, 2009), BIOS Arch Linux 1.17.0-2-2 04/01/2014`
  — decode LIVE from the type-0/type-1 structures + string
  tables (dmi_decode populates dmi_ident slots), never echo
  golden literals.
- Line 3: `dmi_setup` → `dmi_memdev_walk()` (:430-486 — sketch
  had :767-838; NO type-16 leg: nr = count of type-17 entries of
  ANY length; the save leg requires length ≥ 0x13, size decode
  0/0xFFFF/0x8000-KB/0x7fff-ext@0x1C, populated = bytes≠0) ⇒
  golden `1/1`.
- The WALK is the functional core: dmi_walk_early over [dmi_base,
  +dmi_len) — dmi_decode_table (literal translate): count-stop
  (dmi_num, 32-bit EP) vs type-127-stop (only without a count),
  length<4 FW_BUG break, double-NUL string-set skip bounded by
  `dmi_len-1`, the dmi_len TRIM (a real state transition — the
  memdev walks see walk #1's trimmed length); dmi_decode fills
  the dmi_ident slots for types 0/1/2/3 (type-17 is consumed by
  the MEMDEV walks, NOT dmi_decode — sketch error); the
  dmi_devices legs (SYSTEM_SLOT 9/ONBOARD 10/OEMSTRINGS 11/
  IPMI 38/ONBOARD_DEV_EXT 41) build dmi_find_device state:
  honest ABSENT (no boot-stream effect this era), recorded debt.
- dmi_available gate + `!dmi_available ⇒ return` (no lines) =
  fixture-shape sentinel `f16 dmi-absent` (renders C's `DMI: not
  present or invalid.` first). `dump_stack_set_arch_desc`/dmi-ids
  consumers + sysfs dmi_init + add_device_randomness = later
  eras (recorded; state retained). Landed 2026-12-20: matrix
  f16c1, design `docs/design/f16c-dmi-smbios.md`.

### F.16e — SMP MP-table (`mpparse_find_mptable`, mpparse.c:556-636; called setup.c:1076) — FULLY PINNED
- `smp_scan_config(base, len)` (mpparse.c:556-597): 16-byte stride
  scan; MATCH = u32-LE load == `SMP_MAGIC_IDENT`
  (mpspec_def.h:15 = 0x5F504D5F, i.e. bytes `_MP_`) &&
  `mpf->length == 1` && 16-byte checksum == 0 &&
  `mpf->specification ∈ {1,4}`. On match: `smp_found_config = 1`,
  `mpf_base = base`, `mpf_found = true`, PRINT `found SMP MP-table
  at [mem %#010lx-%#010lx]` (base, base + sizeof(*mpf) − 1 =
  base+15 — the PRINT RANGE for the fixture anchor 0x000f66c0 is
  exactly the golden's `[mem 0x000f66c0-0x000f66cf]`),
  `memblock_reserve(base, 16)`, and if `mpf->physptr`:
  `smp_reserve_memory` = `memblock_reserve(physptr,
  get_mpc_size(physptr))` where get_mpc_size = the `mpc->length`
  u16 read at physptr (mparse.c:412-421; NO cap).
- Scan sequence (`mpparse_find_mptable` :599-636): (0x0, 0x400) ||
  (639·0x400 = 0x9FC00, 0x400) || (0xF0000, 0x10000) — first hit
  short-circuits (fixture hits the THIRD range @0xf66c0); else EBDA
  via u16@0x40E << 4, scan (addr, 0x400) — no short-circuit.
- The earlier sketch's "16 × fp length" was WRONG (fp->length is
  the constant 1; the fp is a fixed 16-byte struct) — corrected
  here from source.
- Payload: the reservations land in the REAL memblock list (the
  F.15a-era infrastructure); 0xf66c0..cf lies inside the e820
  DEVICE-reserved ROM range (not System RAM) so the meminfo/Memory:
  accounting is unaffected — VERIFY check_meminfo rc=0 after the
  insert (the mb8 reserve_bios_regions overlap is idempotent under
  our memblock reserve semantics — re-verify, don't assume).
  `smp_found_config = 1` recorded as a STATE fact for the
  downstream mpparse/topology era (nothing in the F.15b windows
  consumes it — verified: F.15b booted byte-exact with the leg
  absent, so no false dependency).
- No-match path: C prints NOTHING (the legacy "disabling MPS"
  legs are config-gated OFF here) and continues — model: silent
  no-op + a fixture-shape drift gate (no anchor found ⇒ loud,
  golden family all have it). Position: between our last_pfn#2 and
  RAMDISK prints (setup.c:1076 between the max_pfn block and
  reserve_initrd).

### F.16d — CPU topo + PM-nosave + paravirt block (L70-L83) —
SPLIT by dependencies (decision 2026-12-20):
- **F.16d-1** = `e820__register_nosave_regions(max_pfn)` +
  `e820__setup_pci_gap()` (setup.c:1257/:1261) — inputs (live
  trimmed kernel table + max_pfn) already landed; implementing now.
  Design `docs/design/f16d1-nosave-pci-gap.md`; the `[gap …]` line
  is PER-GEOMETRY (m256 `0x10000000-0xafffffff`, m512
  `0x20000000-0xafffffff`, m2048/m4096
  `0xc0000000-0xfed1bfff`) — host-model ALL MATCH pre-code.
- **F.16d-2** = paravirt, TWO positions: `init_hypervisor_platform()`
  (setup.c:1019, hypervisor.c:98-112 `init_hypervisor_platform` +
  `detect_hypervisor_vendor` :64-85 — fixture-compiled table =
  vmware + ms_hyperv + kvm (CONFIG_KVM_GUEST=y in the reference
  build; XEN/HYPERV/JAILHOUSE/ACRN/BHYVE not set); cpuid
  0x40000000 sig probe + `nopv` early_param (:55-60, the fixture
  table entries all ignore_nopv=false); fixture: TCG exposes NO sig
  ⇒ silent; a sig ⇒ C prints `Hypervisor detected: %s` then guest
  platform eras (init_platform/guest_late_init/pv_info.name/paravirt
  patching) — unimplemented ⇒ faithful line + fail-loud) and
  `x86_init.oem.banner()` (setup.c:1269, x86_init.c:94
  `default_banner` = paravirt.c:42-46 printk KERN_INFO `Booting
  paravirtualized kernel on %s`, pv_info.name = `bare hardware`
  paravirt.c:93-94; lands right after the F.16d-1 gap line).
- **F.16d-3** = CPU topo block — `topology_init_possible_cpus()`
  (arch/x86/kernel/cpu/topology.c:454-530, pr_fmt `CPU topo: `,
  called setup.c:1247, i.e. BETWEEN the f15b ACPI cluster and the
  F.16d-1 nosave lines — golden L69-76 m4096). Consumes the
  topology state (`topo_info.nr_assigned/nr_disabled_cpus`, the
  four `apic_maps[domain]` bitmaps from MADT enumeration +
  topology_detect, `firstid`); prints packages/nodes/nodes-per-
  pkg/dies/dies-per-pkg/threads-per-core/cores-per-pkg/threads-
  per-pkg/Allowing; state effects `__max_logical_packages`,
  `__num_nodes_per_package`, `__max_dies_per_package`,
  `__max_threads_per_core`, `__num_cores/threads_per_package`,
  `set_nr_cpu_ids(allowed)` + init_cpu_present/possible (cpu-
  present/possible masks = the smpboot era's inputs — the mb33
  CPU-enumeration dependency). Design at its cycle.
`NODE_DATA(0) allocated` (L59) belongs to the mb9-NUMA
allocation-completion unit (real memblock alloc accounting for
NODE_DATA), NOT to this era. Gaps kept recorded until each lands.

## F.16a implementation spec (pinned, ready)

Payload insertion: `mb5c_memory_accounting`, immediately BEFORE the
`f6b_tsc_early_era(zp)` call (the site comment there already records
"tsc_early_init … after dmi_setup"; C order :994 report_nx → :996
apic_setup_apic_calls → :998 acpi_mps_check → :1011 dmi_setup →
:1020 tsc_early_init).

Legs (new fn `f16a_bsp_features_and_apic_calls()`):
1. **NX** — `x86_configure_nx` (setup.c:848-854): LIVE
   `cpuid_leaf(0x8000_0001)` ONLY when max-extended (leaf 0 EAX)
   >= 0x8000_0001 (the identify_cpu precheck); NX = EDX bit 20.
   State: F16A_SUPPORTED_PTE_MASK = PTE_PRESENT|PTE_DIRTY|… mirror
   of the C static init (`__supported_pte_mask` init
   init_64.c: PTE_PFN_MASK|PTE_USER…|PTE_NX — derive the init
   value + the NX-bit leg at implementation from the pinned tree;
   RECORDED DEBT: no page-table consumer exists yet at this
   position — the page-table era re-earns from this static).
2. **report** — `x86_report_nx` (setup.c:856-870): CONFIG_X86_64
   arm ⇒ feature present ⇒ KERN_INFO `NX (Execute Disable)
   protection: active`; feature ABSENT ⇒ KERN_NOTICE `Notice: NX
   (Execute Disable) protection missing in CPU!` — BOTH arms
   modeled (the third non-PAE arm is `#else` on x86_64 = compile-
   dead, comment). Fixture: cpuid-backed `active` (gate asserts the
   live bit — a platform WITHOUT NX takes the loud C line, not a
   silently skipped leg).
3. **APIC static calls** — `apic_setup_apic_calls`
   (apic/init.c:60-89): `apic->native_eoi = apic->eoi` then the 15
   `update_static_calls` then `pr_info "Static calls
   initialized"` (pr_fmt APIC: ). Model: the LIVE default flat
   driver — the payload's APIC implementation IS the native MSR
   driver (mb33/LAPIC base 0xFEE00000, verified live since F.7a);
   record the 15 slots as identity tags (F.12a socket-slot
   precedent: the tags document the wiring, the CALLS remain the
   direct mb33 implementations until an APIC-driver-object era
   takes them; RECORDED as honest partial-model, not claimed
   static-call machinery). The native_eoi leg: assert the model
   eoi identity == the eoi implementation used by mb33 endstate
   gates.
4. **acpi_mps_check** (boot.c:1739-1757): BOTH arms are
   preprocessor-gated `#if defined(CONFIG_X86_LOCAL_APIC) &&
   !defined(CONFIG_X86_MPPARSE)` — the reference config BUILDS
   MPPARSE (the golden's own MP-table print proves it) ⇒
   function = `return 0` silent. Modeled as the documented
   no-op-leg with a config-justification comment (no sentinel:
   the C leg has NO observable effect on this config family).

Sentinels (`FERRINUX-PANIC-MODEL: f16 <what> out of model`):
`calls-after-native` + `native-base` (BOTH in
`f7a_setup_local_apic`, the LAPIC bring-up era — an initial
in-era `f7a_lapic_base()` gate was WRONG: at the :996 position
the F.7a latch has not run and C's leg touches no hardware;
corrected per docs/design/f16a-nx-apic-static-calls.md),
`nx-absent` (after the faithful KERN_NOTICE arm renders) and
`endstate`. NO `nx=` sentinel: the
pinned 7.3.9 tree has NO nx cmdline parameter (no
`nx_priority`/`setup_nx` anywhere — grep-pinned; the legs are
CPUID-only). The NX-ABSENT arm is NOT a sentinel at the print: C
continues with the pte-mask CLEAR + the KERN_NOTICE line, so the
model renders the notice line and continues (a fixture-shape drift
gate asserts the golden-family NX-SET fact separately, loud on
drift — the drift gate protects the golden capture, the line model
protects C semantics).

Gates: live cpuid NX bit == golden-family fact (EDX 0x80000001
leaf, bit 20 set on qemu64/qemu host family — assert, drift loud);
F16A static endstate after the legs.

## Verification plan (per sub-unit)
- MSR/anchor fixture facts asserted LIVE every boot (fail-loud
  sentinel family `f16`), prints byte-exact in new window pairs
  (`windows/`), the two COVERED anchor brackets keep their existing
  matrix checks, cluster window checks added, matrix per payload
  change.
