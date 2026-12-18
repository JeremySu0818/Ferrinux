// SPDX-License-Identifier: GPL-2.0-only
//! M-B.7c Rust side of the initrd-relocate differential: parses the
//! SHARED scenario corpus (tools/oracle/initrd-relocate/scenarios.txt)
//! and runs every scenario through the memblock crate's allocation
//! primitives + a clearly-labeled mirror of the frozen
//! reserve_initrd/relocate_initrd control flow, emitting the canonical
//! dump that the C oracle (tools/oracle/initrd-relocate/) must match
//! byte-for-byte (run.sh diffs them).
//!
//! DESIGN BOUNDARY (design note docs/design/x86-memory-slice.md §3.6):
//! the flow mirror below mirrors the FROZEN C control flow (citations
//! inline) on top of the crate primitives; the PAYLOAD's inline branch
//! (kernel-x86-64/src/main.rs, mb5c_memory_accounting) is the same
//! transcription reviewed against the same citations — the mirror-vs-
//! payload layering residual is recorded (trigger: a boot-reachable
//! hard-path scenario, e.g. the custom-loader unit; the easy path is
//! boot-gated by the M-B.6c/M-B.7b regression runs). The algorithms
//! themselves are the crate's (differentially verified by the alloc
//! tests + this corpus).
//!
//! Recorded model decisions (design §3.6): mapped predicate over the
//! memory list (decision 1), allocation bound = highest region end
//! (decision 2), copy = success (decision 4), panic = canonical message
//! record (decision 5 — the payload's actual emission is the
//! FERRINUX-PANIC-MODEL marker; the dump compares the canonical
//! decision record on both sides).

use memblock::{
    alloc::{alloc_range, highest_region_end, phys_free, range_is_mapped_model},
    pfn_down, RegionList, PAGE_SIZE,
};
use std::env;
use std::fs;

// ---------------------------------------------------------------------------
// Corpus parsing (grammar: scenarios.txt header; the C harness
// oracle_main.c is authoritative for the semantics).
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Scenario {
    name: String,
    loader: u64, // default 0xB0 = QEMU's loader byte (setup.S:35)
    r_lines: Vec<(u64, u64)>,
    m_lines: Vec<(u64, u64)>,
    image: u64,
    size: u64,
    ext_image: u64,
    ext_size: u64,
    phys_start: u64,
    phys_size: u64,
}

fn parse_num(s: &str) -> u64 {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).unwrap_or_else(|e| panic!("bad hex {s}: {e}"))
    } else {
        s.parse().unwrap_or_else(|e| panic!("bad decimal {s}: {e}"))
    }
}

fn parse_scenarios(path: &str) -> Vec<Scenario> {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("read {path}: {e}"));
    let mut out = Vec::new();
    let mut cur: Option<Scenario> = None;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let tag = line.as_bytes()[0] as char;
        let args = line[1..].trim_start();
        match tag {
            'S' => {
                if let Some(sc) = cur.take() {
                    out.push(sc);
                }
                let mut it = args.split_whitespace();
                let name = it.next().unwrap_or_else(|| panic!("S without name: {line}"));
                let kind = it.next().unwrap_or_else(|| panic!("S without kind: {line}"));
                assert_eq!(kind, "initrd", "unknown kind: {line}");
                let mut sc = Scenario::default();
                sc.name = name.to_string();
                sc.loader = 0xB0;
                cur = Some(sc);
            }
            'L' => cur.as_mut().unwrap().loader = parse_num(args),
            'M' => {
                let mut it = args.split_whitespace();
                let a = parse_num(it.next().expect("M addr"));
                let s = parse_num(it.next().expect("M size"));
                cur.as_mut().unwrap().m_lines.push((a, s));
            }
            'R' => {
                let mut it = args.split_whitespace();
                let a = parse_num(it.next().expect("R addr"));
                let s = parse_num(it.next().expect("R size"));
                cur.as_mut().unwrap().r_lines.push((a, s));
            }
            'I' => {
                let mut it = args.split_whitespace();
                let sc = cur.as_mut().unwrap();
                sc.image = parse_num(it.next().expect("I image"));
                sc.size = parse_num(it.next().expect("I size"));
            }
            'X' => {
                let mut it = args.split_whitespace();
                let sc = cur.as_mut().unwrap();
                sc.ext_image = parse_num(it.next().expect("X ext_image"));
                sc.ext_size = parse_num(it.next().expect("X ext_size"));
            }
            'P' => {
                let mut it = args.split_whitespace();
                let sc = cur.as_mut().unwrap();
                sc.phys_start = parse_num(it.next().expect("P start"));
                sc.phys_size = parse_num(it.next().expect("P size"));
            }
            other => panic!("unknown tag {other}: {line}"),
        }
    }
    if let Some(sc) = cur.take() {
        out.push(sc);
    }
    out
}

// ---------------------------------------------------------------------------
// The frozen-flow mirror (citations = the frozen lines; the crate
// primitives carry the algorithms).
// ---------------------------------------------------------------------------

