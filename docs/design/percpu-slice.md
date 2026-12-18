# Phase 3.2 design — the per-cpu allocator slice (the SMP/per-cpu
# prerequisite for the qspinlock slowpath + vmalloc_init vbq + SMP)

> Slice rule (PLAN §4 Phase 3+): design note citing baseline source
> paths → implementation → unit tests → differential tests →
> `status-map.json` update. Baseline citations line-verified against
> the frozen tree `/home/jeremy/ferrinux-ref/linux` (v7.3.9,
> `d88db0afbbce`) on 2026-12-17. This is a SCOPING note (the allocator
> is a 3397-LOC subsystem — mm/percpu.c); the detailed allocator design
> is future work (open items below).

## 1. Trigger + scope

The qspinlock MCS slowpath (M-B.17b increment 2 — design
concurrency-slice.md §8 (vi)) is BLOCKED on the per-cpu/SMP
infrastructure: `qnodes` (a `struct qnode __percpu` array),
`this_cpu_ptr`/`per_cpu_ptr` (the per-cpu allocator), `smp_processor_id`,
`decode_tail`/`grab_mcs_node`. vmalloc_init's per-cpu
`vmap_block_queue`/`vfree_deferred` (per_cpu(vmap_block_queue, i)) +
SMP generally share the same prerequisite.

This slice builds the per-cpu ALLOCATOR MECHANISM (mm/percpu.c —
pcpu_embed_first_chunk + the per-cpu access + the offsets). It is
DISTINCT from the M-B.15 percpu WINDOW (design x86-memory-slice.md
§3.18 — the boot PRINT, image-specific static_size, deferred): §3.18
covered the SIZING (pcpu_build_alloc_info — the Embedded print figures);
this slice covers the ALLOCATOR (the layout/offsets the access mechanism
+ the consumers use).

Explicitly NOT in this slice (tracked): the percpu boot WINDOW/print
(M-B.15 — image-specific); the chunk-management/slot-allocation
internals beyond the first-chunk layout (later sub-units); the per-cpu
VM area (pcpu_alloc_pages — later).

## 2. Foundation — the M-B.15 §3.18 sizing (verified)

The M-B.15 analysis (x86-memory-slice.md §3.18) FULLY reconstructed the
sizing (percpu.c:2836-2931, pcpu_build_alloc_info): reserved 8192,
dyn(in) 28672, static 176920 (image-specific — the reference
.data..percpu), size_sum 217088 = 53 pages, dyn(out) 31976, unit_size
524288 (2 MiB / upa 4). The unit-offset computation (percpu.c:2650 —
`unit_off[cpu] = gi->base_offset + i * ai->unit_size`) is derivable
from this sizing (the single-group case, group_cnt[0] = 4). THIS is the
foundation the first sub-unit builds on.

## 3. The access mechanism (percpu.c:112-150 — verified)

- `__addr_to_pcpu_ptr(addr)` = addr − pcpu_base_addr + __per_cpu_start
  (:115-118 — the SMP addr↔percpu-ptr mapping).
- `__pcpu_ptr_to_addr(ptr)` = ptr + pcpu_base_addr − __per_cpu_start
  (:121-124).
- `pcpu_unit_offsets[cpu]` (:150) — the cpu→unit offset;
  `per_cpu_offset(cpu)` = the M-B.15 setup_percpu.c:165 product
  (delta + pcpu_unit_offsets[cpu]).
- The per-cpu state (:132-150): pcpu_unit_pages/size/nr_units,
  pcpu_base_addr, pcpu_unit_map (cpu→unit), pcpu_unit_offsets.

## 4. The first sub-unit (direction)

The per-cpu LAYOUT/OFFSET computation — the unit offsets + the unit
size + the base-address layout the access mechanism + the consumers
use, derived from the M-B.15 §3.18 sizing (the single-group case). This
is bounded + testable (the sizing gives the layout; the unit-offset
formula percpu.c:2650). The consumers (the slowpath qnodes access, the
vmalloc_init vbq access) use per_cpu_ptr → the offsets.

The full allocator (pcpu_embed_first_chunk :3025 — the chunk
allocation, the group/area layout, the slot management) is LATER
sub-units (the detailed scoping is an open item — the 3397-LOC
structure needs study before committing to a decomposition).

## 5. Open items

- (i) the detailed scoping of the 3397-LOC allocator (pcpu_embed_first_
  chunk structure, the chunk/slot management, the group/area layout) —
  the decomposition beyond the first sub-unit needs this study.
- (ii) the per-cpu access mechanism fidelity (the __addr_to_pcpu_ptr
  mapping vs the x86 asm/percpu.h override — check arch/x86/include/
  asm/percpu.h).
- (iii) the smp_processor_id / NR_CPU_IDS relationship (the payload's
  slub::init_chain::NR_CPU_IDS = 4; the per-cpu unit count).
- (iv) the relationship to the M-B.15 deferred WINDOW (the allocator
  is built; the window/print remains deferred — image-specific).
- (v) the first-sub-unit testability (the unit-offset computation
  host-tested against the M-B.15 §3.18 sizing figures — the golden
  anchor 53/s176920/r8192/d31976/u524288).

