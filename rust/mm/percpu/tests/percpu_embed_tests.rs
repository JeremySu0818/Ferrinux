// SPDX-License-Identifier: GPL-2.0-only
//! M-B.18f.3 — the embed first-chunk flow arithmetic pins (design
//! percpu-slice.md §7.3 f.3). The expected values are HAND-DERIVED
//! from the frozen baseline (v7.3.9 `d88db0afbbce`): pcpu_embed_first_
//! chunk mm/percpu.c:3025-3133 + the pcpu_setup_first_chunk
//! finalization :2597-2679/:2741 + the delta producer
//! arch/x86/kernel/setup_percpu.c:163. The payload sizing:
//! build_alloc_info(80, 8192, 28672, 2MiB, [4], 4) — the f.2
//! static_size 80 + the defconfig constants (PERCPU_FIRST_CHUNK_
//! RESERVE 8192 setup_percpu.c:43; dyn 28672 = MODULE_RESERVE +
//! DYNAMIC_RESERVE - FIRST_CHUNK_RESERVE :132-133; atom PMD_SIZE :144).

use percpu::{
    build_alloc_info, embed_areas_size, embed_base, embed_base_offsets,
    embed_delta, embed_highest_group, embed_max_distance, setup_sanity_ok,
    unit_tail_end, PerCpuLayout,
};

/// The payload sizing figures (hand-derived above).
const STATIC_SIZE: u64 = 80;
const RESERVED_SIZE: u64 = 8192;
const DYN_SIZE: u64 = 28672;
const ATOM_SIZE: u64 = 2_097_152;
const NR_CPUS: u32 = 4;
const GROUP_CNT: [u32; 1] = [4];

#[test]
fn payload_sizing() {
    let ai = build_alloc_info(
        STATIC_SIZE,
        RESERVED_SIZE,
        DYN_SIZE,
        ATOM_SIZE,
        &GROUP_CNT,
        NR_CPUS,
    );
    // size_sum = PFN_ALIGN(80 + 8192 + 28672) = PFN_ALIGN(36944) = 40960.
    assert_eq!(ai.size_sum, 40960);
    // dyn_out = 40960 - 80 - 8192 = 32688.
    assert_eq!(ai.dyn_size, 32688);
    assert_eq!(ai.min_unit_size, 40960);
    assert_eq!(ai.alloc_size, ATOM_SIZE);
    // max_upa: 2097152 / 40960 = 51; the first divisor <= 51 of 2^21 = 32.
    assert_eq!(ai.max_upa, 32);
    // upa = 4 (the wastage loop: u=4 → allocs 1, wasted 0; u=2 → 2 > 1 break).
    assert_eq!(ai.upa, 4);
    assert_eq!(ai.nr_units, 4);
    assert_eq!(ai.unit_size, 524288); // 2MiB / 4 — "u524288".
    assert_eq!(ai.nr_groups, 1);
}

#[test]
fn embed_areas_size_single_group() {
    // PFN_ALIGN(1 * 8) = 4096 (percpu.c:3043).
    assert_eq!(embed_areas_size(1), 4096);
    assert_eq!(embed_areas_size(2), 4096); // PFN_ALIGN(16).
    assert_eq!(embed_areas_size(512), 4096); // PFN_ALIGN(4096).
    assert_eq!(embed_areas_size(513), 8192); // PFN_ALIGN(4104).
}

#[test]
fn embed_base_and_highest_group() {
    // The payload: single group — base = the area; highest_group = 0.
    let areas = [0x7ffc00000u64];
    assert_eq!(embed_base(&areas), 0x7ffc00000);
    assert_eq!(embed_highest_group(&areas), 0);
    // The multi-group strict-> argmax (ties → the FIRST max).
    let areas = [0x100u64, 0x300, 0x200];
    assert_eq!(embed_base(&areas), 0x100);
    assert_eq!(embed_highest_group(&areas), 1);
    let areas = [0x300u64, 0x300, 0x100]; // tie → first (group 0).
    assert_eq!(embed_highest_group(&areas), 0);
    // Empty → the C's initializers (base ULONG_MAX, highest 0).
    assert_eq!(embed_base(&[]), u64::MAX);
    assert_eq!(embed_highest_group(&[]), 0);
}

