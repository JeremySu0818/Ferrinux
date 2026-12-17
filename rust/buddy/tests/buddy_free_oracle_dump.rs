//! M-B.11b buddy boot-free-path oracle differential (Rust side): parses
//! the SHARED scenario corpus (tools/oracle/buddy-free/scenarios.txt)
//! and runs every scenario through the [`buddy`] free-path model,
//! emitting the canonical dump (B/Z/U/F/T records) that the C oracle
//! (tools/oracle/buddy-free/) must match byte-for-byte (run.sh diffs
//! them).
//!
//! DESIGN BOUNDARY (design §3.10 D16/D17): the model under test is the
//! LIBRARY (`buddy::free` — the single transcription of the frozen
//! chain); this file is the DUMP MIRROR only — the corpus parsing + the
//! B/Z/U/F/T emission (the dump format is oracle_main.c
//! run_scenario-authoritative) + the list-order reconstruction (the
//! [`buddy::ListSink`] events → per-(zone, order, mt) lists: the boot
//! path inserts TAIL — FPI_TO_TAIL, page_alloc.c:1029-1030 + :818-819
//! list_add_tail → list order = chronological insertion order; the
//! merge deletes positionally — :857-877 list_del). The payload side
//! uses NoopSink + the conservation carriers (D17: no direct golden
//! print until the consumer units) — the mirror-vs-payload layering
//! residual is recorded (initrd-oracle precedent; trigger: any future
//! edit to either side without the other).
//!
//! The U-line range: [0, round_up(max_pfn, PAGES_PER_SECTION)) — the
//! tail-init coverage (the buddy reads stay below it — the alignment
//! argument, tools/oracle/buddy-free/README.md). max_pfn = the max
//! PFN_DOWN(R end) (the oracle harness derivation — setup.c:1046).

use buddy::{
    zone_spans, BuddyFreeInput, BuddyFreeModel, ListSink, MAX_NR_ZONES,
    NR_PAGE_ORDERS, PAGEBLOCK_NR_PAGES, ZONE_MOVABLE,
};
use memblock::RegionList;
use std::env;
use std::fs;

// ---------------------------------------------------------------------------
// Constants (the same set the C harness uses — frozen cites in the lib).
// ---------------------------------------------------------------------------

/// sparsemem.h:28 (SECTION_SIZE_BITS 27) -> PFN_SECTION_SHIFT 15;
/// mmzone.h:1958-1962 PAGES_PER_SECTION.
const PAGES_PER_SECTION: u64 = 1 << 15;
/// page_alloc.c:246-261 zone_names (the reference-config members).
const ZONE_NAMES: [&str; MAX_NR_ZONES] = ["DMA", "DMA32", "Normal", "Movable"];

// ---------------------------------------------------------------------------
// Corpus parsing (grammar: scenarios.txt header; oracle_main.c is
// authoritative for the semantics).
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Scenario {
    name: String,
    memory: Vec<(u64, u64)>,
    reserved: Vec<(u64, u64)>,
    max_low: Option<u64>,
}

fn parse_num(s: &str) -> u64 {
    if let Some(hex) = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).unwrap_or_else(|e| panic!("bad hex {s}: {e}"))
    } else {
        s.parse().unwrap_or_else(|e| panic!("bad decimal {s}: {e}"))
    }
}

