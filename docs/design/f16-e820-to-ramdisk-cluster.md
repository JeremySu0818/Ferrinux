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

### F.16b — MTRR map + PAT (cache_bp_init leg, setup.c:1050)
- MTRR: RDMSR MTRRcap (0x2FF): vcnt=8, fixed-bit presence (the
  "3 fixed"), WR mask decode → `generic.c:388` print from LIVE MSRs
  (`pr_info("MTRR map: %u entries (%u fixed + %u variable; max %u),
  built from %u variable MTRRs")` — counts computed exactly as
  generic.c:340-390 (fixed MTRRs 0x2BF/297/2A0 valid ⇒ 3; variable
  ranges with valid+enabled ⇒ 1; max 19 = cap vcnt + …). State:
  `boot_cpu_has` X86_FEATURE_MTRR; `mtrr_trim_uncached_memory`
  returns 0 on the fixture (all RAM WB-covered or trim absent —
  assert the trim NO-OP, else the second last_pfn re-derivation is
  unmodelled).
- PAT: RDMSR IA32_PAT (0x277) + X86_FEATURE_PAT gate → the
  `memtype.c:223` line: `%s` = 8 entries joined by TWO spaces with
  the trailing double-space (`"WB  WC  UC- UC  WB  WP  UC- WT  "`)
  — decode table pat_cattr_name (memtype.c ~200: UC WC UC- reserved
  WB WP WPc WT UC-). State: the CR0.CD / PAT MSR model.
- MSRs: the payload already has rdmsr/wrmsr (tsc era) — reuse the
  live-port seam; a decode NEVER echoes an un-pinned MSR guess.

### F.16c — DMI/SMBIOS walk (dmi_setup, setup.c:1011; drivers/firmware/dmi_scan.c)
- Anchor scan: SMBIOS 32-bit entry `_SM_` in [0xF0000,0xFFFFF] step
  16 (+ EBDA leg `smbios3` `_SM3_` first — fixture: SMBIOS 2.8 ⇒
  legacy `_SM_` path, dmi_scan.c:631); checksum over hdr length;
  version 2.8 ⇒ `SMBIOS %d.%d present.`; then dmi_tables_present
  walk of the table area (max_version), type 0 (BIOS: vendor
  "Arch Linux 1.17.0-2-2"?? — the DMI2 line renders
  `dmi_ids_string` = `DMI: %s %s, BIOS %s %s` = product_name,
  bios_version… pin the exact dmi_ids_string format (dmi_scan.c
  ~500): "%s %s, %s %s %s" of sys_vendor/product_name/bios_vendor/
  bios_version/bios_date — derive EXACTLY from the fixture strings
  "QEMU Standard PC (Q35 + ICH9, 2009)" + "BIOS" +
  "Arch Linux 1.17.0-2-2" + "04/01/2014"); `Memory slots populated:
  1/1` (dmi_walk type-16 arrays → device locator count vs populated
  count :838); dmi_devices/register_legs = later eras (the F.14a
  quirk consumers already assume DMI ran). `dmi_setup` also
  `dmi_scan_machine` + `dmi_present` (32-bit DMI `_32_` fallback —
  assert the SMBIOS path).
- This is the largest F.16 sub-unit (a real table walk with
  string-table decodes); its own design section at implementation.

### F.16e — SMP MP-table (get_smp_config leg; mpparse.c:527-590)
- `early_get_smp_config`: find `_MP_` floating pointer at
  0x000f66c0 (fixture — the mb33-era pins may already know it:
  CROSSCHECK); length = 16 bytes × fp length field (0x10 ⇒ the
  PRINT RANGE [0x000f66c0-0x000f66cf] — `%#010lx-%#010lx` =
  hash010llx pair); checksum of the fp; then mpc base from
  fp->mpc (validate `_MPC_` + checksum), `memblock_reserve(base,
  size)` + reserve the fp page; the PRINT happens only when the
  checksum passes; `early_reserve_e820_mpc_newer`/mp_config_table
  parse legs (mpc_oem/mpc_productid, entries — the mp_lpic
  consumers) = STATE DEBTS (record, the mp33 topology already pins
  entry facts; this leg registers fp + reserves + prints).
- Position: after last_pfn#2, before RAMDISK.

### F.16d — CPU topo + PM-nosave + paravirt block (L70-L83) —
FOLLOW-ON (after F.16a-c/e): depends on the mb33 CPU enumeration
migration; `NODE_DATA(0) allocated` (L59) belongs to the mb9-NUMA
allocation-completion unit (real memblock alloc accounting for
NODE_DATA), NOT to this era. Deferred with the gap kept recorded.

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
apic-driver-not-native (mb33 fact drift). NO `nx=` sentinel: the
pinned 7.3.9 tree has NO nx cmdline parameter (no
`nx_priority`/`setup_nx` anywhere — grep-pinned; the legs are
CPUID-only). The NX-ABSENT arm is NOT a sentinel: C continues with
the pte-mask CLEAR + the KERN_NOTICE line, so the model renders
the notice line and continues (a fixture-shape drift gate asserts
the golden-family NX-SET fact separately, loud on drift — the
drift gate protects the golden capture, the line model protects
C semantics).

Gates: live cpuid NX bit == golden-family fact (EDX 0x80000001
leaf, bit 20 set on qemu64/qemu host family — assert, drift loud);
F16A static endstate after the legs.

## Verification plan (per sub-unit)
- MSR/anchor fixture facts asserted LIVE every boot (fail-loud
  sentinel family `f16`), prints byte-exact in new window pairs
  (`windows/`), the two COVERED anchor brackets keep their existing
  matrix checks, cluster window checks added, matrix per payload
  change.