/// `get_ramdisk_image` mirror (setup.c:296-306): the hdr u32 field ORed
/// with ext << 32; the phys_initrd_* fallback when the result is 0. The
/// u32 masks mirror the C harness's field casts (hdr.ramdisk_image is a
/// u32 zeropage field).
fn get_ramdisk_image(sc: &Scenario) -> u64 {
    let image = (sc.image as u32 as u64) | ((sc.ext_image as u32 as u64) << 32);
    if image == 0 {
        sc.phys_start
    } else {
        image
    }
}

/// `get_ramdisk_size` mirror (setup.c:307-317).
fn get_ramdisk_size(sc: &Scenario) -> u64 {
    let size = (sc.size as u32 as u64) | ((sc.ext_size as u32 as u64) << 32);
    if size == 0 {
        sc.phys_size
    } else {
        size
    }
}

/// `PAGE_ALIGN` (include/linux/mm.h:225 + the ALIGN chain) — wrapping
/// arithmetic mirrors the C unsigned-long behavior (the corpus avoids
/// overflow).
fn page_align(x: u64) -> u64 {
    x.wrapping_add(4095) & !4095
}

/// `%#010llx` mirror — transcribed from the payload's ConsoleOut
/// (kernel-x86-64/src/main.rs hash010llx/hex): "0x" + zero-padded
/// lowercase hex, minimum total width 10 (>= 8 digits); wider values
/// print all their digits. The C oracle side uses the real glibc printf
/// with the kernel's format strings — the differential IS the check.
fn hash010llx(v: u64) -> String {
    let mut nd = 1usize;
    let mut x = v >> 4;
    while x != 0 {
        nd += 1;
        x >>= 4;
    }
    let digits = if nd < 8 { 8 } else { nd };
    format!("0x{:0width$x}", v, width = digits)
}

/// `early_reserve_initrd` mirror (setup.c:349-361): the guard
/// (:356-358) then the reserve_kern extent (:360).
fn early_reserve_initrd_mirror(sc: &Scenario, reserved: &mut RegionList) {
    let image = get_ramdisk_image(sc);
    let size = get_ramdisk_size(sc);
    let end = page_align(image.wrapping_add(size));
    if sc.loader == 0 || image == 0 || size == 0 {
        return;
    }
    let _ = reserved.add(image, end - image);
}

/// `reserve_initrd` mirror (setup.c:363-390) including the
/// `relocate_initrd` branch (setup.c:319-347). Returns true if the
/// panic decision fired (the baseline's panic does not return; the
/// scenario ends after the dump).
fn reserve_initrd_mirror(
    sc: &Scenario,
    memory: &RegionList,
    reserved: &mut RegionList,
    emit: &mut dyn FnMut(String),
    panic_out: &mut dyn FnMut(String),
) -> bool {
    let image = get_ramdisk_image(sc);
    let size = get_ramdisk_size(sc);
    let end = page_align(image.wrapping_add(size));

    // guard (setup.c:370-372)
    if sc.loader == 0 || image == 0 || size == 0 {
        return false;
    }

    // "RAMDISK:" line (setup.c:376-377)
    emit(format!(
        "RAMDISK: [mem {}-{}]",
        hash010llx(image),
        hash010llx(end - 1)
    ));

    // mapped check (setup.c:379-380; decision-1 model over the memory
    // list — the direct map covers the RAM regions)
    if range_is_mapped_model(memory, pfn_down(image), pfn_down(end)) {
        // easy case (setup.c:381-385): initrd_start/end are virtual
        // addresses — not observable in this slice (the dump carries
        // physical addresses + printed lines only); recorded.
        return false;
    }

    // relocate_initrd (setup.c:319-347)
    let area_size = page_align(size); // :324
    // decision-2 model: PFN_PHYS(max_pfn_mapped) = the highest region
    // end (init.c:510 code-authoritative; setup.c:64-65 comment stale).
    let bound = highest_region_end(memory);
    let relocated = alloc_range(memory, reserved, area_size, PAGE_SIZE, 0, bound);
    if relocated == 0 {
        // panic decision (setup.c:330-332) — canonical message record
        // (decision 5).
        panic_out(format!(
            "Cannot find place for new RAMDISK of size {}\n",
            size
        ));
        return true;
    }
    // copy_from_early_mem (setup.c:339): success model (decision 4).
    // Print order = baseline: Allocated (:336-337) before the copy,
    // Move (:343-346) after.
    emit(format!(
        "Allocated new RAMDISK: [mem {}-{}]",
        hash010llx(relocated),
        hash010llx(relocated.wrapping_add(size) - 1)
    ));
    emit(format!(
        "Move RAMDISK from [mem {}-{}] to [mem {}-{}]",
        hash010llx(image),
        hash010llx(image.wrapping_add(size) - 1),
        hash010llx(relocated),
        hash010llx(relocated.wrapping_add(size) - 1)
    ));
    // memblock_phys_free of the OLD reservation (setup.c:389; memblock.c:
    // 988-1005 early-boot branch).
    phys_free(reserved, image, end - image);
    false
}