fn parse_scenarios(path: &str) -> Vec<Scenario> {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("read {path}: {e}"));
    let mut out: Vec<Scenario> = Vec::new();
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
                assert_eq!(kind, "buddy", "unknown kind: {line}");
                cur = Some(Scenario {
                    name: name.to_string(),
                    ..Default::default()
                });
            }
            'R' => {
                let mut it = args.split_whitespace();
                let b = parse_num(it.next().expect("R base"));
                let s = parse_num(it.next().expect("R size"));
                cur.as_mut().unwrap().memory.push((b, s));
            }
            'B' => {
                let mut it = args.split_whitespace();
                let a = parse_num(it.next().expect("B addr"));
                let s = parse_num(it.next().expect("B size"));
                cur.as_mut().unwrap().reserved.push((a, s));
            }
            'L' => {
                let mut it = args.split_whitespace();
                let v = parse_num(it.next().expect("L max_low_pfn"));
                cur.as_mut().unwrap().max_low = Some(v);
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
// The list-order sink (the dump's F lines).
// ---------------------------------------------------------------------------

struct ListLog {
    /// Per-(zone, order, mt) list, LIST ORDER (head first).
    lists: Vec<Vec<u64>>,
}

fn list_idx(zone: usize, order: u32, mt: u8) -> usize {
    (zone * NR_PAGE_ORDERS + order as usize) * buddy::MIGRATE_TYPES + mt as usize
}

impl ListLog {
    fn new() -> Self {
        ListLog {
            lists: vec![
                Vec::new();
                MAX_NR_ZONES * NR_PAGE_ORDERS * buddy::MIGRATE_TYPES
            ],
        }
    }
}

impl ListSink for ListLog {
    fn inserted(&mut self, zone: usize, order: u32, mt: u8, pfn: u64) {
        self.lists[list_idx(zone, order, mt)].push(pfn);
    }
    fn deleted(&mut self, zone: usize, order: u32, mt: u8, pfn: u64) {
        let v = &mut self.lists[list_idx(zone, order, mt)];
        let pos = v
            .iter()
            .position(|&x| x == pfn)
            .unwrap_or_else(|| panic!("deleted {pfn:#x} not in its list"));
        v.remove(pos);
    }
}

// ---------------------------------------------------------------------------
// The scenario run + the dump emission (oracle_main.c run_scenario is
// authoritative for the format).
// ---------------------------------------------------------------------------

fn run_scenario(sc: &Scenario) -> String {
    let mut memory = RegionList::new();
    for &(base, size) in &sc.memory {
        memory.add(base, size).expect("corpus R add");
    }
    let mut reserved = RegionList::new();
    for &(base, size) in &sc.reserved {
        reserved.add(base, size).expect("corpus B add");
    }

    // max_pfn = the max PFN_DOWN(R end) (the oracle harness derivation
    // — setup.c:1046 relationship); max_low_pfn = the L input or
    // max_pfn (the x86-64 HIGHMEM-unset relationship).
    let mut max_pfn = 0u64;
    for &(base, size) in &sc.memory {
        let end = memblock::pfn_down(base.wrapping_add(size));
        if end > max_pfn {
            max_pfn = end;
        }
    }
    let max_low = sc.max_low.unwrap_or(max_pfn);

    let zones = zone_spans(&memory, max_low);
    let input = BuddyFreeInput {
        memory: &memory,
        reserved: &reserved,
        max_low_pfn: max_low,
        zones: &zones,
    };
    let mut model = BuddyFreeModel::new();
    let mut log = ListLog::new();
    let result = model
        .run(&input, &mut log)
        .unwrap_or_else(|e| panic!("{}: model fail-loud: {e:?}", sc.name));

    let mut out = String::new();
    out.push_str(&format!("B {}\n", sc.name));

    // Z lines: the zones with spanned != 0 (the DUMP semantics — the
    // zone exists with a span; the populated_zone distinction is
    // recorded in the corpus header). zone order; the span boundaries
    // (zone_start_pfn .. +spanned-1).
    for zone in 0..MAX_NR_ZONES {
        if zone == ZONE_MOVABLE || zones.zone_spanned[zone] == 0 {
            continue;
        }
        out.push_str(&format!(
            "Z {} {:x} {:x}\n",
            ZONE_NAMES[zone],
            zones.zone_start[zone],
            zones.zone_start[zone] + zones.zone_spanned[zone] - 1
        ));
    }

    // U lines: the modeled range [0, round_up(max_pfn,
    // PAGES_PER_SECTION)) — the tail-init coverage (the buddy reads
    // stay below it — the alignment argument).
    let model_end = (max_pfn + PAGES_PER_SECTION - 1) & !(PAGES_PER_SECTION - 1);
    let mut pfn = 0u64;
    while pfn < model_end {
        out.push_str(&format!("U {:x} {}\n", pfn, model.pageblock_mt_at(pfn)));
        pfn += PAGEBLOCK_NR_PAGES;
    }

    // F lines: the NON-EMPTY free lists (order/mt ascending; the bases
    // in LIST ORDER — head first).
    for zone in 0..MAX_NR_ZONES {
        if zone == ZONE_MOVABLE || zones.zone_spanned[zone] == 0 {
            continue;
        }
        for order in 0..NR_PAGE_ORDERS {
            for mt in 0..buddy::MIGRATE_TYPES {
                let list = &log.lists[list_idx(zone, order as u32, mt as u8)];
                if list.is_empty() {
                    continue;
                }
                let cnt = list.len() as u64;
                out.push_str(&format!(
                    "F {} {} {} {} {}",
                    ZONE_NAMES[zone],
                    order,
                    mt,
                    cnt,
                    cnt << order
                ));
                for &b in list {
                    out.push_str(&format!(" {b:x}"));
                }
                out.push('\n');
            }
        }
    }

    out.push_str(&format!("T {}\n", result.total_freed));
    out
}

#[test]
fn scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/oracle/buddy-free/scenarios.txt"
    );
    let scenarios = parse_scenarios(path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");
    assert_eq!(scenarios.len(), 8, "corpus drift: expected 8 scenarios");

    let mut dump = String::new();
    for sc in &scenarios {
        dump.push_str(&run_scenario(sc));
    }

    // Sanity pins INDEPENDENT of the oracle binary (the hand
    // derivations pinned in scenarios.txt — the oracle dump is the
    // authority for the byte-exact comparison; the B4/B8 first-pass
    // slips were caught by the oracle cross-check, the recorded
    // instance of the M-B.9c precedent).
    let d = &dump;
    // B1: the tiny scenario — ONE o8 U chunk, no merges, gate TRUE.
    assert!(d.contains("B b1-tiny-256\nZ DMA 100 1ff\n"), "{d}");
    assert!(d.contains("F DMA 8 0 1 256 100\n"), "{d}");
    assert!(d.contains("T 256\n"), "{d}");
    // B4: the clamp scenario — T = 2048 NOT 3072.
    assert!(d.contains("B b4-max-low-clamp\n"), "{d}");
    let b4 = d
        .split("B b4-max-low-clamp\n")
        .nth(1)
        .and_then(|s| s.split('\n').next())
        .unwrap();
    assert_eq!(b4, "Z DMA32 1000 17ff", "B4 Z line: {d}");
    assert!(d.contains("F DMA32 10 1 2 2048 1000 1400\n"), "{d}");
    // B8: the threshold edge + the hole pageblock (0x1400 = U between
    // the two M ranges).
    assert!(d.contains("F DMA32 9 1 2 1024 1600 1800\n"), "{d}");
    assert!(d.contains("F DMA32 10 1 1 1024 1000\n"), "{d}");
    assert!(d.contains("U 1400 0\n"), "B8 hole pageblock: {d}");
    assert!(d.contains("U 1600 1\n"), "B8 range-2 pageblock: {d}");
    // The totals per scenario (the derivation pins).
    assert_eq!(d.matches("T 256\n").count(), 1);
    assert_eq!(d.matches("T 2048\n").count(), 3, "B2/B4/B8: {d}");
    assert_eq!(d.matches("T 1536\n").count(), 1);
    assert_eq!(d.matches("T 32\n").count(), 1);
    assert_eq!(d.matches("T 4864\n").count(), 1);
    assert_eq!(d.matches("T 4352\n").count(), 1);

    if let Ok(p) = env::var("FERRINUX_BUDDYFREE_DUMP") {
        fs::write(&p, dump).unwrap_or_else(|e| panic!("write dump {}: {}", p, e));
    }
}
