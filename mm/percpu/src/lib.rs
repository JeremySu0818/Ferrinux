// SPDX-License-Identifier: GPL-2.0
//! M-B.18b: the per-cpu LAYOUT/OFFSET computation — the Ferrinux
//! in-tree Rust mirror of the baseline per-cpu address layout (design
//! `docs/design/percpu-slice.md` §4).
//!
//! Baseline = mm/percpu.c (v7.3.9, d88db0afbbce):
//!   - the GROUP computation (pcpu_build_alloc_info :2935-2950):
//!     `gi->base_offset = unit * ai->unit_size` (:2943 — `unit` the
//!     running cumulative unit count); `gi->cpu_map[]` = the cpus of
//!     the group (for_each_possible_cpu ascending, :2945-2947);
//!     `gi->nr_units = roundup(gi->nr_units, upa)` (:2948);
//!     `unit += gi->nr_units` (:2949).
//!   - the OFFSET computation (:2628-2660): `unit_map[cpu] = unit + i`
//!     (:2649 — `unit` the group's start unit, `i` the index within
//!     the group's cpu_map); `unit_off[cpu] = gi->base_offset + i *
//!     ai->unit_size` (:2650).
//!
//! Derived invariant (from base_offset = group_start_unit * unit_size +
//! unit_off = base_offset + i*unit_size + unit_map = group_start_unit +
//! i): **unit_off[cpu] == unit_map[cpu] * unit_size**.
//!
//! The sizing inputs (upa, unit_size, nr_groups, the cpu→group map)
//! derive from the M-B.15 §3.18 sizing analysis (x86-memory-slice.md
//! §3.18 — unit_size 524288 = 2 MiB / upa 4; the single local group
//! group_cnt[0] = 4). The payload case: 4 cpus (nr_cpu_ids), single
//! group, upa = 4 → unit_off[cpu] = cpu * 524288.
//!
//! This is the per-cpu ADDRESS LAYOUT the access mechanism
//! (per_cpu_ptr → __per_cpu_offset, percpu.c:112-150) + the consumers
//! (the qspinlock slowpath qnodes, vmalloc_init vbq) use. The full
//! allocator (pcpu_embed_first_chunk, chunk/slot management) is later
//! sub-units (design percpu-slice.md open item (i)).

#![no_std]
#![allow(non_snake_case)]

/// The array bound — defconfig CONFIG_NR_CPUS = 64 (the baseline
/// allocates unit_off/unit_map sized nr_cpu_ids, percpu.c:2622-2626;
/// the mirror bounds by NR_CPUS).
pub const MAX_CPUS: usize = 64;

/// `roundup(x, y)` — round x up to a multiple of y (the kernel
/// `roundup` macro; percpu.c:2948 `roundup(gi->nr_units, upa)`).
pub const fn roundup(x: u32, y: u32) -> u32 {
    x.div_ceil(y) * y
}

/// The per-cpu address layout (the unit offsets + the unit map).
pub struct PerCpuLayout {
    /// `unit_off[cpu]` — the cpu's unit offset within the per-cpu area
    /// (percpu.c:2650). Indexed by cpu; valid for cpu < nr_cpus.
    pub unit_off: [u64; MAX_CPUS],
    /// `unit_map[cpu]` — the cpu's unit index (percpu.c:2649).
    pub unit_map: [u32; MAX_CPUS],
    /// `pcpu_nr_units` — the total unit count (percpu.c:2661 — the
    /// running `unit` after all groups).
    pub nr_units: u32,
    /// The group count (ai->nr_groups).
    pub nr_groups: u32,
    /// `ai->unit_size` — the per-unit size (bytes).
    pub unit_size: u64,
}