#[test]
fn embed_max_distance_payload() {
    // Single group: max_distance = 0 + unit_size * nr_units = 524288*4.
    let areas = [0x7ffc00000u64];
    assert_eq!(
        embed_max_distance(&areas, 0, 524288, 4),
        524288 * 4 // 2097152 — the group's span.
    );
    // Multi-group: areas[highest] - base + unit_size * nr_units.
    let areas = [0x100u64, 0x500];
    assert_eq!(embed_max_distance(&areas, 1, 524288, 4), 0x400 + 524288 * 4);
}

#[test]
fn embed_base_offsets_payload() {
    // Single group: base_offset = areas[0] - base = 0.
    let areas = [0x7ffc00000u64];
    let offs = embed_base_offsets(&areas, embed_base(&areas));
    assert_eq!(offs[0], 0);
    // Multi-group: the differences from base.
    let areas = [0x100u64, 0x500, 0x300];
    let offs = embed_base_offsets(&areas, 0x100);
    assert_eq!((offs[0], offs[1], offs[2]), (0, 0x400, 0x200));
}

#[test]
fn unit_tail_end_identity() {
    // (ptr + size_sum) + (unit_size - size_sum) == ptr + unit_size
    // (percpu.c:3107) — the payload figures.
    let ptr = 0x7ffc00000u64;
    assert_eq!(unit_tail_end(ptr, 40960, 524288), ptr + 524288);
    // The tail-free size: unit_size - size_sum = 483328.
    assert_eq!(524288 - 40960, 483328);
}

#[test]
fn setup_sanity_payload_passes() {
    // The payload: static 80 / reserved 8192 / dyn 32688 / unit 524288
    // / size_sum 40960 / page-aligned start + base.
    let ai = build_alloc_info(
        STATIC_SIZE,
        RESERVED_SIZE,
        DYN_SIZE,
        ATOM_SIZE,
        &GROUP_CNT,
        NR_CPUS,
    );
    assert!(setup_sanity_ok(
        &ai,
        STATIC_SIZE,
        RESERVED_SIZE,
        0x1095000, // the f.2 section start (page-aligned).
        0x7ffc00000, // the group alloc (2MiB-aligned).
    ));
}

#[test]
fn setup_sanity_violations() {
    // Each PCPU_SETUP_BUG_ON predicate (percpu.c:2598-2610) — one
    // violation each.
    let base = build_alloc_info(
        STATIC_SIZE,
        RESERVED_SIZE,
        DYN_SIZE,
        ATOM_SIZE,
        &GROUP_CNT,
        NR_CPUS,
    );
    // nr_groups <= 0 (:2598).
    let mut ai = base;
    ai.nr_groups = 0;
    assert!(!setup_sanity_ok(&ai, STATIC_SIZE, RESERVED_SIZE, 0x1095000, 0x7ffc00000));
    // static_size == 0 (:2600).
    assert!(!setup_sanity_ok(&base, 0, RESERVED_SIZE, 0x1095000, 0x7ffc00000));
    // offset_in_page(__per_cpu_start) (:2601).
    assert!(!setup_sanity_ok(&base, STATIC_SIZE, RESERVED_SIZE, 0x1095001, 0x7ffc00000));
    // base_addr == 0 (:2603).
    assert!(!setup_sanity_ok(&base, STATIC_SIZE, RESERVED_SIZE, 0x1095000, 0));
    // offset_in_page(base_addr) (:2604).
    assert!(!setup_sanity_ok(&base, STATIC_SIZE, RESERVED_SIZE, 0x1095000, 0x7ffc00001));
    // unit_size < size_sum (:2605).
    let mut ai = base;
    ai.unit_size = 32768;
    assert!(!setup_sanity_ok(&ai, STATIC_SIZE, RESERVED_SIZE, 0x1095000, 0x7ffc00000));
    // offset_in_page(unit_size) (:2606).
    let mut ai = base;
    ai.unit_size = 524289;
    assert!(!setup_sanity_ok(&ai, STATIC_SIZE, RESERVED_SIZE, 0x1095000, 0x7ffc00000));
    // unit_size < PCPU_MIN_UNIT_SIZE (:2607).
    let mut ai = base;
    ai.unit_size = 16384;
    ai.size_sum = 16384;
    assert!(!setup_sanity_ok(&ai, STATIC_SIZE, RESERVED_SIZE, 0x1095000, 0x7ffc00000));
    // dyn_size < PERCPU_DYNAMIC_EARLY_SIZE (:2609).
    let mut ai = base;
    ai.dyn_size = 16384;
    assert!(!setup_sanity_ok(&ai, STATIC_SIZE, RESERVED_SIZE, 0x1095000, 0x7ffc00000));
    // reserved_size not PCPU_MIN_ALLOC_SIZE-aligned (:2610).
    assert!(!setup_sanity_ok(&base, STATIC_SIZE, 8193, 0x1095000, 0x7ffc00000));
}

