// SPDX-License-Identifier: GPL-2.0-only
//! Upstream-pinned state cells for the irq_matrix port.
//!
//! These complement — never replace — the whole-file differential
//! (`tools/oracle/irq-matrix/run.sh`), which replays the boot corpus
//! against the compiled C. Each cell pins one matrix.c entry point's
//! observable state transitions against the pinned file:line.
//!
//! NOTE: the `warn_on_once!` latches are process-global. Exactly ONE
//! test here (`reject_paths_are_latched_no_ops`) may trip them, and it
//! owns the counter assertions; every other cell must stay reject-free
//! (error returns like `-ENOSPC`/`-EINVAL` do not WARN upstream).

use irq_matrix::{warn_site, Allocation, Cpumask, IrqMatrix, MatrixError};

const BITS: usize = 256;
const WORDS: usize = 4; // BITS_TO_LONGS(256)
const START: usize = 0x20; // FIRST_EXTERNAL_VECTOR (asm/irq_vectors.h)
const END: usize = 0xeb; // FIRST_SYSTEM_VECTOR (CONFIG_X86_LOCAL_APIC)
const CPUS: usize = 2;

fn mask_of(bits: &[usize]) -> Cpumask<1> {
    let mut m = Cpumask::<1>::new();
    for &b in bits {
        m.set_cpu(b, true);
    }
    m
}

/// Boot geometry AT THE BOOT-FAMILY DUMP POINT (== golden "..TIMER"
/// state, proven twice over: the FEXPR instrumented-reference
/// experiment `post_traps` fold AND the oracle boot dump,
/// docs/evidence/f7b-live2-era2-experiment-20261219/): system bits
/// 0x80 + the 0x32 cascade, cpu0 online, the 15 legacy assigns
/// (ISA_IRQ_VECTOR(i) = ISA_VECTOR_START(0x30) + i, i != 2 —
/// asm/vector.h), then the F.7b-live-2 era-2 chain — virq0 PINNED at
/// 0x30 (0 ops) and the fourteen identity pins each freeing their
/// legacy vector then holding one global reservation
/// (vector.c:520-546/:351-377/:217-236; init_IO_APIC_traps is a
/// no-op). cpu0 retains ONLY the 0x30 assignment.
fn boot_era() -> IrqMatrix<CPUS, WORDS> {
    let mut m = IrqMatrix::<CPUS, WORDS>::new(BITS, START, END);
    m.assign_system(0, 0x80, false);
    m.assign_system(0, 0x32, false); // PIC_CASCADE_IR -> 0x30 + 2
    m.online(0);
    for i in 0..16u32 {
        if i != 2 {
            m.assign(0, 0x30 + i as usize);
        }
    }
    for irq in [1u32, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15] {
        m.free(0, 0x30 + irq as usize, false);
        m.reserve();
    }
    m
}

#[test]
fn boot_era_state_matches_the_derived_corpus() {
    // The hand-checks of the boot-family dump (oracle dump EV 83 and
    // the FEXPR post_traps/post_sioai lines — byte-identical).
    let m = boot_era();
    assert_eq!(
        m.systembits_inalloc, 2,
        "only 0x32 and 0x80 lie in [0x20,0xeb)"
    );
    assert_eq!(m.online_maps, 1);
    assert_eq!(m.alloc_size, 203); // 0xeb - 0x20
    assert_eq!(m.maps[0].available, 200); // 203 - 2 system - 1 assigned
    assert_eq!(m.global_available, 200);
    assert_eq!(m.total_allocated, 1);
    assert_eq!(m.reserved(), 14);
    // AMAP: ONLY the pinned timer vector 0x30.
    assert_eq!(m.maps[0].alloc_map()[0], 0x0001_0000_0000_0000);
    assert_eq!(&m.maps[0].alloc_map()[1..], &[0, 0, 0]);
}

#[test]
fn alloc_takes_the_lowest_free_vector_and_rejects_empty_masks() {
    // matrix.c:379-410; the empty-mask -EINVAL is matrix.c:393-394.
    let mut m = boot_era();
    let a = m.alloc(&mask_of(&[0, 1]), false).expect("room");
    assert_eq!(a, Allocation { bit: 0x20, cpu: 0 });
    assert_eq!(m.maps[0].available, 199);
    assert_eq!(m.global_available, 199);
    assert_eq!(m.total_allocated, 2);
    assert!(matches!(
        m.alloc(&mask_of(&[]), false),
        Err(MatrixError::Invalid)
    ));
    assert!(matches!(
        m.alloc_managed(&mask_of(&[])),
        Err(MatrixError::Invalid)
    ));
}

