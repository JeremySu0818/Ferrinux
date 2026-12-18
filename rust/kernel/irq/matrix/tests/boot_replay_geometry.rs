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
            "dump" => dump_seen += 1,
            op => panic!("unexpected boot-scenario op {op:?}"),
        }
    }
    assert!(configured, "corpus never configured the matrix");
    assert_eq!(dump_seen, 1);

    // The oracle-proven boot geometry (scenarios.txt header +
    // run.sh DIFF-PASS dumps): 15 legacy assigns at 0x30..0x3f minus
    // the 0x32 cascade, systembits_inalloc = 2 (0x32 cascade + 0x80
    // ia32 — the only system bits inside [0x20, FIRST_SYSTEM_VECTOR)),
    // 15 ISA-pin reserves, available 203 - 2 - 15 = 186.
    assert_eq!(m.systembits_inalloc, 2);
    assert_eq!(m.allocated(0), 15);
    assert_eq!(m.reserved(), 15);
    assert_eq!(m.available(0, false), 186);
    // The allocation map (per-cpu cpumap, cpu 0 — the oracle's AMAP
    // line): 0x30..0x3f minus 0x32 (word 0).
    assert_eq!(m.maps[0].alloc_map()[0], 0xFFFB_0000_0000_0000);
    // The cascade bit is SYSTEM-marked but NOT allocated. (0x32
    // falls in word 0, bit 50 of the 256-bit vector space.)
    assert!(m.system_map()[0] >> 50 & 1 == 1); // bit 0x32
    assert_eq!(m.maps[0].alloc_map()[0] >> 50 & 1, 0); // bit 0x32
}
