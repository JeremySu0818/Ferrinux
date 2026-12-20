# F.16d-3 — CPU topology: `topology_init_possible_cpus()` (setup.c:1247)

Status: DESIGN (source-pinned 2026-12-20, all citations line-verified
against the pinned reference tree `/home/jeremy/ferrinux-ref/linux`
at d88db0afb).

## Position and golden target

`topology_init_possible_cpus()` is called at `arch/x86/kernel/setup.c:1247`,
between `acpi_boot_init()` (:1241, landed as F.15b) +
`init_apic_mappings()` (:1245, silent state in our model) and
`e820__register_nosave_regions()` (:1257, landed as F.16d-1). The
golden boot streams contain its 9-line output (`pr_fmt "CPU topo: "`,
topology.c:24) at m4096 L69-L77 / defconfig L67-L75, directly between
the `ACPI: HPET id:` line and the first `PM: hibernation: Registered
nosave` line:

```
CPU topo: Max. logical packages:   1
CPU topo: Max. logical nodes:      1
CPU topo: Num. nodes per package:  1
CPU topo: Max. logical dies:       1
CPU topo: Max. dies per package:   1
CPU topo: Max. threads per core:   1
CPU topo: Num. cores per package:     4
CPU topo: Num. threads per package:   4
CPU topo: Allowing 4 present CPUs plus 0 hotplug CPUs
```

Print widths (topology.c:494-524, literal): `"%3u"` after each label;
the labels carry the alignment spaces INSIDE the format string:
`"Max. logical packages: %3u\n"`, `"Max. logical nodes:    %3u\n"`,
`"Num. nodes per package:%3u\n"`, `"Max. logical dies:     %3u\n"`,
`"Max. dies per package: %3u\n"`, `"Max. threads per core: %3u\n"`,
`"Num. cores per package:   %3u\n"`, `"Num. threads per package: %3u\n"`,
`"Allowing %u present CPUs plus %u hotplug CPUs\n"` (no width).
Conditional: `"Rejected CPUs %u\n"` iff `topo_info.nr_rejected_cpus`.

## Inputs (three upstream producers, all LIVE by this point)

### 1. Early CPUID detect → `x86_topo_system.dom_shifts`

C chain: `early_identify_cpu` → `cpu_init_topology`
(topology_common.c:239-268: `parse_topology(&tscan, true)` then
`memcpy(x86_topo_system.dom_shifts, tscan.dom_shifts, ...)` + dom_size).

`parse_topology` (topology_common.c:122-186):
- `fake_topology(tscan)` preset: SMT shift 0/ncpus 1, CORE shift 0/ncpus 1
  (`topology_set_dom` propagates the CORE values to ALL higher domains,
  topology_common.c:25-33); returns `cpuid_level < 1` → early return.
  Fixture: cpuid_level ≥ 1 (gate live, else sentinel `f16d3-nocpuid`).
- CPUID.1:EBX preset (initial_apicid bits 31:24, `ebx1_nproc_shift =
  get_count_order(nproc)`) — state; `ebx1_nproc_shift` is consumed only
  by `parse_legacy` (not the AMD arm).
- `!IS_ENABLED(CONFIG_SMP)` early return — fixture CONFIG_SMP=y.
- Vendor dispatch (:167-180): AMD/HYGON → `cpu_parse_topology_amd`;
  CENTAUR/ZHAOXIN → `parse_legacy`; INTEL → `cpu_parse_topology_ext`
  then `parse_legacy`. Payload: live CPUID.0 vendor string in the
  **EBX:EDX:ECX** order (NOT the EBX:ECX:EDX hypervisor order of the
  f16d2 sig reads); AMD (qemu64 "AuthenticAMD") = model path; any
  other vendor = sentinel `f16d3-vendor` (Intel/Centaur parse families
  unmodeled).

`cpu_parse_topology_amd` (topology_amd.c:209-218):
`amd_nodes_per_pkg = 1`; `topoext_fixup` (:162-182, no-op unless family
0x15 model 0x10-0x6f — stateless gate, fixture skips);
`parse_topology_amd` (:178-207):
1. `X86_FEATURE_AMD_HTR_CORES` arm (:179-182) — live gate
   (CPUID 0x80000026 EBX hw_cpu_type family) → sentinel `f16d3-htr`.