#[test]
fn free_then_alloc_reearns_the_lowest_bit() {
    // matrix_alloc_area restarts at alloc_start every call
    // (matrix.c:108-124), so a freed vector is allocated straight back.
    let mut m = boot_era();
    let a1 = m.alloc(&mask_of(&[0]), false).unwrap();
    assert_eq!(a1.bit, 0x20);
    m.free(0, a1.bit, false);
    assert_eq!(m.maps[0].available, 200);
    assert_eq!(m.total_allocated, 1);
    let a2 = m.alloc(&mask_of(&[0]), false).unwrap();
    assert_eq!(a2.bit, 0x20, "same bit again");
}

#[test]
fn reserved_flag_decrements_the_reserve_layer() {
    // matrix.c:404-406: alloc(reserved=true) pairs down with
    // irq_matrix_reserve(); remove_reserved undoes one (matrix.c:364).
    let mut m = boot_era();
    m.reserve();
    assert_eq!(m.reserved(), 15);
    let _a = m.alloc(&mask_of(&[0]), true).unwrap();
    assert_eq!(m.reserved(), 14);
    m.remove_reserved();
    assert_eq!(m.reserved(), 13);
}

#[test]
fn exhaustion_walks_every_bit_then_returns_enospc() {
    // No system bits: the walk from alloc_start is contiguous.
    let mut m = IrqMatrix::<CPUS, WORDS>::new(BITS, START, END);
    m.online(0);
    assert_eq!(m.maps[0].available, 203);
    for n in 0..203u32 {
        let a = m.alloc(&mask_of(&[0]), false).expect("room");
        assert_eq!(a.bit as u32, START as u32 + n);
    }
    assert_eq!(m.global_available, 0);
    assert!(matches!(
        m.alloc(&mask_of(&[0]), false),
        Err(MatrixError::NoSpace)
    ));
    // matrix.c:127-145: no online cpu of the mask has room -> UINT_MAX
    // -> -ENOSPC before any scan.
    assert!(matches!(
        m.alloc(&mask_of(&[1]), false),
        Err(MatrixError::NoSpace)
    ));
}

#[test]
fn best_cpu_tie_goes_to_the_first_candidate() {
    // matrix.c:137-141 `if (!cm->online || cm->available <= maxavl)
    // continue;` — a later cpu must STRICTLY exceed to take over.
    let mut m = IrqMatrix::<CPUS, WORDS>::new(BITS, START, END);
    m.online(0);
    m.online(1);
    assert_eq!(m.global_available, 406);
    assert_eq!(m.alloc(&mask_of(&[0, 1]), false).unwrap().cpu, 0);
    assert_eq!(
        m.alloc(&mask_of(&[0, 1]), false).unwrap().cpu,
        1,
        "cpu1 now strictly larger (201 > 200)"
    );
    assert_eq!(
        m.alloc(&mask_of(&[0, 1]), false).unwrap().cpu,
        0,
        "back to a tie (200 vs 200): the tie goes to the first"
    );
}

#[test]
fn managed_flow_reserves_allocates_and_frees_without_available_churn() {
    // matrix.c:208-235 (reserve), :284-311 (alloc_managed — no available
    // change: managed bits were excluded at online), :416-440
    // (free managed=true skips the available return), :249-276 (remove).
    let mut m = IrqMatrix::<CPUS, WORDS>::new(BITS, START, END);
    m.online(0);
    m.reserve_managed(&mask_of(&[0])).unwrap();
    assert_eq!(m.maps[0].managed, 1);
    assert_eq!(m.maps[0].available, 202, "203 - 1 managed");
    assert_eq!(m.global_available, 202);

    let a = m.alloc_managed(&mask_of(&[0])).unwrap();
    assert_eq!(a, Allocation { bit: 0x20, cpu: 0 });
    assert_eq!(m.maps[0].managed_allocated, 1);
    assert_eq!(
        m.maps[0].available, 202,
        "alloc_managed does not touch available"
    );
    assert_eq!(m.total_allocated, 1);

    m.free(0, a.bit, true);
    assert_eq!(m.maps[0].managed_allocated, 0);
    assert_eq!(m.total_allocated, 0);
    assert_eq!(
        m.maps[0].available, 202,
        "managed free keeps available down"
    );

    m.remove_managed(&mask_of(&[0]));
    assert_eq!(m.maps[0].managed, 0);
    assert_eq!(m.maps[0].available, 203, "removal returns the reservation");
    assert_eq!(m.global_available, 203);
}

#[test]
fn offline_online_reaccount_without_reinitializing() {
    // matrix.c:76-91: `available` is computed only when !initialized;
    // re-online must NOT recompute it. matrix.c:97-106 subtracts on
    // offline.
    let mut m = IrqMatrix::<CPUS, WORDS>::new(BITS, START, END);
    m.online(0);
    let a = m.alloc(&mask_of(&[0]), false).unwrap();
    m.free(0, a.bit, false);
    m.offline(0);
    assert_eq!(m.online_maps, 0);
    assert_eq!(m.global_available, 0);
    assert_eq!(m.maps[0].available, 203);
    m.online(0);
    assert_eq!(m.maps[0].available, 203, "initialized branch: unchanged");
    assert_eq!(m.global_available, 203);
    assert_eq!(m.online_maps, 1);
}

