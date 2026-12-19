// SPDX-License-Identifier: GPL-2.0
//! F.7b-LIVE — the BOOT-REPLAY geometry the payload's live matrix
//! must reach. The op sequence is PARSED from the generated
//! `tools/oracle/irq-matrix/out/boot_scenarios.txt` (the same corpus
//! input the C oracle and the full-file differential replay — so the
//! constants this test pins are the oracle-proven ones, and the
//! payload's live boot gates compare against them).
//!
//! The test asserts the state at the boot-replay family's own `dump`
//! point: the state `lapic_assign_system_vectors()` + the ISA-pin
//! vector reservations leave behind before `check_timer` prints.

use irq_matrix::IrqMatrix;

const CPUS: usize = 4;
const WORDS: usize = 256 / 64;

fn scenarios_path() -> Option<String> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../tools/oracle/irq-matrix/out/boot_scenarios.txt"
    );
    if std::path::Path::new(p).exists() {
        Some(p.to_string())
    } else {
        None
    }
}

#[test]
fn boot_replay_geometry_matches_the_corpus() {
    let Some(path) = scenarios_path() else {
        eprintln!(
            "SKIP: tools/oracle/irq-matrix/out/boot_scenarios.txt absent — \
             run tools/oracle/irq-matrix/run.sh first"
        );
        return;
    };
    let text = std::fs::read_to_string(&path).unwrap();

    let mut m = IrqMatrix::<CPUS, WORDS>::new(256, 0x20, 0xeb);
    let mut configured = false;
    let mut dump_seen = 0;
    for line in text.lines() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let mut it = line.split_whitespace();
        match it.next().unwrap() {
            "cpus" => {
                let n: usize = it.next().unwrap().parse().unwrap();
                assert_eq!(n, CPUS, "corpus cpus vs const-generic CPUS");
            }
            "alloc_matrix" => {
                let bits: usize = it.next().unwrap().parse().unwrap();
                let start: usize = it.next().unwrap().parse().unwrap();
                let end: usize = it.next().unwrap().parse().unwrap();
                assert_eq!((bits, start, end), (256, 0x20, 0xeb));
                configured = true;
            }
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
            "reserve" => m.reserve(),
            "free" => {
                let v: usize = it.next().unwrap().parse().unwrap();
                let c: usize = it.next().unwrap().parse().unwrap();
                m.free(c, v, false);
            }
            "dump" => dump_seen += 1,
            op => panic!("unexpected boot-scenario op {op:?}"),
        }
    }
    assert!(configured, "corpus never configured the matrix");
    assert_eq!(dump_seen, 1);

    // The oracle-proven boot geometry — F.7b-live-2 RE-ANCHORED to
    // the instrumented-reference experiment
    // (docs/evidence/f7b-live2-era2-experiment-20261219/: the golden
    // "..TIMER"-print state, post_traps fold line). Era 1 (lapic_
    // assign_system_vectors): 15 legacy assigns at 0x30..0x3f minus
    // the 0x32 cascade, systembits_inalloc = 2, allocated 15. Era 2
    // (the REAL setup_IO_APIC_irqs chain over the 16-entry SeaBIOS
    // MP table): virq0 PINNED at 0x30 (no op); the fourteen identity
    // pins each FREE their pre-assigned legacy vector then hold a
    // global reservation; init_IO_APIC_traps is a NO-OP (every
    // reserved cfg carries hw_irq_cfg.vector =
    // MANAGED_IRQ_SHUTDOWN_VECTOR = 0xEF, so the !cfg->vector gate is
    // false — FEXPR showed zero make_8259A_irq /
    // lapic_assign_legacy_vector; the pre-experiment model's
    // replace=1 leg would have BUG_ON'd in the frozen C).
    assert_eq!(m.systembits_inalloc, 2);
    assert_eq!(m.allocated(0), 1);
    assert_eq!(m.reserved(), 14);
    assert_eq!(m.available(0, false), 200);
    // The allocation map (per-cpu cpumap, cpu 0 — the oracle's AMAP
    // line): ONLY 0x30 (the pinned timer vector) survives era 2:
    // word0 = 0x0001_0000_0000_0000 (bit 48).
    assert_eq!(m.maps[0].alloc_map()[0], 0x0001_0000_0000_0000);
    // The cascade bit is SYSTEM-marked but NOT allocated. (0x32
    // falls in word 0, bit 50 of the 256-bit vector space.)
    assert!(m.system_map()[0] >> 50 & 1 == 1); // bit 0x32
    assert_eq!(m.maps[0].alloc_map()[0] >> 50 & 1, 0); // bit 0x32

    // F.7b-live-2 era state: the fourteen released legacy vectors
    // carry NEITHER the alloc bit nor the SYSTEM bit (free only ever
    // clears alloc; traps never fired to set SYSTEM).
    for irq in [1u8, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15] {
        let bit = 0x30 + irq as usize;
        assert_eq!(m.maps[0].alloc_map()[0] >> bit & 1, 0, "alloc 0x{bit:02x}");
        assert_eq!(m.system_map()[0] >> bit & 1, 0, "sys bit 0x{bit:02x}");
    }
    // The pinned timer vector keeps its alloc bit (inherited from
    // era-1's pre-assignment, owned by virq0's apicd).
    assert_eq!(m.maps[0].alloc_map()[0] >> 0x30 & 1, 1);
    assert_eq!(m.system_map()[0] >> 0x30 & 1, 0);
}