2. `cpu_parse_topology_ext` (topology_ext.c:135-144): tries leaf 0x1F if
   `cpuid_level >= 0x1f`, leaf 0x80000026 if `extended_cpuid_level >=
   0x80000026`, leaf 0xB if `cpuid_level >= 0xb`; each via
   `parse_topology_leaf` (:107-132) = subleaf walk `topo_subleaf`
   (:46+) with type→domain mapping + the shift-0-fixup pr_warn(FW_BUG).
   LIVE CORRECTION (first spot boot, sentinel `f16d3-xtopo` detail
   `0xb`): qemu64 DOES expose a parseable leaf 0xB — THE FIXTURE ARM.
   Implemented literally: `f16d3_topo_subleaf` (maxtype 3,
   topo_domain_map_0b_1f, the unknown-type pr_err_once + APIC-ID
   mismatch pr_warn_once legs) + `f16d3_parse_topology_leaf` (32-subleaf
   cap, subleaf-0-give-up, the shift-0 "Fixing it up" pr_warn_once leg,
   set_cpu_cap(X86_FEATURE_XTOPOLOGY) as retained state). 0x1F and
   0x80000026 stay LIVE PROBE legs (`f16d3_subleaf0_parses`): the same
   first spot boot PROVED neither is parseable here (the sentinel
   reported the FIRST accepted leg as 0xb), so their parsers are
   implemented only if a future fixture makes one parseable — fail
   loud (`f16d3-xtopo`) with the leaf as evidence until then.
3. `parse_8000_0008` (topology_amd.c:14-46) — the FALLBACK arm, run
   only when the ext leg produced nothing (C's `!ext && !parse_8000_0008`
   short-circuit at :197-206). `extended_cpuid_level <
   0x80000008` ⇒ return false (else after step 4/5 gates nothing sets
   shifts ⇒ C prints with all-zero shifts — sentinel `f16d3-noleaf8`
   if reached); else `cpuid(0x80000008).ECX`: `sft =
   ecx.apicid_coreid_len` (bits 15:12); `if (!sft) sft =
   get_count_order(ecx.cpu_nthreads + 1)` (bits 7:0);
   `topology_update_dom(SMT, 0, 1)`; `topology_set_dom(CORE, sft,
   cpu_nthreads + 1)` (propagates sft to MODULE/TILE/DIE/DIEGRP/PKG).
   On THIS fixture both arms compute the identical shifts {SMT:0,
   CORE:2, rest 2} (host model `derive-cpu-topo.py` proved both legs
   reproduce the golden 9 lines) — but the reference kernel's shift
   SOURCE is the 0xB walk, so that is what the payload runs live.
4. `parse_8000_001e` (topology_amd.c:526-608): gate
   `boot_cpu_has(X86_FEATURE_TOPOEXT)` = CPUID 0x80000001:ECX bit 22
   live; set ⇒ sentinel `f16d3-topoext` (leaf decode + family≥0x17 SMT
   update + store_node unmodeled). Clear ⇒ C silent false. Checked
   only once a shift source populated the domains (C's short-circuit,
   the `have_shifts` gate).
5. `parse_fam10h_node_id` (topology_amd.c:610-633): gate
   `X86_FEATURE_NODEID_MSR` = CPUID 0x80000001:ECX bit 19 live; set ⇒
   sentinel `f16d3-nodeid` (MSR_FAM10H_NODE_ID store_node unmodeled);
   clear ⇒ silent.

Domain enum has SEVEN levels (asm/topology.h:106-115):
SMT, CORE, MODULE, TILE, DIE, DIEGRP, PKG — the propagate loop and
`topo_apicid` mask chain (`apicid & (UINT_MAX << dom_shifts[dom-1])`,
SMT = identity, topology.c:88-94) run over all 7.

### 2. Boot CPU APIC registration (silent, pre-ACPI)

