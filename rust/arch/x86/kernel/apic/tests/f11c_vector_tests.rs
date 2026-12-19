// SPDX-License-Identifier: GPL-2.0-only
//! F.11c — host cells for the FIRST real vector (re)allocation on
//! the golden family: `x86_vector_activate_reserved` (the
//! setup_IO_APIC realloc descs' first-action activate — the i8042
//! port requests for IRQ 1/12, vector.c:461-482 → :405-422 →
//! :287-315 → :240-269 → `chip_data_update` :150-193). The starting
//! state is the era-2 ground truth REBUILT from the frozen
//! `boot_scenarios.txt` corpus prefix plus the crate's own
//! `x86_vector_alloc_legacy` loop (the `f7b_live2_tests` replay), so
//! the matrix geometry the allocation runs against is the
//! oracle-anchored one, not a hand-composed fixture. The free-side
//! pair (`x86_vector_deactivate` :381-403 = `clear_irq_vector` +
//! `reserve_irq_vector_locked`, the aux-test request→free→request
//! cycle) is exercised here too: `matrix_alloc_area` restarts its
//! scan at `alloc_start` every call (the corpus' documented "free +
//! exact reuse" behavior), so the re-request lands the SAME vector.
use std::path::Path;

use apic::vector::*;
use irq_matrix::{Cpumask, IrqMatrix, MatrixError};
use x86_irq::{VectorTable, VECTOR_SHUTDOWN};

const CPUS: usize = 4;
const WORDS: usize = 256 / 64;

fn scenarios_path() -> Option<String> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../tools/oracle/irq-matrix/out/boot_scenarios.txt"
    );
    if Path::new(p).exists() {
        Some(p.to_string())
    } else {
        None
    }
}

/// The boot prefix + the era-2 `setup_IO_APIC_irqs` vector loop —
/// the same replay as `f7b_live2_tests::era2_setup_io_apic_irqs_
/// replays_through_the_crate`, ending at the frozen folds (allocated
/// 1, available 200, reserved 14, AMAP bit 0x30 only). `None` when
/// the corpus fixture is absent (the caller SKIPs).
fn era2_state() -> Option<(IrqMatrix<CPUS, WORDS>, [ApicChipData; 16], VectorTable)> {
    let path = scenarios_path()?;
    let mut m = IrqMatrix::<CPUS, WORDS>::new(256, 0x20, 0xeb);
    let text = std::fs::read_to_string(&path).unwrap();
    for line in text.lines() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let mut it = line.split_whitespace();
        match it.next().unwrap() {
            "cpus" => {
                let n: usize = it.next().unwrap().parse().unwrap();
                assert_eq!(n, CPUS);
            }
            "alloc_matrix" => (),
            "assign_system" => {
                let v: usize = it.next().unwrap().parse().unwrap();
                let replace = it.next().unwrap_or("replace=0") == "replace=1";
                m.assign_system(0, v, replace);
            }
            "online" => m.online(0),
            "assign" => {
                let v: usize = it.next().unwrap().parse().unwrap();
                m.assign(0, v);
            }
            "free" | "reserve" | "dump" => (),
            op => panic!("unexpected boot-scenario op {op:?}"),
        }
    }
    assert_eq!(m.allocated(0), 15);
    assert_eq!(m.reserved(), 0);

    let mut vtable = VectorTable::new();
    let mut apicds = [ApicChipData::new(); 16];
    let mut can_reserve = [false; 16];
    let pins: [u8; 15] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    for &pin in &pins {
        let virq = if pin == 2 { 0 } else { u32::from(pin) };
        let activated = virq == 0;
        x86_vector_alloc_legacy(
            virq,
            activated,
            &mut apicds[virq as usize],
            &mut can_reserve[virq as usize],
            &mut m,
            &mut vtable,
        );
    }
    // The era-2 folds (the f7b gate geometry).
    assert_eq!(m.reserved(), 14);
    assert_eq!(m.total_allocated, 1);
    assert_eq!(m.allocated(0), 1);
    Some((m, apicds, vtable))
}

