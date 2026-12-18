// SPDX-License-Identifier: GPL-2.0-only
//! M-B.8 reservation-flows oracle differential (Rust side): parses the
//! SHARED scenario corpus (tools/oracle/reservation-flows/scenarios.txt)
//! and runs every scenario through the memblock crate's region list + a
//! clearly-labeled mirror of the four setup.c reservation flows
//! (design docs/design/x86-memory-slice.md §3.7), emitting the canonical
//! dump that the C oracle (tools/oracle/reservation-flows/) must match
//! byte-for-byte (run.sh diffs them).
//!
//! DESIGN BOUNDARY (design §3.7): the flow mirror below mirrors the
//! FROZEN C control flow (citations inline) on top of the crate
//! primitives; the PAYLOAD's inline flows (kernel-x86-64/src/main.rs,
//! mb8_reserve_setup_data / mb8_reserve_bios_regions / mb8_trim_snb_memory
//! + the recorded reserve_brk no-op — decision D4) are the same
//! transcription reviewed against the same citations — the
//! mirror-vs-payload layering residual is recorded (initrd-oracle
//! precedent; trigger: any future edit to either side without the
//! other; the boot-level regression + probe captures pin the payload on
//! the QEMU facts). The algorithms themselves are the crate's
//! (differentially verified by the M-B.5c/M-B.7 legs + this corpus).
//!
//! The brk mirror transcribes the fragment's guard faithfully; the
//! corpus keeps the globals EQUAL (the slice state — D4: the payload
//! has no brk mechanism, so the guard's no-op is the differentiable
//! behavior; the unequal case is out-of-corpus, recorded).

use memblock::RegionList;
use std::env;
use std::fs;

// ---------------------------------------------------------------------------
// Corpus parsing (grammar: scenarios.txt header; the C harness
// oracle_main.c is authoritative for the semantics).
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct DEntry {
    addr: u64,
    next: u64,
    dtype: u32,
    len: u64,
    has_ind: bool,
    ind_type: u32,
    ind_len: u64,
    ind_addr: u64,
}

#[derive(Default)]
struct Scenario {
    name: String,
    // E (defaults = the QEMU facts: 0 639 0x9fc0 0x8086 0x10d3 1)
    subarch: u32,
    bios_kb: u64,
    ebda_seg: u64,
    pci_vendor: u64,
    pci_device: u64,
    early_pci: i32,
    head: u64,
    brk_start: u64,
    brk_end: u64,
    b_lines: Vec<(u64, u64)>,
    d_entries: Vec<DEntry>,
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
                assert_eq!(kind, "flows", "unknown kind: {line}");
                cur = Some(Scenario {
                    name: name.to_string(),
                    subarch: 0,
                    bios_kb: 639,
                    ebda_seg: 0x9fc0,
                    pci_vendor: 0x8086,
                    pci_device: 0x10d3,
                    early_pci: 1,
                    ..Default::default()
                });
            }
            'E' => {
                let mut it = args.split_whitespace();
                let sc = cur.as_mut().unwrap();
                sc.subarch = parse_num(it.next().expect("E subarch")) as u32;
                sc.bios_kb = parse_num(it.next().expect("E bios_kb"));
                sc.ebda_seg = parse_num(it.next().expect("E ebda_seg"));
                sc.pci_vendor = parse_num(it.next().expect("E pci_vendor"));
                sc.pci_device = parse_num(it.next().expect("E pci_device"));
                sc.early_pci = parse_num(it.next().expect("E early_pci")) as i32;
            }
            'B' => {
                let mut it = args.split_whitespace();
                let a = parse_num(it.next().expect("B addr"));
                let s = parse_num(it.next().expect("B size"));
                cur.as_mut().unwrap().b_lines.push((a, s));
            }
            'D' => {
                let mut it = args.split_whitespace();
                let sc = cur.as_mut().unwrap();
                let e = DEntry {
                    addr: parse_num(it.next().expect("D addr")),
                    next: parse_num(it.next().expect("D next")),
                    dtype: parse_num(it.next().expect("D type")) as u32,
                    len: parse_num(it.next().expect("D len")),
                    has_ind: false,
                    ind_type: 0,
                    ind_len: 0,
                    ind_addr: 0,
                };
                // optional indirect fields (the C harness: a 5th token
                // switches the ind fields on)
                let rest: Vec<&str> = it.collect();
                if !rest.is_empty() {
                    assert_eq!(rest.len(), 3, "D line ind fields: {line}");
                    let mut e = e;
                    e.has_ind = true;
                    e.ind_type = parse_num(rest[0]) as u32;
                    e.ind_len = parse_num(rest[1]);
                    e.ind_addr = parse_num(rest[2]);
                    sc.d_entries.push(e);
                } else {
                    sc.d_entries.push(e);
                }
            }
            'H' => cur.as_mut().unwrap().head = parse_num(args),
            'K' => {
                let mut it = args.split_whitespace();
                let sc = cur.as_mut().unwrap();
                sc.brk_start = parse_num(it.next().expect("K start"));
                sc.brk_end = parse_num(it.next().expect("K end"));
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
// primitives carry the list algorithms).
// ---------------------------------------------------------------------------

const SETUP_INDIRECT: u32 = 1 << 31; // uapi/asm/setup_data.h:22

/// snb_ids — setup.c:688-696 (verbatim).
const SNB_IDS: [u16; 7] = [
    0x0102, 0x0112, 0x0122, 0x0106, 0x0116, 0x0126, 0x010a,
];

/// bad_pages — setup.c:721-727 (verbatim).
const SNB_BAD_PAGES: [u64; 5] = [
    0x20050000,
    0x20110000,
    0x20130000,
    0x20138000,
    0x40004000,
];

/// The quirks gate transcription (platform-quirks.c:14-19: default 0;
/// X86_SUBARCH_PC (= 0, bootparam.h:205) → 1; every other subarch
/// leaves it 0). The C side runs the REAL fragment; this is the
/// equivalent predicate for all subarch values.
fn bios_gate(subarch: u32) -> bool {
    subarch == 0
}

/// snb_gfx_workaround_needed transcription (setup.c:699-712:
/// early_pci_allowed + vendor 0x8086 + device ∈ snb_ids; short-circuit
/// order mirrored). The C side runs the REAL fragment (with the
/// corpus-served config reads).
fn snb_gate(early_pci: i32, vendor: u64, device: u64) -> bool {
    early_pci == 1 && vendor == 0x8086 && SNB_IDS.contains(&(device as u16))
}

/// sd_chain_len: the corpus-level chain count from the head (the C side
/// counts via the same D-line map; the REAL walk runs as the fragment).
fn sd_chain_len(sc: &Scenario) -> usize {
    let mut n = 0;
    let mut p = sc.head;
    while p != 0 {
        let e = sc
            .d_entries
            .iter()
            .find(|e| e.addr == p)
            .unwrap_or_else(|| panic!("setup_data next points at unknown addr {p:#x}"));
        p = e.next;
        n += 1;
        assert!(n <= 32, "setup_data chain cycle (corpus bug)");
    }
    n
}

fn find_d<'a>(sc: &'a Scenario, addr: u64) -> &'a DEntry {
    sc.d_entries
        .iter()
        .find(|e| e.addr == addr)
        .unwrap_or_else(|| panic!("setup_data walk: no D entry at {addr:#x}"))
}

