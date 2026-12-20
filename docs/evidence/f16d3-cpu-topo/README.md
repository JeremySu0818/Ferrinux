# F.16d-3 — CPU topology (`topology_init_possible_cpus`)

Design: `docs/design/f16d3-cpu-topo.md` (fully source-pinned).
Payload: `rust/arch/x86/kernel/kernel-x86-64/src/main.rs` F.16d-3
section + mb5c call site between `f15b_acpi_boot_init(zp)` and the
F.16d-1 block (setup.c:1247 slot).

## Live dispatch corrections (sentinels as evidence, NOT failures-to-hide)

1. `sentinel-f16d3-xtopo-0xb.log` — first spot boot (image
   `82c5155825a6…`) tripped `f16d3-xtopo` with detail `0xb`:
   qemu64 **does** expose a parseable CPUID leaf 0xB, so the
   reference kernel's shift source is the `cpu_parse_topology_ext`
   0xB walk (topology_ext.c:107-144), NOT `parse_8000_0008`. Both
   arms compute identical shifts {SMT:0, CORE:2, rest 2} on this
   fixture (host model below), so golden values are invariant — but
   the faithful 0xB walker (`f16d3_topo_subleaf` +
   `f16d3_parse_topology_leaf`) is now the implemented live leg;
   `parse_8000_0008` remains the fallback arm (C's `!ext && !0008`
   short-circuit) and 0x1F/0x80000026 remain live-probe fail-loud
   legs (that same boot PROVED neither parses here — the sentinel
   reported the FIRST accepted leaf).
2. `sentinel-lapic-base-unlatched.log` — second spot boot (image
   `b1693bb47e87…`): the boot-APIC ID read must run on the base C's
   `early_setup_apic_mappings()` decoded EARLY (`apic_bsp_addr`,
   setup_arch — before `topology_init_possible_cpus`), not the F.7a
   `F7A_LAPIC_BASE` latch (which belongs to the far-later
   `apic_bsp_setup` stream position). Fix: shared `apic_bsp_addr()`
   decode consumed by BOTH eras (F.7a refactored onto it too).

## Host model

`derive-cpu-topo.py` — independent Python derivation of the 9 golden
`CPU topo:` lines. ALL MATCH pre-code: byte-exact on both goldens
(m4096 L69-L77, defconfig L67-L75) from both 0x80000008-ECX legs
(apicid_coreid_len=2 | fallback get_count_order(cpu_nthreads+1)).
Catches (recorded): `topo_info.nr_assigned_cpus` INITIALIZED to 1
(topology.c:66, CPU#0 reserved — the boot branch consumes without
incrementing); `MAX_LOCAL_APIC` = 32768 (apicdef.h:155 64-bit
branch; payload models a 256-bit window with the `f16d3-apiccap`
sentinel beyond).

## Verification (image `dd1940c94bcd8d41…`, dist/f16d3 record)

- fmt clean; clippy exactly the 8 baseline warnings (zero new;
  first-pass trio was div_ceil×2 + fixed pre-final); workspace
  `cargo test --workspace` 1028/0.
- `f16d3-spot4096.log` / `f16d3-spot2048.log`: mega-window
  HPET → 9×CPU topo → 3×PM nosave → PCI gap → paravirt banner →
  refined-jiffies → Zone ranges BYTE-EXACT vs golden; zero
  sentinels; `FERRINUX-MB5A: done` reached (the runner's
  initramfs-marker verdict is AMBIGUOUS by design for
  kernel-model boots; exit 99 = orderly shutdown).
- `f16d3-reg4096.log` + `f16d3-reg-compare.txt`: reg boot compare_boot
  DIFF-PASS.
- `f16d3-cmp-{4096,2048}-*.txt`: 8 window-checker runs rc=0.
- Matrix `f16d3a/`: **pass=20 fail=0 (of 20)** — 8/8 boots
  reached-model (flag512 try3 after two sanctioned `tsc era
  pit-fail` flakes; both attempt logs preserved under
  `f16d3a/logs/attempts/`, each verified sentinel-pure), all 20
  comparators DIFF-PASS.