fn run_scenario(sc: &Scenario) -> String {
    let mut memory = RegionList::new();
    let mut reserved = RegionList::new();

    // R lines: memblock_reserve (the corpus order: reserved BEFORE
    // early_reserve_initrd — the baseline's 64K-low setup.c:819 precedes
    // :821; the union result is order-independent).
    for &(a, s) in &sc.r_lines {
        let _ = reserved.add(a, s);
    }
    early_reserve_initrd_mirror(sc, &mut reserved);
    // M lines: the ingestion results (memblock_add).
    for &(a, s) in &sc.m_lines {
        let _ = memory.add(a, s);
    }

    let mut out = String::new();
    out.push_str(&format!("S {}\n", sc.name));
    let mut lines: Vec<String> = Vec::new();
    let mut panic_msg: Option<String> = None;
    let panicked = reserve_initrd_mirror(
        sc,
        &memory,
        &mut reserved,
        &mut |s| lines.push(s),
        &mut |s| panic_msg = Some(s),
    );
    assert!(!panicked || panic_msg.is_some(), "panic decision without message");
    for l in &lines {
        out.push_str(&format!("L {}\n", l.trim_end_matches('\n')));
    }
    if let Some(p) = panic_msg {
        out.push_str(&format!("P {}\n", p.trim_end_matches('\n')));
    }
    // List records: baseline-tracked total_size + the lists as-is (the
    // RegionList is sorted/disjoint/minimal — already the union form the
    // C side interval-merges to; design boundary in the module doc).
    out.push_str(&format!("MEM {}\n", memory.total_size()));
    for r in memory.iter() {
        out.push_str(&format!("MEMREG {} {}\n", r.base, r.size));
    }
    out.push_str(&format!("RSV {}\n", reserved.total_size()));
    for r in reserved.iter() {
        out.push_str(&format!("RSVREG {} {}\n", r.base, r.size));
    }
    out
}

#[test]
fn scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tools/oracle/initrd-relocate/scenarios.txt"
    );
    let scenarios = parse_scenarios(path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");

    let mut dump = String::new();
    for sc in &scenarios {
        dump.push_str(&run_scenario(sc));
    }

    // Sanity assertions independent of the oracle:
    // - the golden easy path must reproduce the BOOT-CAPTURED RAMDISK
    //   line verbatim (tests/golden/reference-defconfig-boot.log line
    //   36: "[    0.018601] RAMDISK: [mem 0x7ffcf000-0x7ffcffff]") and
    //   must NOT emit the relocate prints.
    let golden = scenarios
        .iter()
        .find(|s| s.name == "golden-easy-2048")
        .expect("golden-easy-2048 scenario");
    let d = run_scenario(golden);
    assert!(
        d.contains("L RAMDISK: [mem 0x7ffcf000-0x7ffcffff]\n"),
        "golden RAMDISK line missing: {d}"
    );
    assert!(
        !d.contains("Allocated new RAMDISK") && !d.contains("Move RAMDISK"),
        "easy path must not relocate: {d}"
    );
    // - the zero-padding formatter path (glibc %#010llx semantics: the
    //   C oracle side uses the real printf; this pins the mirror).
    let padded = scenarios
        .iter()
        .find(|s| s.name == "easy-padded-small")
        .expect("easy-padded-small scenario");
    let d = run_scenario(padded);
    assert!(
        d.contains("L RAMDISK: [mem 0x00002000-0x00002fff]\n"),
        "padded RAMDISK line missing: {d}"
    );
    // - the panic decision record (canonical message, decision 5).
    let noroom = scenarios
        .iter()
        .find(|s| s.name == "hard-no-room")
        .expect("hard-no-room scenario");
    let d = run_scenario(noroom);
    assert!(
        d.contains("P Cannot find place for new RAMDISK of size 8192\n"),
        "panic record missing: {d}"
    );
    // - the top-down relocation structure: exactly the three prints, and
    //   the hand-derived candidate 0x7ffdd000 (= round_down(0x7ffdf000 -
    //   0x2000, PAGE_SIZE) over the top free range [0x122000,
    //   0x7ffdf000)) — the differential itself is the check; this pins
    //   the hand derivation.
    let top = scenarios
        .iter()
        .find(|s| s.name == "hard-relocate-top")
        .expect("hard-relocate-top scenario");
    let d = run_scenario(top);
    assert_eq!(
        d.lines().filter(|l| l.starts_with("L ")).count(),
        3,
        "relocate scenario must print exactly 3 lines: {d}"
    );
    assert!(
        d.contains("0x7ffdd000"),
        "hand-derived relocation candidate missing: {d}"
    );

    if let Ok(p) = env::var("FERRINUX_MEMBLOCK_DUMP") {
        fs::write(&p, dump).unwrap_or_else(|e| panic!("write dump {}: {}", p, e));
    }
}