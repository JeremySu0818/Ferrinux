# F.17a — functional `setup_per_cpu_areas` announce + node-id state

## Scope (derived, tracked in docs/inventory/08 F.17)

Migrate the M-B.28 flag-gated `setup_percpu: NR_CPUS:…` announce
(pinned VM constants) to the FUNCTIONAL `setup_per_cpu_areas` era
consumers, and land the missing producer state:

- `nr_cpu_ids` ← the F.16d-3 `F16D3_STATE.nr_cpu_ids` live value
  (`set_nr_cpu_ids(allowed)`, payload :11148 = topology.c:510).
- `nr_cpumask_bits` ← the UNCONDITIONAL alias
  `#define nr_cpumask_bits nr_cpu_ids` (include/linux/cpumask.h:79;
  NR_CPUS=64 > 1 so only small/large_cpumask_bits vary — this era
  prints the alias itself).
- `nr_node_ids` ← new modeled state chain (below).
- Era ORDER fix: C prints the announce (setup_percpu.c:117) BEFORE
  the first-chunk allocation (:146-152); the payload currently runs
  the alloc body (M-B.18f.3) first, announce second. New
  `f17a_setup_per_cpu_areas` = announce then `mb18f3_percpu_setup`.

OUT of scope (tracked): the `percpu: Embedded …` line stays the
documented image-specific deferral (its byte-identity requires the
complete per-cpu variable port; the REAL chunk pipeline already runs
in M-B.18f.3 with the payload's own static_size=80 — honest-absent
print, never a fabricated line); the mb27 `Kernel command line:`/
printk logbuf migration (real zp read already; printk-ring/loglevel
producer era pending); the WHOLE-REGION flag-gate de-gating (the C
lines are unconditional; the payload's mb5c region is
`ferrinux.meminfo`-gated by the M-B.5c design — a separate
compatibility unit).

## Producers (pinned against the 7.3.9 tree)

- `unsigned int nr_cpu_ids __read_mostly = NR_CPUS;` preset; both C
  producers clamp to 1..=NR_CPUS (`set_nr_cpu_ids` legs incl. the
  set_nr_cpu_ids(1) FW_BUG arm) ⇒ the era gate: a value outside
  1..=64 means the F.16d-3 era did not run = `f17a-cpuid` sentinel,
  never a silent print.
- `unsigned int nr_node_ids __read_mostly = MAX_NUMNODES;`
  (mm/page_alloc.c:287; MAX_NUMNODES = 1 << CONFIG_NODES_SHIFT(6)
  = 64, .config:453) preset. Producer chain:
  1. `node_states[N_POSSIBLE] = NODE_MASK_ALL` static init
     (mm/page_alloc.c:196-199) — payload
     `F17A_NODE_POSSIBLE: u64 = u64::MAX` (64 nodes = one word).
  2. dummy fallback (the fixture path, "No NUMA configuration
     found"): `node_set(0, numa_phys_nodes_parsed)`
     (arch/x86/mm/numa.c:219 in dummy_numa_init — right after the
     two prints our M-B.9 era already models) then, in
     `numa_memblks_init`, `node_possible_map = numa_nodes_parsed`
     (mm/numa_memblks.c:401) ⇒ {0} — payload: after the M-B.9
     fallback prints, `F17A_NODE_POSSIBLE = 1`.
  3. `setup_nr_node_ids()` (mm/mm_init.c:1710-1717) runs INSIDE
     `free_area_init` at :1826, right before `for_each_node`
     (:1829, the payload's node loop in `mb9_zone_model`):
     `nr_node_ids = find_last_bit(node_possible_map.bits,
     MAX_NUMNODES) + 1` — payload `f17a_setup_nr_node_ids()` hooked
     at the same point, storing `F17A_NR_NODE_IDS`. Empty-map
     semantics documented: C's find_last_bit returns 0 on an empty
     map ⇒ nr_node_ids 1; the payload keeps that arm explicitly
     (never a subtraction underflow). Not the fixture path.
- NR_CPUS = 64: CONFIG_NR_CPUS (.config:414) compile constant.

## C order anchors

- setup_per_cpu_areas: announce :117-118 → embed select/alloc
  :130-152 → (silent `Embedded` print inside — deferred, in-chunk
  order :3116) → delta/`per_cpu_offset` loop :160-166 (the M-B.18f.3
  empirical per_cpu_ptr check covers the loop arithmetic).
- golden position: L94 (m4096) / L92 (others): after
  `On node 0, zone Normal: 33 pages in unavailable ranges`, before
  the (absent-in-payload) `percpu: Embedded` and
  `Kernel command line:`.

## Verification

Same line bytes/position ⇒ the mega-window and the eight
check_cmdline_logbuf/… runs are the regression gate, plus the value
path is now STATE (drift of any producer = wrong bytes = checker
failure, no panic needed). Golden pins stay in the BOOT harness, not
in the payload (a legitimate future fixture with more CPUs must
print its own numbers, per C).