fn run_scenario(sc: &Scenario) -> String {
    let mut reserved = RegionList::new();
    let mut out = String::new();
    let mut lines: Vec<String> = Vec::new();

    out.push_str(&format!("S {}\n", sc.name));

    // B lines: baseline reserved state (flags 0 — recorded; applied
    // BEFORE the flows, the baseline's :805/:819/:821 state).
    for &(a, s) in &sc.b_lines {
        let _ = reserved.add(a, s);
    }

    // gate records (pure observations of the corpus state)
    let bg = bios_gate(sc.subarch);
    let sg = snb_gate(sc.early_pci, sc.pci_vendor, sc.pci_device);
    let brk_guard = sc.brk_end > sc.brk_start;
    let chain = sd_chain_len(sc);

    // --- flow 1: memblock_x86_reserve_range_setup_data (setup.c:569-607,
    // call :823) — the full walk; the early_memremap-failure branches are
    // UNMODELABLE (the mirror's reads are the corpus D entries directly —
    // the buffer indirection is an environment artifact, recorded).
    let mut pa = sc.head;
    while pa != 0 {
        let e = find_d(sc, pa);
        let _ = reserved.add(e.addr, 16u64.wrapping_add(e.len));
        if e.dtype == SETUP_INDIRECT && e.has_ind && e.ind_type != SETUP_INDIRECT {
            let _ = reserved.add(e.ind_addr, e.ind_len);
        }
        pa = e.next;
    }

    // --- flow 2: reserve_bios_regions (ebda.c:56-98, call :825) — gate
    // + arithmetic verbatim (u32 = the baseline `unsigned int`; the fw
    // words truncate to u16 like the harness's word writes).
    if bg {
        let mut bios_start = ((sc.bios_kb as u16) as u32) << 10;
        if bios_start < 0x20000 || bios_start > 0x9f000 {
            bios_start = 0x9f000;
        }
        let ebda = ((sc.ebda_seg as u16) as u32) << 4;
        if ebda >= 0x20000 && ebda < bios_start {
            bios_start = ebda;
        }
        let _ = reserved.add(bios_start as u64, 0x100000u64 - bios_start as u64);
    }

    // --- flow 3: trim_snb_memory (setup.c:719-751, call :826) — gate +
    // bad_pages loop; the KERN_DEBUG entry print is a dump record (the
    // payload's silence is the recorded deviation — console unit
    // trigger; no control-flow effect).
    if sg {
        lines.push("reserving inaccessible SNB gfx pages".to_string());
        for &page in SNB_BAD_PAGES.iter() {
            let _ = reserved.add(page, 4096);
        }
    }

    // --- flow 4: reserve_brk (setup.c:283-292, call :1085) — the
    // fragment's guard transcribed faithfully; the corpus keeps the
    // globals EQUAL (the slice state — D4: the payload has no brk
    // mechanism, so the guard's no-op is the differentiable behavior;
    // the unequal case is out-of-corpus, recorded).
    if brk_guard {
        let _ = reserved.add(sc.brk_start, sc.brk_end - sc.brk_start);
    }

    // dump: gate records
    out.push_str(&format!(
        "D bios_gate={} snb_gate={} brk_guard={} sd_chain={}\n",
        bg as i32,
        sg as i32,
        brk_guard as i32,
        chain
    ));
    // captured printk lines (the C side strips the level prefix +
    // trailing newline per record — mirrored)
    for l in &lines {
        out.push_str(&format!("L {}\n", l));
    }
    // reserved list: baseline-tracked total + the list as-is (the
    // RegionList is sorted/disjoint/minimal — the union form the C side
    // interval-merges to; design boundary in the module doc)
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
        "/../../../tools/oracle/reservation-flows/scenarios.txt"
    );
    let scenarios = parse_scenarios(path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");
    assert_eq!(scenarios.len(), 20, "corpus drift: expected 20 scenarios");

    let mut dump = String::new();
    for sc in &scenarios {
        dump.push_str(&run_scenario(sc));
    }

    // Sanity assertions independent of the oracle (hand derivations
    // pinned in scenarios.txt):
    let by_name = |n: &str| scenarios.iter().find(|s| s.name == n).expect(n);

    // - qemu-actual: the probe-captured QEMU facts reproduce the
    //   boot-verified BIOS reservation [0x9F000, 0x100000) = 0x61000 =
    //   97 pages (M-B.8 evidence: probe-capture-1/2.log len_pages=97) —
    //   total 598016, 4 regions.
    let d = run_scenario(by_name("qemu-actual"));
    assert!(d.contains("D bios_gate=1 snb_gate=0 brk_guard=0 sd_chain=0\n"), "{d}");
    assert!(d.contains("RSV 598016\n"), "{d}");
    assert!(
        d.contains("RSVREG 651264 397312\n"),
        "BIOS reservation [0x9f000,0x61000) missing: {d}"
    );

    // - bios-min-boundary: 128<<10 = 0x20000 = MIN (not < MIN) -> kept.
    let d = run_scenario(by_name("bios-min-boundary"));
    assert!(d.contains("RSVREG 131072 917504\n"), "{d}");

    // - bios-ebda-pulldown: ebda 0x90000 < 0x96000 -> pull-down.
    let d = run_scenario(by_name("bios-ebda-pulldown"));
    assert!(d.contains("RSVREG 589824 458752\n"), "{d}");

    // - bios-gate-closed: subarch 2 (XEN) -> no reservation.
    let d = run_scenario(by_name("bios-gate-closed"));
    assert!(d.contains("D bios_gate=0 snb_gate=0"), "{d}");
    assert!(d.contains("RSV 0\n"), "{d}");

    // - snb-open: the debug print + 5 bad pages.
    let d = run_scenario(by_name("snb-open"));
    assert!(d.contains("L reserving inaccessible SNB gfx pages\n"), "{d}");
    assert!(d.contains("RSVREG 537198592 4096\n"), "bad_page 0x20050000 missing: {d}");

    // - sd-indirect: entry + normal target reserved; INDIRECT target
    //   not. Total 0x10A0 = 4256.
    let d = run_scenario(by_name("sd-indirect"));
    assert!(d.contains("RSV 4256\n"), "{d}");
    assert!(d.contains("RSVREG 5242880 4096\n"), "indirect target missing: {d}");

    // - overlap-merge: the real engine merges B + bios to
    //   [0x90000, 0x100000) = 0x70000 = 458752.
    let d = run_scenario(by_name("overlap-merge"));
    assert!(d.contains("RSVREG 589824 458752\n"), "{d}");

    // - brk-noop: the slice state (globals equal) -> B lines only.
    let d = run_scenario(by_name("brk-noop"));
    assert!(d.contains("D bios_gate=0 snb_gate=0 brk_guard=0 sd_chain=0\n"), "{d}");
    assert!(d.contains("RSVREG 0 65536\n"), "{d}");

    if let Ok(p) = env::var("FERRINUX_MEMBLOCK_DUMP") {
        fs::write(&p, dump).unwrap_or_else(|e| panic!("write dump {}: {}", p, e));
    }
}