/// The deterministic pick: `matrix_alloc_area`'s
/// `bitmap_find_next_zero_area(system | managed | alloc_map)` from
/// `alloc_start` — recomputed FROM THE STATE, so the test pins the
/// outcome against the era-2-anchored maps, not a hand-picked value.
fn first_free(m: &IrqMatrix<CPUS, WORDS>) -> usize {
    for v in 0x20..0xeb {
        let in_alloc = m.maps[0].alloc_map()[v / 64] >> (v % 64) & 1 != 0;
        let in_sys = m.system_map()[v / 64] >> (v % 64) & 1 != 0;
        let in_mgmt = m.maps[0].managed_map()[v / 64] >> (v % 64) & 1 != 0;
        if !in_alloc && !in_sys && !in_mgmt {
            return v;
        }
    }
    panic!("no free vector below alloc_end");
}

/// Geometry guard: with the era-2 maps the first free vector sits
/// BELOW the 0x30 legacy prefill (the 0x21-0x2f run is free) — this
/// is why the cycle's exact reuse is stable and why no `vector_irq`
/// legacy slot ever receives a reallocation write in this era.
#[test]
fn era2_first_free_is_below_the_legacy_run() {
    let Some((m, _, _)) = era2_state() else {
        eprintln!("SKIP: boot_scenarios.txt absent — run tools/oracle/irq-matrix/run.sh");
        return;
    };
    let v = first_free(&m);
    assert!(
        v < 0x30,
        "the first free vector is 0x{v:x} — expected below the 0x30 legacy prefill"
    );
}

/// The golden-era request leg for desc 1 and desc 12: each takes the
/// `activate_reserved` arm (can_reserve + has_reserved, reserve =
/// false), lands the deterministic first-free vector with the FULL
/// `chip_data_update` state set (vector/cpu/hw cfg, the `vector_irq`
/// slot write, `has_reserved` cleared), and moves exactly one global
/// reservation into the allocation. Desc 0 (PINNED, never reserved)
/// is the loud dispatch-gate rejection.
#[test]
fn activate_reserved_lands_the_first_real_allocations() {
    let Some((mut m, mut apicds, mut vtable)) = era2_state() else {
        eprintln!("SKIP: boot_scenarios.txt absent — run tools/oracle/irq-matrix/run.sh");
        return;
    };

    // The pinned desc is NOT this shape: dispatch gate rejects.
    assert_eq!(
        x86_vector_activate_reserved(0, &mut apicds[0], &mut m, &mut vtable),
        Err(MatrixError::Invalid)
    );

    for virq in [1u32, 12] {
        let want = first_free(&m);
        // The pick's slot must be UNUSED/SHUTDOWN-marked — the
        // chip_data_update BUG_ON premise.
        let slot_pre = vtable.get(want);
        assert!(slot_pre < 0, "slot 0x{want:x} pre-state {slot_pre}");

        let (alloc_b, resv_b, avail_b) = (m.allocated(0), m.reserved(), m.available(0, false));
        let v = x86_vector_activate_reserved(virq, &mut apicds[virq as usize], &mut m, &mut vtable)
            .expect("activate_reserved");
        assert_eq!(v, want, "deterministic first-free pick");

        let a = apicds[virq as usize];
        assert_eq!(a.vector, want);
        assert_eq!(a.cpu, 0);
        assert_eq!(a.hw_cfg_vector, want, "apic_update_irq_cfg");
        assert_eq!(a.hw_cfg_dest_apicid, 0, "calc_dest_apicid(cpu0)");
        assert!(a.can_reserve, "IRQD_CAN_RESERVE set → stays");
        assert!(!a.has_reserved, "activate_reserved :412 clears");

        assert_eq!(vtable.get(want), virq as i16, "vector_irq slot write :191");
        assert_eq!(m.allocated(0), alloc_b + 1);
        assert_eq!(m.reserved(), resv_b - 1, "the reserved bookkeeping");
        assert_eq!(m.available(0, false), avail_b - 1);
    }

    // A second activate on an ALREADY-activated desc (has_reserved
    // gone) is the dispatch gate again — the payload's request path
    // never runs it twice without the free cycle below.
    assert_eq!(
        x86_vector_activate_reserved(1, &mut apicds[1], &mut m, &mut vtable),
        Err(MatrixError::Invalid)
    );
}