`register_lapic_address` → `apic_set_fixmap(read_apic=true)`
(apic.c:2087-2095) → `apic_read_boot_cpu_id(false)` (apic.c:1675-1691):
`boot_cpu_physical_apicid = read_apic_id()` =
`GET_APIC_ID(rd32(lapic_base + APIC_ID 0x20))` =
`(val >> 24) & 0xff`. CORRECTION (second spot boot, sentinel
`irq substrate lapic-base-unlatched`): the base is NOT the F.7a
`F7A_LAPIC_BASE` latch — that latch belongs to `apic_bsp_setup`, which
in the golden stream runs far AFTER the CPU-topo block. C reads this
on the base `early_setup_apic_mappings()` decoded EARLY (`apic_bsp_addr`
= MADT local APIC address, native_machine_early_init_lapic, BEFORE
topology_init_possible_cpus). The payload models exactly that: a
shared `apic_bsp_addr()` decode (MADT header+36, identical
out-of-model guards) consumed by BOTH this era and F.7a (F.7a still
latches `F7A_LAPIC_BASE` for the live-dispatch consumers) — then
`topology_register_boot_apic` (topology.c:310-317):
`boot_cpu_apic_id = id; topo_register_apic(id, CPU_ACPIID_INVALID,
true)`. This happens in the EARLY phase (setup.c early_acpi_boot_init
:1198 lapic-address stage — silent in the F.15b model), i.e. BEFORE
the ACPI LAPIC walk, matching `check_for_real_bsp`'s comment.
`check_x2apic` (setup.c:1065; apic.c:1872-1885: x2apic-enabled ⇒
MSR-path boot-id read; fixture boots xAPIC so the x2apic leg is false;
live `x2apic_enabled()` = APIC_BASE MSR bit 10 — if set on a future
fixture: sentinel `f16d3-x2apic`).

### 3. ACPI LAPIC registration walk (from `topology_init_possible_cpus`'s viewpoint, prior)

C: `acpi_boot_init` (:1241) → `acpi_parse_madt_lapic_entries` → per
type-0 entry `acpi_parse_lapic` (boot.c:257-292): BAD_MADT_ENTRY ⇒
-EINVAL; `acpi_table_print_madt_entry` (debug-only, silent);
id == 0xff ⇒ skip; `!acpi_is_processor_usable(flags)` ⇒ skip (the
online-capable leg: FADT rev ≥ 6.3 gate — boot.c:153-158 + the QEMU
`!X86_HYPER_NATIVE` leg; the F.15b census already requires ENABLED
flags so usable=true); else `topology_register_apic(id,
processor_id, flags & ACPI_MADT_ENABLED)` — in 7.3.9 GENERIC_PROCESSOR_
INFO IS GONE: boot.c calls `topology_register_apic` directly.
X2APIC (type 9/10) and SAPIC entries: the F.15b census already refuses
them (`sapic` sentinel; types 9/10 refusal) — the F.16d-3 walk reuses
the same MADT (`acpi_find_table(&root, b"APIC")`, established
re-derivation pattern at 1041/11616/13180/17946) and refuses equally.

`topology_register_apic` (topology.c:253-277):
- `apic_id >= MAX_LOCAL_APIC` ⇒ `pr_err_once("APIC ID %x exceeds kernel
  limit of: %x\n")` + nr_rejected++ (fixture never; MAX_LOCAL_APIC
  modeled 255 xAPIC — sentinel-free leg, the pr_err_once IS modeled).
