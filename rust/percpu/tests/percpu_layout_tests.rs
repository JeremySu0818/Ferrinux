// SPDX-License-Identifier: GPL-2.0-only
//! M-B.18b per-cpu layout/offset host unit tests (design
//! percpu-slice.md §4). The payload case (4 cpus, single group, upa=4,
//! unit_size=524288 — the M-B.15 §3.18 sizing) + the derived invariant
//! + the multi-group case + roundup.
//!
//! Baseline citations: mm/percpu.c:2628-2660 (the offset computation)
//! + :2935-2950 (the group computation).

use percpu::{roundup, PerCpuLayout, MAX_CPUS};

/// The M-B.15 §3.18 sizing: unit_size = 524288 (2 MiB / upa 4 — the
/// golden anchor "u524288"), upa = 4 (group_cnt[0] = 4).
const UNIT_SIZE: u64 = 524288;
const UPA: u32 = 4;
const NR_CPUS: u32 = 4; // the golden nr_cpu_ids (QEMU -smp 4).

#[test]
fn roundup_matches_the_kernel_macro() {
    assert_eq!(roundup(4, 4), 4);
    assert_eq!(roundup(5, 4), 8);
    assert_eq!(roundup(1, 4), 4);
    assert_eq!(roundup(8, 4), 8);
}

#[test]
fn payload_single_group_layout() {
    // The payload: 4 cpus all in group 0 (group_cnt[0] = 4 — M-B.15
    // §3.18), upa = 4, unit_size = 524288.
    let group_map = [0u32; 4];
    let layout = PerCpuLayout::compute(&group_map, NR_CPUS, UPA, UNIT_SIZE);

    assert_eq!(layout.nr_groups, 1);
    assert_eq!(layout.nr_units, 4); // roundup(4, 4) = 4.
    assert_eq!(layout.unit_size, UNIT_SIZE);
    // base_offset = 0 (single group); unit_off[cpu] = cpu * unit_size;
    // unit_map[cpu] = cpu.
    for cpu in 0..NR_CPUS as usize {
        assert_eq!(layout.unit_map[cpu], cpu as u32);
        assert_eq!(layout.unit_off[cpu], cpu as u64 * UNIT_SIZE);
    }
    assert_eq!(layout.unit_off[0], 0);
    assert_eq!(layout.unit_off[1], 524288);
    assert_eq!(layout.unit_off[2], 1048576);
    assert_eq!(layout.unit_off[3], 1572864);
}

#[test]
fn golden_sizing_anchor_unit_size() {
    // The M-B.15 §3.18 golden anchor: u524288 (the percpu Embedded
    // print "u524288" — reference-defconfig-boot.log).
    let group_map = [0u32; 4];
    let layout = PerCpuLayout::compute(&group_map, NR_CPUS, UPA, UNIT_SIZE);
    assert_eq!(layout.unit_size, 524288);
}

#[test]
fn offsets_consistent_invariant() {
    // unit_off[cpu] == unit_map[cpu] * unit_size (the derived
    // invariant — base_offset = group_start_unit * unit_size).
    let group_map = [0u32; 4];
    let layout = PerCpuLayout::compute(&group_map, NR_CPUS, UPA, UNIT_SIZE);
    assert!(layout.offsets_consistent(NR_CPUS));
}

#[test]
fn multi_group_back_to_back() {
    // Two groups (cpus 0,1 → group 0; cpus 2,3 → group 1), upa = 2.
    // Back-to-back base_offsets (percpu.c:2939-2941) → contiguous
    // unit_off (cpu * unit_size).
    let group_map = [0u32, 0, 1, 1];
    let layout = PerCpuLayout::compute(&group_map, NR_CPUS, 2, UNIT_SIZE);
    assert_eq!(layout.nr_groups, 2);
    assert_eq!(layout.nr_units, 4); // roundup(2,2) + roundup(2,2) = 4.
    for cpu in 0..NR_CPUS as usize {
        assert_eq!(layout.unit_map[cpu], cpu as u32);
        assert_eq!(layout.unit_off[cpu], cpu as u64 * UNIT_SIZE);
    }
    assert!(layout.offsets_consistent(NR_CPUS));
}

#[test]
fn array_bound_is_nr_cpus() {
    // MAX_CPUS = defconfig CONFIG_NR_CPUS = 64 (the array bound).
    assert_eq!(MAX_CPUS, 64);
}