/// The aux-test request→free→request cycle on desc 12 (the
/// `i8042_setup_aux` delivery test): the free-side
/// `x86_vector_deactivate` (:381-403 — the can_reserve arm is
/// `clear_irq_vector` + `reserve_irq_vector_locked`) releases the
/// vector, re-reserves globally, restores the MANAGED_SHUTDOWN hw
/// config and SHUTDOWN-marks the slot; the re-request lands the
/// SAME vector ("free + exact reuse", the corpus-documented
/// `matrix_alloc_area` restart-at-`alloc_start` behavior — the
/// vector the i8042 AUX ISR finally runs on is the one the delivery
/// test used).
#[test]
fn free_cycle_reuses_the_released_vector() {
    let Some((mut m, mut apicds, mut vtable)) = era2_state() else {
        eprintln!("SKIP: boot_scenarios.txt absent — run tools/oracle/irq-matrix/run.sh");
        return;
    };

    let v1 = x86_vector_activate_reserved(12, &mut apicds[12], &mut m, &mut vtable).unwrap();

    // x86_vector_deactivate (:381-403): the (!managed &&
    // !can_reserve) early return is FALSE (can_reserve), the
    // has_reserved return is FALSE (consumed at activate) →
    // clear_irq_vector + reserve_irq_vector_locked.
    let (alloc_b, resv_b) = (m.allocated(0), m.reserved());
    clear_irq_vector(&mut apicds[12], &mut m, &mut vtable);
    let mut can_reserve = true; // IRQD_CAN_RESERVE (set at alloc era)
    reserve_irq_vector_locked(&mut apicds[12], &mut can_reserve, &mut m);

    assert_eq!(apicds[12].vector, 0);
    assert_eq!(apicds[12].hw_cfg_vector, MANAGED_IRQ_SHUTDOWN_VECTOR);
    assert!(apicds[12].has_reserved, "re-reserved for the next activate");
    assert_eq!(vtable.get(v1), VECTOR_SHUTDOWN, "the :365 SHUTDOWN mark");
    assert_eq!(m.allocated(0), alloc_b - 1);
    assert_eq!(m.reserved(), resv_b + 1);

    // The re-request (the real `i8042_interrupt` action): the freed
    // bit is the lowest free again → exact reuse.
    let v2 = x86_vector_activate_reserved(12, &mut apicds[12], &mut m, &mut vtable).unwrap();
    assert_eq!(v2, v1, "free + exact reuse (matrix.c scan restart)");
    assert_eq!(vtable.get(v2), 12);

    // The slot-shape rejection arm (the `BUG_ON` model — C BUGs
    // after the allocation, so no fold is claimed): a live FOREIGN
    // desc at the pick must NEVER be overwritten.
    let want4 = first_free(&m);
    vtable.install(want4, 3); // impossible boot state, loud here
    assert_eq!(
        x86_vector_activate_reserved(4, &mut apicds[4], &mut m, &mut vtable),
        Err(MatrixError::NoSpace),
        "chip_data_update BUG_ON arm → NoSpace (payload sentinel)"
    );
    assert_eq!(vtable.get(want4), 3, "the foreign slot is NOT overwritten");
}

/// The empty-mask probe: `assign_irq_vector_any_locked` attempt 1's
/// `-EINVAL` with zero state change (matrix.c is_empty gate — the
/// era-2 FEXPR geometry the reserved arm replays).
#[test]
fn empty_mask_produces_invalid() {
    let mut m = IrqMatrix::<CPUS, WORDS>::new(256, 0x20, 0xeb);
    m.online(0);
    m.reserve();
    let empty = Cpumask::<WORDS>::new();
    let res = m.alloc(&empty, true);
    assert!(matches!(res, Err(MatrixError::Invalid)));
    assert_eq!(m.total_allocated, 0);
    assert_eq!(m.reserved(), 1, "the refusal decrements nothing");
}