#[test]
fn embed_delta_producer() {
    // delta = pcpu_base_addr - __per_cpu_start (setup_percpu.c:163).
    assert_eq!(embed_delta(0x7ffc00000, 0x1095000), 0x7ffc00000 - 0x1095000);
    // per_cpu_offset(cpu) = delta + unit_off[cpu] (:165) — the payload
    // layout (unit_off[cpu] = cpu * 524288).
    let ai = build_alloc_info(
        STATIC_SIZE,
        RESERVED_SIZE,
        DYN_SIZE,
        ATOM_SIZE,
        &GROUP_CNT,
        NR_CPUS,
    );
    let layout = PerCpuLayout::compute(&[0u32; 4], NR_CPUS, ai.upa, ai.unit_size);
    let delta = embed_delta(0x7ffc00000, 0x1095000);
    for cpu in 0..NR_CPUS {
        assert_eq!(
            layout.per_cpu_offset(delta, cpu),
            delta + cpu as u64 * 524288
        );
    }
}

#[test]
fn sizing_feeds_embed_pipeline() {
    // The full pipeline: sizing (M-B.18d) → the embed arithmetic → the
    // layout (M-B.18b) → the delta → per_cpu_offset.
    let ai = build_alloc_info(
        STATIC_SIZE,
        RESERVED_SIZE,
        DYN_SIZE,
        ATOM_SIZE,
        &GROUP_CNT,
        NR_CPUS,
    );
    assert_eq!(ai.nr_units, 4);
    assert_eq!(ai.unit_size, 524288);
    // The group span = nr_units * unit_size = 2097152 (the fc_alloc size).
    assert_eq!(ai.nr_units as u64 * ai.unit_size, ATOM_SIZE);
    // The areas size = PFN_ALIGN(1 * 8) = 4096.
    assert_eq!(embed_areas_size(ai.nr_groups), 4096);
    // The sanity checks pass with the sizing figures.
    assert!(setup_sanity_ok(
        &ai,
        STATIC_SIZE,
        RESERVED_SIZE,
        0x1095000,
        0x7ffc00000,
    ));
    // The unit tail-free bound identity.
    assert_eq!(unit_tail_end(0x7ffc00000, ai.size_sum, ai.unit_size), 0x7ffc00000 + ai.unit_size);
    // The layout invariant (M-B.18b).
    let layout = PerCpuLayout::compute(&[0u32; 4], NR_CPUS, ai.upa, ai.unit_size);
    assert!(layout.offsets_consistent(NR_CPUS));
    assert_eq!(layout.unit_off[3], 3 * 524288);
}