## 6. Decomposition (provisional — refine after open item (i))

- M-B.18a: this scoping note. **LANDED** (commit 254479e).
- M-B.18b: the per-cpu layout/offset computation (the unit offsets +
  unit size; host tests vs the golden sizing figures). **LANDED**
  (commit f05df72 — rust/mm/percpu, 6 tests).
- M-B.18c: the per-cpu ACCESS offset (per_cpu_offset = delta +
  unit_off, setup_percpu.c:163-165). **LANDED** (commit cd63b3c —
  7 tests).
- M-B.18d: the allocator SIZING (pcpu_build_alloc_info :2836-2933 —
  the upa/unit_size/size_sum producer feeding M-B.18b; the max_upa
  while-loop + the upa wastage loop). **LANDED** (rust/mm/percpu
  `build_alloc_info`; 10 tests; reproduces the M-B.15 §3.18 golden
  figures — size_sum 217088 = 53 pages, dyn 31976, upa 4, unit_size
  524288 — + the full sizing→layout→access pipeline).
- M-B.18e: the consumer-facing ACCESS API (per_cpu_ptr / this_cpu_ptr
  — the qspinlock slowpath qnodes + vmalloc_init vbq access).
  **LANDED** (rust/mm/percpu; 11 tests — the address computation).
  **The per-cpu slice's host-testable modelable content is COMPLETE**
  (sizing → groups/offsets → access offset → access API). The
  remaining pieces — pcpu_embed_first_chunk's real allocation +
  chunk/slot management + the delta/base_addr producer — are RUNTIME
  (need the real allocation addresses; not host-testable in the crate,
  open item (i)).
- M-B.18f+: the runtime allocator integration (when the memblock/
  vmalloc + smp_processor_id infra exists) — the consumers further
  need the concurrency primitives (spinlock/xarray/workqueue).

## 7. M-B.18f study (open item (i)) — the runtime allocator decomposition

> The study of the 3397-LOC mm/percpu.c first-chunk path (frozen
> v7.3.9). Findings line-verified against the frozen tree.

### 7.1 The first-chunk flow (the EMBED path — the defconfig choice)

setup_percpu.c:127-158: PCPU_FC_AUTO → `pcpu_need_numa()` (:59-76 —
the CPU→node span; QEMU -smp 4 single node → FALSE) → **EMBED**
(`pcpu_embed_first_chunk` :148; the PAGE fallback :157 — built
(defconfig :1071-1072 both =y) but not chosen). The flow
(percpu.c:3025-3133):

1. `pcpu_build_alloc_info` (:3037 — M-B.18d LANDED).
2. `size_sum = static + reserved + dyn`; `areas_size =
   PFN_ALIGN(nr_groups * sizeof(void*))` (:3042-3043); `areas =
   memblock_alloc(areas_size, SMP_CACHE_BYTES)` (:3045).
3. Per group: `pcpu_fc_alloc(cpu, nr_units * unit_size, atom_size,
   cpu_to_nd_fn)` (:3063) — **the EMBED FC = MEMBLOCK**
   (`pcpu_fc_alloc` :2956-2985 — `memblock_alloc_from(size, align,
   goal)` with goal = `__pa(MAX_DMA_ADDRESS)` :2959; the NUMA node
   selection `memblock_alloc_try_nid` :2974 — single node → the
   non-NUMA branch); `base = min(ptrs)` (:3072); `max_distance`
   (:3076-3088 — the VMALLOC_TOTAL warning, inert here).
4. Per unit: the unused unit (cpu_map == NR_CPUS) → `pcpu_fc_free`
   whole (:3100-3103); else **`memcpy(ptr, __per_cpu_start,
   static_size)`** (:3106 — the static percpu data copy) +
   `pcpu_fc_free(ptr + size_sum, unit_size - size_sum)` (:3107 — the
   unused tail).
5. `base_offset = areas[group] - base` (:3111-3114 — the M-B.18b
   formula's producer); the `pr_info "Embedded..."` (:3116-3118 — the
   M-B.15 window, DEFERRED image-specific).
6. `pcpu_setup_first_chunk(ai, base)` (:3120 → :2573-2742): the
   sanity checks (:2598-2607 — **`PCPU_SETUP_BUG_ON(!ai->static_size)`
   under CONFIG_SMP** :2600 + `offset_in_page(__per_cpu_start)`
   :2601); the per-group/per-cpu `unit_map[cpu] = unit + i` /
   `unit_off[cpu] = base_offset + i * unit_size` (:2649-2650 — the
   M-B.18b formula); the low/high unit cpu tracking (:2652-2658); the
   globals publication (:2670-2679); the chunk allocation
   (:2710-2741 — `pcpu_alloc_first_chunk` :1351-1430 — the chunk
   struct + alloc_map/bound_map/md_blocks via
   `memblock_alloc_or_panic`; the reserved chunk + the first chunk;
   `pcpu_base_addr = base` :2741 — **the delta producer**:
   setup_percpu.c:163 `delta = pcpu_base_addr - __per_cpu_start`).