#[test]
fn available_cpudown_reproduces_the_unsigned_wrap() {
    // matrix.c:448-455: `return m->global_available -
    // cm->available;` on `unsigned int` — subtracting an OFFLINE cpu's
    // (non-included) available wraps; the port must wrap, never clamp
    // (module docs, deviation 2; the corpus pins the boot-era case).
    let mut m = IrqMatrix::<CPUS, WORDS>::new(BITS, START, END);
    m.online(0);
    m.offline(0);
    assert_eq!(m.maps[0].available, 203);
    assert_eq!(m.global_available, 0);
    assert_eq!(
        m.available(0, true),
        0u32.wrapping_sub(203),
        "exact u32 wrap, like upstream's unsigned arithmetic"
    );
    assert_eq!(
        m.available(0, false),
        0,
        "cpudown=false is plain global_available"
    );
}

#[test]
fn assign_system_replace_steals_an_allocated_bit() {
    // matrix.c:181-197 replace leg (lapic_assign_legacy_vector PIC
    // fallback): clears the cpu's alloc bit, decrements allocated /
    // total_allocated, marks system_map, bumps systembits_inalloc.
    let mut m = IrqMatrix::<CPUS, WORDS>::new(BITS, START, END);
    m.online(0);
    let a = m.alloc(&mask_of(&[0]), false).unwrap();
    m.assign_system(0, a.bit, true);
    assert!(bit_set(m.system_map(), a.bit));
    assert!(!bit_set(m.maps[0].alloc_map(), a.bit));
    assert_eq!(m.maps[0].allocated, 0);
    assert_eq!(m.total_allocated, 0);
    assert_eq!(m.systembits_inalloc, 1);
    assert_eq!(
        m.maps[0].available, 202,
        "replace does NOT restore available"
    );
}

fn bit_set(map: &[usize], bit: usize) -> bool {
    map[bit / 64] >> (bit % 64) & 1 == 1
}

#[test]
fn bug_on_double_online_panics() {
    // matrix.c:81 BUG_ON(cm->online) — a programming-error path: the
    // port panics instead of silently corrupting the counters.
    let mut m = IrqMatrix::<CPUS, WORDS>::new(BITS, START, END);
    m.online(0);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.online(0)));
    assert!(r.is_err(), "BUG_ON(cm->online) must abort");

    // matrix.c:189 BUG_ON(m->online_maps > 1 || (m->online_maps &&
    // !replace)) — assign_system(replace=false) after an online.
    let mut m2 = IrqMatrix::<CPUS, WORDS>::new(BITS, START, END);
    m2.online(0);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        m2.assign_system(0, 0x80, false)
    }));
    assert!(r.is_err(), "BUG_ON(m->online_maps && !replace) must abort");
}

#[test]
fn reject_paths_are_latched_no_ops() {
    // Sole owner of the warn-site counters in this binary. Upstream
    // reject paths: irq_matrix_free matrix.c:429/:432,
    // irq_matrix_assign matrix.c:332/:334. State must not move.
    let mut m = IrqMatrix::<CPUS, WORDS>::new(BITS, START, END);
    m.online(0);
    m.alloc(&mask_of(&[0]), false).unwrap(); // bit 0x20, avail 202
    let mut amap_before = [0usize; WORDS];
    amap_before.copy_from_slice(m.maps[0].alloc_map());
    assert_eq!(amap_before[0], 1 << 32);

    m.free(0, 250, false); // >= alloc_end
    m.free(0, 30, false); // < alloc_start
    m.free(0, 0x28, false); // inside the window but never allocated
    m.assign(0, 250);
    m.assign(0, 30);
    m.assign(0, 0x20); // already marked

    assert_eq!(m.maps[0].available, 202);
    assert_eq!(m.maps[0].allocated, 1);
    assert_eq!(m.global_available, 202);
    assert_eq!(m.global_reserved, 0);
    assert_eq!(m.total_allocated, 1);
    let amap = m.maps[0].alloc_map();
    assert_eq!(amap, amap_before, "no state movement");

    // Exactly the four sites, each latched once; the remove_managed
    // guards were never reached in this binary.
    assert_eq!(irq_matrix::warn_trips(), 4);
    assert!(irq_matrix::warn_latched(warn_site::ASSIGN_OUT_OF_RANGE));
    assert!(irq_matrix::warn_latched(warn_site::ASSIGN_ALREADY_MARKED));
    assert!(irq_matrix::warn_latched(warn_site::FREE_OUT_OF_RANGE));
    assert!(irq_matrix::warn_latched(warn_site::FREE_NOT_ALLOCATED));
    assert!(!irq_matrix::warn_latched(
        warn_site::REMOVE_MANAGED_NO_MANAGED
    ));
    assert!(!irq_matrix::warn_latched(warn_site::REMOVE_MANAGED_NO_FREE));
    assert_eq!(irq_matrix::reserve_overruns(), 0);
}