impl PerCpuLayout {
    /// The zero state (the M-B.18f.3 runtime-state template — the
    /// payload's MB18F_PERCPU_STATE const init; the C's globals are
    /// zero-initialized until pcpu_setup_first_chunk publishes them,
    /// percpu.c:2670-2679).
    pub const fn new() -> Self {
        Self {
            unit_off: [0u64; MAX_CPUS],
            unit_map: [0u32; MAX_CPUS],
            nr_units: 0,
            nr_groups: 0,
            unit_size: 0,
        }
    }
    /// Compute the per-cpu layout from the group structure.
    ///
    /// - `group_map[cpu]` — the cpu's group (the cpu→group assignment;
    ///   the baseline's group_map, percpu.c:2946).
    /// - `nr_cpus` — the possible-cpu count (nr_cpu_ids).
    /// - `upa` — units per alloc (the M-B.15 §3.18 upa selection).
    /// - `unit_size` — the per-unit size (the M-B.15 §3.18 sizing).
    ///
    /// Mirrors the group computation (percpu.c:2935-2950) + the offset
    /// computation (:2628-2660).
    pub fn compute(
        group_map: &[u32],
        nr_cpus: u32,
        upa: u32,
        unit_size: u64,
    ) -> PerCpuLayout {
        let nr = nr_cpus as usize;

        // nr_groups = max(group_map) + 1.
        let mut nr_groups = 0u32;
        for &g in group_map.iter().take(nr) {
            if g >= nr_groups {
                nr_groups = g + 1;
            }
        }

        let mut unit_off = [0u64; MAX_CPUS];
        let mut unit_map = [0u32; MAX_CPUS];

        // The group computation (percpu.c:2935-2950) + the offset
        // computation (:2628-2660), fused: for each group, the cpu_map
        // is the ascending list of its cpus; base_offset = group_start_
        // unit * unit_size; unit_map[cpu] = group_start_unit + i;
        // unit_off[cpu] = base_offset + i * unit_size.
        let mut group_start_unit = 0u32;
        for group in 0..nr_groups {
            // Count the group's cpus (for the nr_units roundup).
            let mut cnt = 0u32;
            for cpu in 0..nr as u32 {
                if group_map[cpu as usize] == group {
                    cnt += 1;
                }
            }
            let base_offset = group_start_unit as u64 * unit_size;

            // Walk the group's cpus ascending (for_each_possible_cpu
            // order, percpu.c:2945); i = the index within the group.
            let mut i = 0u32;
            for cpu in 0..nr as u32 {
                if group_map[cpu as usize] == group {
                    unit_map[cpu as usize] = group_start_unit + i;
                    unit_off[cpu as usize] = base_offset + i as u64 * unit_size;
                    i += 1;
                }
            }

            group_start_unit += roundup(cnt, upa);
        }

        PerCpuLayout {
            unit_off,
            unit_map,
            nr_units: group_start_unit,
            nr_groups,
            unit_size,
        }
    }

    /// The derived invariant: `unit_off[cpu] == unit_map[cpu] *
    /// unit_size` (base_offset = group_start_unit * unit_size +
    /// unit_off = base_offset + i*unit_size + unit_map =
    /// group_start_unit + i).
    pub fn offsets_consistent(&self, nr_cpus: u32) -> bool {
        for cpu in 0..nr_cpus {
            if self.unit_off[cpu as usize]
                != self.unit_map[cpu as usize] as u64 * self.unit_size
            {
                return false;
            }
        }
        true
    }

    /// M-B.18c: the per-cpu ACCESS offset. `per_cpu_offset(cpu)` =
    /// `delta + unit_off[cpu]` (arch/x86/kernel/setup_percpu.c:163-165
    /// — `delta = pcpu_base_addr - __per_cpu_start`; `per_cpu_offset(cpu)
    /// = delta + pcpu_unit_offsets[cpu]`). The consumer-facing piece:
    /// `per_cpu_ptr(ptr, cpu)` = `ptr + per_cpu_offset(cpu)` (the
    /// per-cpu pointer for a cpu); the qspinlock slowpath qnodes +
    /// vmalloc_init vbq consume it.
    ///
    /// `delta` is the runtime base-address adjustment (the allocation's
    /// pcpu_base_addr - __per_cpu_start; a parameter here — the
    /// allocator produces it, M-B.18c+ / design percpu-slice.md open
    /// item (i)).
    pub fn per_cpu_offset(&self, delta: u64, cpu: u32) -> u64 {
        delta + self.unit_off[cpu as usize]
    }

