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
  (commit f05df72 — rust/percpu, 6 tests).
- M-B.18c: the per-cpu ACCESS offset (per_cpu_offset = delta +
  unit_off, setup_percpu.c:163-165). **LANDED** (commit cd63b3c —
  7 tests).
- M-B.18d: the allocator SIZING (pcpu_build_alloc_info :2836-2933 —
  the upa/unit_size/size_sum producer feeding M-B.18b; the max_upa
  while-loop + the upa wastage loop). **LANDED** (rust/percpu
  `build_alloc_info`; 10 tests; reproduces the M-B.15 §3.18 golden
  figures — size_sum 217088 = 53 pages, dyn 31976, upa 4, unit_size
  524288 — + the full sizing→layout→access pipeline).
- M-B.18e: the consumer-facing ACCESS API (per_cpu_ptr / this_cpu_ptr
  — the qspinlock slowpath qnodes + vmalloc_init vbq access).
  **LANDED** (rust/percpu; 11 tests — the address computation).
  **The per-cpu slice's host-testable modelable content is COMPLETE**
  (sizing → groups/offsets → access offset → access API). The
  remaining pieces — pcpu_embed_first_chunk's real allocation +
  chunk/slot management + the delta/base_addr producer — are RUNTIME
  (need the real allocation addresses; not host-testable in the crate,
  open item (i)).
- M-B.18f+: the runtime allocator integration (when the memblock/
  vmalloc + smp_processor_id infra exists) — the consumers further
  need the concurrency primitives (spinlock/xarray/workqueue).