- `check_for_real_bsp` (topology.c:126-201): first enumerated id !=
  boot id ⇒ `pr_warn("Boot CPU APIC ID not the first enumerated APIC
  ID: %x != %x\n")` + APICBASE-MSR BSP-bit leg (rdmsr 0x1B bit 8 live,
  `has_apic_base = x86_family >= 6` true on qemu64): is_bsp ⇒
  real_bsp = boot id + fwbug pr_warn(FW_BUG "APIC enumeration order
  not specification compliant"); else crash-kernel path
  (`pr_warn("Crash kernel detected. Disabling real BSP...")` + REJECT
  (return true → nr_rejected++); boot-id-first (fixture) ⇒ MSR BSP bit
  ⇒ `real_bsp_apicid = id`, accept silent. All arms are LIVE-dispatched
  (rdmsr + read APIC ID); the crash-kernel reject is implemented state,
  its prints faithful.
- CPU-limit: `apic_id != boot_cpu_apic_id && nr_assigned_cpus >=
  nr_cpu_ids` ⇒ `pr_warn_once("CPU limit of %d reached...")` +
  reject. Fixture never.
- `topo_register_apic` (topology.c:217-246): present ⇒ set_bit in
  `phys_cpu_present_map`; boot id ⇒ cpu=0 else `topo_get_cpunr`
  (:107-115 via `topo_lookup_cpuid` :95-105: scan
  `cpuid_to_apicid[0..nr_assigned]`, else `nr_assigned_cpus++`);
  `cpuid_to_apicid[cpu] = apic_id` + topo_set_cpuids (state arrays
  sized nr_cpu_ids=64). CRITICAL INIT STATE (topology.c:50-69):
  `cpuid_to_apicid[]` all BAD_APICID and
  **`topo_info.nr_assigned_cpus` is initialized to 1** ("CPU #0 is
  reserved for the boot CPU" — the boot branch of topo_register_apic
  consumes the reserved slot 0 WITHOUT incrementing; that is its
  reason to exist; boot/real_bsp ids start BAD_APICID). NOT-present ⇒
  `nr_disabled_cpus++`. Then for every domain
  `set_bit(topo_apicid(apic_id, dom), apic_maps[dom])`.

## The unit body (topology.c:454-558, literal)

```
assigned = nr_assigned_cpus; disabled = nr_disabled_cpus; total = assigned + disabled
if (boot_cpu_apic_id == BAD_APICID) topology_register_boot_apic(0)   // fake; fixture never
if (!restrict_to_up()) { WARN_ON_ONCE(assigned > nr_cpu_ids) → clamp + disabled +=; allowed = min(total, nr_cpu_ids) }
if (total > allowed) pr_warn("%u possible CPUs exceed the limit of %u\n")
assigned = min(allowed, assigned)
disabled = allowed - assigned
nr_assigned_cpus = assigned; nr_disabled_cpus = disabled
total_cpus = allowed; set_nr_cpu_ids(allowed)
cnta = domain_weight(PKG);  __max_logical_packages = cnta
pr_info("Max. logical packages: %3u\n", cnta)
cntb = num_phys_nodes();  __num_nodes_per_package = DIV_ROUND_UP(cntb, cnta)
pr_info("Max. logical nodes:    %3u\n", cntb)
pr_info("Num. nodes per package:%3u\n", __num_nodes_per_package)
cntb = domain_weight(DIE);  __max_dies_per_package = 1 << (order(cntb) - order(cnta))
pr_info("Max. logical dies:     %3u\n", cntb)
pr_info("Max. dies per package: %3u\n", __max_dies_per_package)
cnta = domain_weight(CORE); cntb = domain_weight(SMT)
__max_threads_per_core = DIV_ROUND_UP(cntb, cnta)
pr_info("Max. threads per core: %3u\n", ...)
firstid = find_first_bit(SMT map)
__num_cores_per_package = topology_unit_count(firstid, CORE, PKG)
pr_info("Num. cores per package:   %3u\n", ...)
__num_threads_per_package = topology_unit_count(firstid, SMT, PKG)
pr_info("Num. threads per package: %3u\n", ...)
pr_info("Allowing %u present CPUs plus %u hotplug CPUs\n", assigned, disabled)
if (nr_rejected_cpus) pr_info("Rejected CPUs %u\n", ...)
init_cpu_present(cpumask_of(0)); init_cpu_possible(cpumask_of(0))
for (apicid = 0; disabled; disabled--, apicid++)   // CPU#s for non-present
    apicid = find_next_andnot_bit(SMT map, phys_cpu_present_map, MAX_LOCAL_APIC, apicid)
    if (apicid >= MAX_LOCAL_APIC) break
    cpuid_to_apicid[nr_assigned_cpus++] = apicid
for (cpu = 0; cpu < allowed; cpu++) {
    apicid = cpuid_to_apicid[cpu]; set_cpu_possible(cpu, true)
    if (apicid == BAD_APICID) continue
    cpu_mark_primary_thread(cpu, apicid)           // apicid & (threads-1) == 0 → primary mask
    set_cpu_present(cpu, test_bit(apicid, phys_cpu_present_map))
}
```

`topology_unit_count` (topology.c:338-352 + `topo_unit_count` :205-212):
lvlid = topo_apicid(apicid, at_level); bounds/membership ⇒ 0;
which==at ⇒ 1; else `bitmap_weight_from(map[which], lvlid,
lvlid + (1 << dom_shifts[at]))`.
`domain_weight(dom) = bitmap_weight(apic_maps[dom].map, MAX_LOCAL_APIC)`
(topology.c:71). `num_phys_nodes()`: fixture is single-node (no
proximity/nlsa MADT entries; F.15b already refuses exotic MADT
families) ⇒ 1, with the acpi-numa leg as recorded state debt.

`restrict_to_up()` (:434-451): xen_pv false; `apic_is_disabled` —
fixture APIC live-enabled (F.7a) ⇒ false ⇒ clamp block active with
nr_cpu_ids = CONFIG_NR_CPUS = 64 (ref build .config:414).

## Fixture derivation (golden values, all from LIVE inputs)

CPUID (TCG qemu64): vendor AuthenticAMD; leaf 0x80000008 ECX:
`apicid_coreid_len` (15:12) or fallback `get_count_order(cpu_nthreads+1)`
(7:0) ⇒ sft=2 for the 4-core topology (both legs give 2; the payload
reads whichever the live leaf carries). No TOPOEXT/XTOPOLOGY/NODEID
(gates live-probed; else sentinels).

shifts: SMT=0, CORE=MODULE=TILE=DIE=DIEGRP=PKG=2.
Boot reg: APICBASE BSP bit set, id from MMIO = 0 → boot id 0,
real_bsp = 0 (first enumerated), silent.
ACPI walk: ids 1,2,3 new cpunr 1..3 (+0 re-registration accepted).
Maps: SMT/CORE = {0,1,2,3} (weight 4 each — CORE ids = apicid since
dom_shifts[SMT]=0); MODULE/TILE/DIE/DIEGRP/PKG = {0} (weight 1,
apic & ~3 = 0). present = {0,1,2,3}; assigned 4, disabled 0, allowed 4.

⇒ packages=domain_weight(PKG)=1; nodes=num_phys_nodes()=1, nodes/pkg
= DIV_ROUND_UP(1,1)=1; dies=1, dies/pkg = 1<<(order(1)-order(1))=1;
threads/core = DIV_ROUND_UP(4,4)=1; cores/pkg = weight(CORE map ∩
[0, 0+(1<<2))) = 4; threads/pkg = weight(SMT map ∩ [0,4)) = 4;
"Allowing 4 present CPUs plus 0 hotplug CPUs". Byte-exact vs golden
L69-L77 (m4096) / L67-L75 (defconfig).

## State retained (downstream-consumer obligations recorded in 08)

`x86_topo_system.dom_shifts/dom_size` (7 entries each), `apic_maps[7]`,
`phys_cpu_present_map`, `cpuid_to_apicid[64]`, `topo_info`
(boot_cpu_apic_id, real_bsp_apic_id, nr_assigned/disabled/rejected),
`__max_logical_packages`, `__num_nodes_per_package`,
`__max_dies_per_package`, `__max_threads_per_core`,
`__num_cores_per_package`, `__num_threads_per_package`,
`nr_cpu_ids`/`total_cpus`, cpu_possible/present masks,
`__cpu_primary_thread_mask`. Consumers: smp_init CPU online cascade,
percpu sizing ("percpu: Embedded" golden line era), NUMA cpu-to-node,
hotplug, proc/sched domains — each tracked where it lands.

## Sentinel family (fail-loud, rendered with live inputs)

`f16d3-nocpuid` (cpuid_level<1), `f16d3-vendor` (non-AMD/HYGON),
`f16d3-htr`, `f16d3-xtopo` (a parseable 0x1F/0x80000026/0xB leg — the
parser lands from evidence when a fixture takes it), `f16d3-noleaf8`
(extended level < 0x80000008), `f16d3-topoext` (TOPOEXT set),
`f16d3-nodeid` (NODEID_MSR set), `f16d3-x2apic` (x2apic-enabled boot).
Faithful prints modeled inline (not sentineled): MAX_LOCAL_APIC
pr_err_once, CPU-limit pr_warn_once, check_for_real_bsp pr_warn arms
+ FW_BUG, "possible CPUs exceed the limit", "Rejected CPUs".

## Verification plan (standard chain)

fmt/clippy-8/workspace-1028 → build --record f16d3 → spot 4096+2048
(byte-exact HPET→CPU-topo→nosave→gap→banner→refined-jiffies mega-window,
zero sentinels) → reg4096 compare_boot → 8 checker runs → matrix
f16d3a. The whole golden window from HPET to clocksource becomes one
regression anchor for this unit's evidence.