    /// `per_cpu_ptr(ptr, cpu)` = `ptr + per_cpu_offset(cpu)` — the
    /// per-cpu pointer for a cpu (the consumer-facing access API; the
    /// qspinlock slowpath qnodes + vmalloc_init vbq use it).
    ///
    /// # Safety
    ///
    /// `ptr` must be a valid per-cpu base pointer (in the
    /// `__per_cpu_start`..`__per_cpu_end` static area); the result is
    /// that cpu's instance, used per the kernel's per-cpu access rules.
    /// The arithmetic is pointer + offset (no dereference here).
    pub unsafe fn per_cpu_ptr<T>(
        &self,
        ptr: *const T,
        delta: u64,
        cpu: u32,
    ) -> *const T {
        (ptr as u64 + self.per_cpu_offset(delta, cpu)) as *const T
    }

    /// `this_cpu_ptr(ptr)` = `per_cpu_ptr(ptr, smp_processor_id())` —
    /// the current cpu's instance. `current_cpu` is the
    /// smp_processor_id (a runtime value; a parameter here for the host
    /// model — the baseline reads the current cpu from the gs segment /
    /// per-cpu offset, arch/x86 percpu access).
    ///
    /// # Safety
    ///
    /// As [`PerCpuLayout::per_cpu_ptr`]; `current_cpu` must be a
    /// possible cpu (< nr_cpus).
    pub unsafe fn this_cpu_ptr<T>(
        &self,
        ptr: *const T,
        delta: u64,
        current_cpu: u32,
    ) -> *const T {
        self.per_cpu_ptr(ptr, delta, current_cpu)
    }
}

