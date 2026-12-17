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