### 7.2 The payload gaps (the findings)

1. **The `.data..percpu` section**: the payload's link.ld has .text/
   .bss only — NO percpu section; `__per_cpu_start`/`__per_cpu_end`
   undefined → static_size = 0 → the SMP BUG_ON (:2600) fires. The
   section infrastructure + content is a PREREQUISITE.
2. **The content**: the static section holds the DEFINE_PER_CPU
   variables. The first natural consumers: the vmalloc_init tail's
   `vmap_block_queue` (vmalloc.c:2609-2633 + DEFINE_PER_CPU :2634) +
   `vfree_deferred` (:89-93 + :93) — the vbq loop (:5542-5552) needs
   per_cpu access to them (the access API — M-B.18e LANDED) + the
   loop body also needs llist/workqueue/xarray (the DEFERRED
   primitives — the loop BODY is blocked on them; the VARIABLES + the
   section are not).
3. **The memblock consumption**: the payload's memblock model has the
   alloc primitives (M-B.7a — memblock_alloc_range_nid family); the
   embed FC's memblock_alloc_from/try_nid + memblock_free map onto
   them (the NUMA selection — single node → the non-NUMA branch).
4. **The chunk struct** (pcpu_alloc_first_chunk :1351-1430): the
   region computation + the maps — memblock-allocated; the model
   lands it with the flow.

### 7.3 The decomposition (M-B.18f sub-units — each one commit)

- **f.1**: this study (the design-analysis deliverable).
- **f.2**: the payload `.data..percpu` section infrastructure
  (link.ld section + `__per_cpu_start`/`__per_cpu_end` symbols + the
  static_size model) + the first per-cpu variables (vmap_block_queue
  + vfree_deferred struct models — vmalloc.c:2609-2633/:89-93). The
  section content satisfies the SMP static_size precondition; the
  vbq loop BODY stays blocked on llist/workqueue/xarray (recorded).
- **f.3**: the embed first-chunk flow (pcpu_embed_first_chunk
  :3025-3133 + pcpu_setup_first_chunk :2573-2742 +
  pcpu_alloc_first_chunk :1351-1430 — the memblock model consumption;
  the delta/base_addr producer; the unit_map/unit_off finalization —
  the M-B.18b/c pipeline's runtime completion). The host-testable
  parts (the flow arithmetic) extend the M-B.18d/e pins; the
  runtime allocation addresses are payload-context (the boot-level
  verification: the per-cpu access from a payload consumer — the
  empirical test).
  **REFINEMENT (landed 2026-12-17 — the f.3 evidence)**: the CHUNK
  MACHINERY (pcpu_alloc_first_chunk :1351-1430 + the slot/list/
  bitmap/md bookkeeping :2685-2741 — pcpu_chunk_lists, the bitmap
  fill/set, pcpu_chunk_relocate, pcpu_nr_populated) is DEFERRED to
  f.3b: the payload's consumers are STATIC per-cpu variables (the
  qspinlock qnodes qspinlock.c:80 DEFINE_PER_CPU_ALIGNED; the
  vbq/vfree vmalloc.c:2634/:93 DEFINE_PER_CPU) — no dynamic pcpu_alloc
  consumer yet; the deferred trigger = the first dynamic per-cpu
  allocation (the module per-cpu / the pcpu_create_chunk unit). f.3
  = the embed flow + the setup finalization (the sanity checks
  :2598-2613 + the layout + pcpu_base_addr :2741 + the delta).
  **The allocation bound**: the baseline's current_limit =
  get_max_mapped() = max_pfn << PAGE_SHIFT (setup.c:1158 — the direct
  map's extent, init_mem_mapping :1138); the payload has NO direct map
  — its early-boot PD covers [0, 4GB) (entry32 — 2048 × 2MB) → the
  bound = min(highest_region_end, 4GB) (the clamp inert for ≤ 2GB
  configs — the free ranges bound the alloc below the faithful bound;
  effective at -m 4096 — the high RAM excluded; recorded).
- **f.3b**: the chunk machinery (the dynamic allocator's bookkeeping —
  deferred above; trigger = the first dynamic per-cpu allocation).
- **f.4+**: the consumers — the qspinlock MCS slowpath qnodes
  (M-B.17b inc 2 — unblocked by f.3) + the vbq loop body (with
  llist/workqueue/xarray). **LANDED (M-B.18f.4b/c, 2026-12-18 —
  docs/evidence/mb18f4-vbq-loop-20261218/)**: the vbq loop body = the
  payload's mb18f4_vbq_init (the spinlock/list/llist/workqueue/xarray
  primitives; the new `rust/lib/list` + `rust/kernel/workqueue` crates; the
  delayed_vfree_work handler boundary = the vfree unit — panic-model
  sentinel, recorded). The qnodes SLOWPATH consumer = the M-B.17c
  payload spinlock consumer (NEXT).

The M-B.15 percpu WINDOW/print stays DEFERRED (image-specific —
open item (iv)); the runtime flow computes the same figures the
window would print (the sizing→layout pipeline — host-tested).