#[test]
fn per_cpu_access_offset() {
    // M-B.18c: per_cpu_offset(cpu) = delta + unit_off[cpu]
    // (setup_percpu.c:163-165). The payload layout: unit_off[cpu] =
    // cpu * 524288 → per_cpu_offset = delta + cpu * 524288.
    let group_map = [0u32; 4];
    let layout = PerCpuLayout::compute(&group_map, NR_CPUS, UPA, UNIT_SIZE);
    let delta = 0x1000_0000u64; // a sample delta.
    for cpu in 0..NR_CPUS as u32 {
        assert_eq!(
            layout.per_cpu_offset(delta, cpu),
            delta + cpu as u64 * UNIT_SIZE
        );
    }
    // delta = 0 → per_cpu_offset == unit_off.
    for cpu in 0..NR_CPUS as u32 {
        assert_eq!(layout.per_cpu_offset(0, cpu), layout.unit_off[cpu as usize]);
    }
}

#[test]
fn sizing_payload_golden() {
    // M-B.15 §3.18 golden figures (the payload case — defconfig):
    // static 176920, reserved 8192, dyn(in) 28672, atom PMD 2MiB,
    // single group of 4 cpus, num_possible 4.
    let ai = percpu::build_alloc_info(176920, 8192, 28672, 2_097_152, &[4], 4);
    assert_eq!(ai.size_sum, 217088); // PFN_ALIGN(213784) = 53 pages.
    assert_eq!(ai.dyn_size, 31976); // size_sum - static - reserved.
    assert_eq!(ai.min_unit_size, 217088); // max(size_sum, 32768).
    assert_eq!(ai.alloc_size, 2_097_152); // roundup(217088, 2MiB).
    assert_eq!(ai.max_upa, 8);
    assert_eq!(ai.upa, 4); // best (the wastage loop).
    assert_eq!(ai.nr_units, 4);
    assert_eq!(ai.unit_size, 524288); // 2MiB / 4 — "u524288".
    assert_eq!(ai.nr_groups, 1);
}

#[test]
fn golden_pages_cpu() {
    // The golden "Embedded 53 pages/cpu" — size_sum >> PAGE_SHIFT.
    let ai = percpu::build_alloc_info(176920, 8192, 28672, 2_097_152, &[4], 4);
    assert_eq!(ai.size_sum / percpu::PAGE_SIZE, 53);
}

#[test]
fn sizing_feeds_layout_pipeline() {
    // The full pipeline: sizing (M-B.18d) → layout (M-B.18b) → the
    // payload's unit_off[cpu] = cpu * unit_size.
    let ai = percpu::build_alloc_info(176920, 8192, 28672, 2_097_152, &[4], 4);
    let group_map = [0u32; 4]; // all 4 cpus in group 0.
    let layout = PerCpuLayout::compute(&group_map, 4, ai.upa, ai.unit_size);
    assert_eq!(layout.nr_units, ai.nr_units);
    assert_eq!(layout.unit_size, ai.unit_size);
    for cpu in 0..4usize {
        assert_eq!(layout.unit_off[cpu], cpu as u64 * ai.unit_size);
    }
    assert!(layout.offsets_consistent(4));
}

#[test]
fn per_cpu_ptr_address_computation() {
    // The consumer-facing access API: per_cpu_ptr(ptr, cpu) =
    // ptr + delta + unit_off[cpu]; this_cpu_ptr = per_cpu_ptr(current).
    let group_map = [0u32; 4];
    let layout = PerCpuLayout::compute(&group_map, 4, UPA, UNIT_SIZE);
    let delta = 0xffff_8000_0000_0000u64; // a sample delta.
    let base = 0x1000 as *const u8; // a dummy per-cpu base pointer.
    unsafe {
        for cpu in 0..4u32 {
            let p = layout.per_cpu_ptr(base, delta, cpu);
            assert_eq!(p as u64, 0x1000 + delta + u64::from(cpu) * UNIT_SIZE);
        }
        // this_cpu_ptr(2) == per_cpu_ptr(2).
        let p = layout.this_cpu_ptr(base, delta, 2);
        assert_eq!(p as u64, 0x1000 + delta + 2 * UNIT_SIZE);
    }
}