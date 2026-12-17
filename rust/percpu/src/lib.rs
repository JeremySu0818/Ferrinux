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
}