impl Default for PerCpuLayout {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// M-B.18d: the allocator SIZING (pcpu_build_alloc_info :2836-2933) — the
// producer of the upa/unit_size/nr_units that PerCpuLayout::compute
// consumes (M-B.18b). This completes the per-cpu layout pipeline:
// sizing (M-B.18d) → groups/offsets (M-B.18b) → access (M-B.18c).
//
// The sizing arithmetic is mirrored exactly from the M-B.15 §3.18
// analysis (x86-memory-slice.md §3.18) + the frozen source; the payload
// case reproduces the golden figures (size_sum 217088 = 53 pages,
// dyn 31976, upa 4, unit_size 524288 — "u524288").
// ---------------------------------------------------------------------------

/// PAGE_SIZE (PAGE_SHIFT = 12; PFN_ALIGN/offset_in_page, percpu.c:2837/
/// 2852).
pub const PAGE_SIZE: u64 = 4096;
/// `PCPU_MIN_UNIT_SIZE` = PFN_ALIGN(32 << 10) = 32768 (percpu.h:25).
pub const PCPU_MIN_UNIT_SIZE: u64 = 32768;
/// `PERCPU_DYNAMIC_EARLY_SIZE` = 20 << PERCPU_DYNAMIC_SIZE_SHIFT(10) =
/// 20480 (percpu.h:57 — !CONFIG_KMALLOC_PARTITION_CACHES, defconfig).
pub const PERCPU_DYNAMIC_EARLY_SIZE: u64 = 20480;

/// `PFN_ALIGN(x)` = ALIGN(x, PAGE_SIZE) (percpu.c:2837).
pub const fn pfn_align(x: u64) -> u64 {
    x.div_ceil(PAGE_SIZE) * PAGE_SIZE
}

/// `offset_in_page(x)` = x & (PAGE_SIZE - 1) (percpu.c:2852).
pub const fn offset_in_page(x: u64) -> u64 {
    x % PAGE_SIZE
}

/// `DIV_ROUND_UP(a, b)` (percpu.c:2892).
pub const fn div_round_up(a: u32, b: u32) -> u32 {
    a.div_ceil(b)
}

/// The sizing result (the `ai->*` fields — pcpu_build_alloc_info
/// :2928-2933 — + the intermediate sizing figures).
#[derive(Clone, Copy)]
pub struct AllocInfo {
    /// `size_sum` (percpu.c:2837).
    pub size_sum: u64,
    /// `dyn_size` (out — percpu.c:2839).
    pub dyn_size: u64,
    /// `min_unit_size` (percpu.c:2847).
    pub min_unit_size: u64,
    /// `alloc_size` (percpu.c:2850).
    pub alloc_size: u64,
    /// `max_upa` (percpu.c:2854).
    pub max_upa: u32,
    /// `upa` (best — percpu.c:2912).
    pub upa: u32,
    /// `nr_units` (percpu.c:2916 — Σ roundup(group_cnt, upa)).
    pub nr_units: u32,
    /// `unit_size` (percpu.c:2931 — alloc_size / upa).
    pub unit_size: u64,
    /// `nr_groups` (percpu.c:2876).
    pub nr_groups: u32,
}

/// `pcpu_build_alloc_info` sizing (percpu.c:2836-2933) — the producer
/// of the upa/unit_size/nr_units that [`PerCpuLayout::compute`]
/// consumes.
///
/// - `group_cnt[g]` — the cpu count per group (the proximity grouping
///   :2859-2876 product; the payload — single node, all local — reduces
///   to one group, group_cnt = [nr_cpus]). The cpu_distance_fn grouping
///   is arch/topology-dependent; group_cnt is the input here.
/// - `num_possible` — num_possible_cpus() (the wastage threshold
///   :2902 `wasted > num_possible_cpus() / 3`).
pub fn build_alloc_info(
    static_size: u64,
    reserved_size: u64,
    dyn_size: u64,
    atom_size: u64,
    group_cnt: &[u32],
    num_possible: u32,
) -> AllocInfo {
    // size_sum = PFN_ALIGN(static + reserved + max(dyn, EARLY)) (:2837).
    let early = if dyn_size > PERCPU_DYNAMIC_EARLY_SIZE {
        dyn_size
    } else {
        PERCPU_DYNAMIC_EARLY_SIZE
    };
    let size_sum = pfn_align(static_size + reserved_size + early);
    // dyn_size (out) = size_sum - static - reserved (:2839).
    let dyn_out = size_sum - static_size - reserved_size;
    // min_unit_size = max(size_sum, PCPU_MIN_UNIT_SIZE) (:2847).
    let min_unit_size = if size_sum > PCPU_MIN_UNIT_SIZE {
        size_sum
    } else {
        PCPU_MIN_UNIT_SIZE
    };
    // alloc_size = roundup(min_unit_size, atom_size) (:2850).
    let alloc_size = min_unit_size.div_ceil(atom_size) * atom_size;
    // max_upa (:2851-2854): upa = alloc_size / min_unit_size; while
    // (alloc_size % upa || offset_in_page(alloc_size / upa)) upa--.
    let mut upa = (alloc_size / min_unit_size) as u32;
    while !alloc_size.is_multiple_of(u64::from(upa))
        || offset_in_page(alloc_size / u64::from(upa)) != 0
    {
        upa -= 1;
    }
    let max_upa = upa;
    // The upa wastage loop (:2885-2912).
    let mut last_allocs = i32::MAX as u32; // INT_MAX.
    let mut best_upa = 0u32;
    let mut u = max_upa;
    while u > 0 {
        if !alloc_size.is_multiple_of(u64::from(u))
            || offset_in_page(alloc_size / u64::from(u)) != 0
        {
            u -= 1;
            continue;
        }
        let mut allocs = 0u32;
        let mut wasted = 0u32;
        for &gcnt in group_cnt {
            let this_allocs = div_round_up(gcnt, u);
            allocs += this_allocs;
            wasted += this_allocs * u - gcnt;
        }
        // Don't accept if wastage is over 1/3 (:2902).
        if wasted > num_possible / 3 {
            u -= 1;
            continue;
        }
        // and then don't consume more memory (:2906).
        if allocs > last_allocs {
            break;
        }
        last_allocs = allocs;
        best_upa = u;
        u -= 1;
    }
    let upa = best_upa;
    // nr_units = Σ roundup(group_cnt, upa) (:2916).
    let mut nr_units = 0u32;
    for &gcnt in group_cnt {
        nr_units += roundup(gcnt, upa);
    }
    let unit_size = alloc_size / u64::from(upa);
    AllocInfo {
        size_sum,
        dyn_size: dyn_out,
        min_unit_size,
        alloc_size,
        max_upa,
        upa,
        nr_units,
        unit_size,
        nr_groups: group_cnt.len() as u32,
    }
}

// ---------------------------------------------------------------------------
// M-B.18f.3: the embed first-chunk flow arithmetic (pcpu_embed_first_
// chunk mm/percpu.c:3025-3133 + the pcpu_setup_first_chunk finalization
// :2597-2679/:2741). The CHUNK MACHINERY (pcpu_alloc_first_chunk
// :1351-1430 + the slot/list/bitmap/md bookkeeping :2685-2741) is
// DEFERRED — the design §7.3 refinement: the payload's consumers are
// STATIC per-cpu variables (the qspinlock qnodes qspinlock.c:80
// DEFINE_PER_CPU_ALIGNED; the vbq/vfree vmalloc.c:2634/:93
// DEFINE_PER_CPU) — no dynamic pcpu_alloc consumer yet; the deferred
// trigger = the first dynamic per-cpu allocation (the module per-cpu /
// the pcpu_create_chunk unit).
//
// The payload case: single group (group_cnt = [4]), the sizing
// build_alloc_info(80, 8192, 28672, 2MiB, [4], 4) → upa 4 / nr_units 4
// / unit_size 524288 / size_sum 40960 (the M-B.18d pipeline — the
// static_size 80 = the f.2 section).
// ---------------------------------------------------------------------------

/// The group-count bound (the payload: 1; the C's ai->nr_groups ≤
/// NR_CPUS groups — the proximity grouping can't exceed the cpu count).
pub const MAX_GROUPS: usize = 8;

/// `areas_size = PFN_ALIGN(nr_groups * sizeof(void *))` (percpu.c:3043
/// — sizeof(void *) = 8 on x86_64).
pub const fn embed_areas_size(nr_groups: u32) -> u64 {
    pfn_align(nr_groups as u64 * 8)
}

/// `base = min(ptr, base)` with base starting ULONG_MAX (percpu.c:3030
/// — the sentinel; :3072 — the min over the group allocations). Empty
/// areas → ULONG_MAX (the C's initial base — unreachable for a
/// successful flow: nr_groups ≥ 1).
pub fn embed_base(areas: &[u64]) -> u64 {
    let mut base = u64::MAX;
    for &a in areas {
        if a < base {
            base = a;
        }
    }
    base
}

/// `highest_group` — the strict-`>` argmax (percpu.c:3052-3074 —
/// `if (ptr > areas[highest_group]) highest_group = group;` — the
/// FIRST max wins ties). Empty areas → 0 (the C's initializer).
pub fn embed_highest_group(areas: &[u64]) -> u32 {
    let mut highest_group = 0u32;
    for (group, &a) in areas.iter().enumerate() {
        if a > areas[highest_group as usize] {
            highest_group = group as u32;
        }
    }
    highest_group
}

/// `max_distance = areas[highest_group] - base + unit_size *
/// groups[highest_group].nr_units` (percpu.c:3076-3077). The
/// VMALLOC_TOTAL warning (:3080 — 75% of the vmalloc space) is inert
/// for the payload (the max_distance ≪ VMALLOC_TOTAL); the check is
/// recorded in the payload flow.
pub fn embed_max_distance(
    areas: &[u64],
    highest_group: u32,
    unit_size: u64,
    nr_units_highest: u32,
) -> u64 {
    areas[highest_group as usize]
        .wrapping_sub(embed_base(areas))
        .wrapping_add(unit_size * u64::from(nr_units_highest))
}

/// `base_offset[group] = areas[group] - base` (percpu.c:3111-3114 —
/// "base address is now known, determine group base offsets"). The
/// M-B.18b compute's `base_offset` assumption (group_start_unit *
/// unit_size) is the SPECIAL CASE base_offset = 0 (single group) —
/// the runtime values here feed the same formula.
pub fn embed_base_offsets(areas: &[u64], base: u64) -> [u64; MAX_GROUPS] {
    let mut out = [0u64; MAX_GROUPS];
    for (g, &a) in areas.iter().enumerate() {
        out[g] = a.wrapping_sub(base);
    }
    out
}

/// The unit tail-free bound identity: `(ptr + size_sum) +
/// (unit_size - size_sum) == ptr + unit_size` (percpu.c:3107 —
/// `pcpu_fc_free(ptr + size_sum, ai->unit_size - size_sum)` — the
/// unused tail after the used region [static, reserved, dyn) =
/// size_sum). The arithmetic pin (the host test asserts it for the
/// payload figures).
pub const fn unit_tail_end(ptr: u64, size_sum: u64, unit_size: u64) -> u64 {
    ptr.wrapping_add(size_sum).wrapping_add(unit_size - size_sum)
}

/// The setup sanity checks (percpu.c:2598-2613 — the PCPU_SETUP_BUG_ON
/// predicates; the #13 `pcpu_verify_alloc_info` = "no extra
/// restriction" percpu-vm.c:397-401 — always true). Returns true when
/// ALL pass (the payload's fail-loud path panics on a violation).
///
/// - `ai.nr_groups` > 0 (:2598).
/// - `static_size` != 0 (:2600 — CONFIG_SMP).
/// - offset_in_page(`per_cpu_start`) == 0 (:2601 — CONFIG_SMP).
/// - `base_addr` != 0 (:2603).
/// - offset_in_page(`base_addr`) == 0 (:2604).
/// - `ai.unit_size` >= `ai.size_sum` (:2605).
/// - offset_in_page(`ai.unit_size`) == 0 (:2606).
/// - `ai.unit_size` >= PCPU_MIN_UNIT_SIZE (:2607).
/// - IS_ALIGNED(`ai.unit_size`, PCPU_BITMAP_BLOCK_SIZE = PAGE_SIZE)
///   (:2608).
/// - `ai.dyn_size` >= PERCPU_DYNAMIC_EARLY_SIZE (:2609).
/// - IS_ALIGNED(`reserved_size`, PCPU_MIN_ALLOC_SIZE) (:2610).
/// - the bitmap-block/page alignment disjunction (:2611-2612 —
///   4096 % 4096 == 0 — always true).
pub fn setup_sanity_ok(
    ai: &AllocInfo,
    static_size: u64,
    reserved_size: u64,
    per_cpu_start: u64,
    base_addr: u64,
) -> bool {
    ai.nr_groups > 0
        && static_size != 0
        && offset_in_page(per_cpu_start) == 0
        && base_addr != 0
        && offset_in_page(base_addr) == 0
        && ai.unit_size >= ai.size_sum
        && offset_in_page(ai.unit_size) == 0
        && ai.unit_size >= PCPU_MIN_UNIT_SIZE
        && ai.unit_size.is_multiple_of(PAGE_SIZE)
        && ai.dyn_size >= PERCPU_DYNAMIC_EARLY_SIZE
        && reserved_size.is_multiple_of(4) // PCPU_MIN_ALLOC_SIZE (:2610)
}

/// `delta = pcpu_base_addr - __per_cpu_start` (setup_percpu.c:163 —
/// the delta producer; per_cpu_offset(cpu) = delta + unit_off[cpu]
/// :165 — the M-B.18c access).
pub const fn embed_delta(base: u64, per_cpu_start: u64) -> u64 {
    base.wrapping_sub(per_cpu_start)
}