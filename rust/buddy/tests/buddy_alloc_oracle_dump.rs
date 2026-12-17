//! M-B.11c-c buddy ALLOCATION-path oracle differential (Rust side):
//! parses the SHARED scenario corpus (tools/oracle/buddy-alloc/
//! scenarios.txt) and runs every scenario through the [`buddy`]
//! allocation model (M-B.11c-b — the alloc chain transcription),
//! emitting the canonical dump (A/Z/F/Q/R/T records) that the C oracle
//! (tools/oracle/buddy-alloc/) must match byte-for-byte (run.sh diffs
//! them).
//!
//! DESIGN BOUNDARY: this file is the DUMP MIRROR only — the corpus
//! parsing + the A/Z/F/Q/R/T emission (the dump format is
//! oracle_main.c run_alloc_scenario-authoritative) + the two corpus
//! families (design §3.10 D22):
//!   - synthetic-list: the I records hand-build the per-(zone, order,
//!     mt) list state (the harness inserts list_add_tail in the given
//!     head-first order — the mirror's push_tail in the same order
//!     reproduces it: the model's Vec[0] IS the list head);
//!   - layout-back: the boot free path (the M-B.11b [`BuddyFreeModel`]
//!     chain — the same frozen chain the C oracle runs) produces the
//!     lists; the mirror seeds the alloc model from the [`ListSink`]
//!     log (the D21 block-list representation reconciliation — the
//!     M-B.11d payload bridge is the same transcription).
//!
//! The mirror enforces the cheap I-record checks (order alignment,
//! zone span, list capacity — fail-loud); the Reserved/zone-mismatch/
//! double-listing checks are the C oracle's (loud abort — a corpus bug
//! fails the differential there first; recorded). The movable_pages=0
//! discipline: no LRU/movable-ops pages are created (the corpus
//! discipline — the model's prep_move assumption; M-B.11d lifts it).
//!
//! The R record's satisfying zone: derived from the pfn (the zone
//! spans are disjoint — the pfn identifies the zone uniquely; the C
//! harness records the walk's out_zone — same value).

use buddy::{
    zone_spans, AllocContext, BuddyAllocModel, BuddyFreeInput, BuddyFreeModel,
    ListSink, MAX_NR_ZONES, MIGRATE_TYPES, NR_PAGE_ORDERS, ZONE_MOVABLE,
};
use memblock::RegionList;
use std::collections::HashMap;
use std::env;
use std::fs;

// ---------------------------------------------------------------------------
// Constants (the same set the C harness uses — frozen cites in the lib).
// ---------------------------------------------------------------------------

/// page_alloc.c:246-261 zone_names (the reference-config members).
const ZONE_NAMES: [&str; MAX_NR_ZONES] = ["DMA", "DMA32", "Normal", "Movable"];

// ---------------------------------------------------------------------------
// Corpus parsing (grammar: scenarios.txt header; oracle_main.c is
// authoritative for the semantics).
// ---------------------------------------------------------------------------

#[derive(Default)]
struct InitialList {
    zone: u64,
    order: u64,
    mt: u64,
    pfns: Vec<u64>,
}

#[derive(Default)]
struct AllocReq {
    order: u64,
    gfp: u64,
    flags: u64,
}

#[derive(Default)]
struct Scenario {
    name: String,
    memory: Vec<(u64, u64)>,
    reserved: Vec<(u64, u64)>,
    max_low: Option<u64>,
    ilists: Vec<InitialList>,
    reqs: Vec<AllocReq>,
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
                assert_eq!(kind, "alloc", "unknown kind: {line}");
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
            'I' => {
                let mut it = args.split_whitespace();
                let zone = parse_num(it.next().expect("I zone"));
                let order = parse_num(it.next().expect("I order"));
                let mt = parse_num(it.next().expect("I mt"));
                let pfns: Vec<u64> = it.map(parse_num).collect();
                assert!(!pfns.is_empty(), "I without pfns: {line}");
                cur.as_mut()
                    .unwrap()
                    .ilists
                    .push(InitialList { zone, order, mt, pfns });
            }
            'Q' => {
                let mut it = args.split_whitespace();
                let order = parse_num(it.next().expect("Q order"));
                let gfp = parse_num(it.next().expect("Q gfp"));
                let flags = parse_num(it.next().expect("Q flags"));
                cur.as_mut().unwrap().reqs.push(AllocReq { order, gfp, flags });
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
// The list-order sink (the layout-back family's free-path log → the
// alloc model's seed; the buddy-free mirror's ListLog pattern).
// ---------------------------------------------------------------------------

struct ListLog {
    /// Per-(zone, order, mt) list, LIST ORDER (head first).
    lists: Vec<Vec<u64>>,
}

fn list_idx(zone: usize, order: u32, mt: u8) -> usize {
    (zone * NR_PAGE_ORDERS + order as usize) * MIGRATE_TYPES + mt as usize
}

impl ListLog {
    fn new() -> Self {
        ListLog {
            lists: vec![
                Vec::new();
                MAX_NR_ZONES * NR_PAGE_ORDERS * MIGRATE_TYPES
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
// The scenario run + the dump emission (oracle_main.c
// run_alloc_scenario is authoritative for the format).
// ---------------------------------------------------------------------------

/// Σ listed pages over the model's lists (the conservation carrier).
fn sum_listed(m: &BuddyAllocModel) -> u64 {
    let mut sum = 0u64;
    for zone in 0..MAX_NR_ZONES {
        for order in 0..NR_PAGE_ORDERS {
            for mt in 0..MIGRATE_TYPES {
                sum += (m.len(zone, order, mt) as u64) << order;
            }
        }
    }
    sum
}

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

    // The alloc model + the zone ranges (the model's zone_spans_pfn
    // guard — piece 3c; the C harness's zone struct carries the same
    // spans).
    let mut model = BuddyAllocModel::new();
    for zone in 0..MAX_NR_ZONES {
        model
            .set_zone_range(zone, zones.zone_start[zone], zones.zone_spanned[zone])
            .unwrap_or_else(|e| panic!("{}: set_zone_range: {e:?}", sc.name));
    }

    // The initial state: the boot free path (layout-back — D22 family
    // 1) or the I records (synthetic — D22 family 2).
    let pre_total;
    if !sc.ilists.is_empty() {
        // Synthetic: apply the I records (the harness inserts
        // list_add_tail in the given head-first order — push_tail in
        // the same order reproduces it: the model's Vec[0] IS the list
        // head). The cheap checks (the C oracle enforces the rest —
        // Reserved/zone-mismatch/double-listing; a corpus bug fails
        // the differential there first — recorded).
        for il in &sc.ilists {
            let zone = il.zone as usize;
            let order = il.order as usize;
            let mt = il.mt as usize;
            assert!(zone < MAX_NR_ZONES, "{}: I zone {zone}", sc.name);
            assert!(order < NR_PAGE_ORDERS, "{}: I order {order}", sc.name);
            assert!(mt < MIGRATE_TYPES, "{}: I mt {mt}", sc.name);
            let blk = 1u64 << order;
            for &pfn in &il.pfns {
                assert_eq!(pfn & (blk - 1), 0,
                    "{}: I pfn {pfn:#x} not order-{order} aligned", sc.name);
                let zstart = zones.zone_start[zone];
                let zend = zstart + zones.zone_spanned[zone];
                assert!(zstart <= pfn && pfn + blk <= zend,
                    "{}: I block [{pfn:#x}, {}) outside zone {zone}",
                    sc.name, pfn + blk);
                model
                    .push_tail(zone, order, mt, pfn)
                    .unwrap_or_else(|e| {
                        panic!("{}: push_tail ({zone},{order},{mt},{pfn:#x}): {e:?}",
                               sc.name)
                    });
            }
        }
        pre_total = sum_listed(&model);
    } else {
        // Layout-back: the boot free path (the M-B.11b frozen chain —
        // the same chain the C oracle runs) + the ListSink seed (the
        // D21 block-list reconciliation — the M-B.11d payload bridge
        // is the same transcription).
        assert!(!sc.memory.is_empty(),
            "{}: layout-back scenario needs an R layout", sc.name);
        let input = BuddyFreeInput {
            memory: &memory,
            reserved: &reserved,
            max_low_pfn: max_low,
            zones: &zones,
        };
        let mut freemodel = BuddyFreeModel::new();
        let mut log = ListLog::new();
        let result = freemodel
            .run(&input, &mut log)
            .unwrap_or_else(|e| panic!("{}: free model fail-loud: {e:?}", sc.name));
        for zone in 0..MAX_NR_ZONES {
            for order in 0..NR_PAGE_ORDERS {
                for mt in 0..MIGRATE_TYPES {
                    for &pfn in &log.lists[list_idx(zone, order as u32, mt as u8)] {
                        model
                            .push_tail(zone, order, mt, pfn)
                            .unwrap_or_else(|e| {
                                panic!("{}: seed ({zone},{order},{mt},{pfn:#x}): {e:?}",
                                       sc.name)
                            });
                    }
                }
            }
        }
        pre_total = result.total_freed;
        debug_assert_eq!(pre_total, sum_listed(&model),
            "{}: free-path conservation", sc.name);
    }

    let mut out = String::new();
    out.push_str(&format!("A {}\n", sc.name));

    // Z lines: the populated zone spans (the C harness's Z dump —
    // spanned != 0; ZONE_MOVABLE never populated — the harness skips
    // it).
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

    // The F dump (the INITIAL state — then after EVERY allocation):
    // the non-empty lists (zone-major, order, mt ascending; head-first).
    let dump_lists = |m: &BuddyAllocModel, out: &mut String| {
        for zone in 0..MAX_NR_ZONES {
            if zone == ZONE_MOVABLE || zones.zone_spanned[zone] == 0 {
                continue;
            }
            for order in 0..NR_PAGE_ORDERS {
                for mt in 0..MIGRATE_TYPES {
                    let list = m.list(zone, order, mt);
                    if list.is_empty() {
                        continue;
                    }
                    let cnt = list.len() as u64;
                    out.push_str(&format!(
                        "F {} {} {} {} {}",
                        ZONE_NAMES[zone], order, mt, cnt, cnt << order
                    ));
                    for &pfn in list {
                        out.push_str(&format!(" {pfn:x}"));
                    }
                    out.push('\n');
                }
            }
        }
    };
    dump_lists(&model, &mut out);

    // The zonelist: the populated zones DESCENDING (build_zonerefs_node
    // page_alloc.c:5839-5855 — the do-while zone_type-- from
    // MAX_NR_ZONES; populated_zone = present_pages != 0 — mmzone.h:1711-
    // 1714; the M-B.10 zonelist order).
    let zonelist: Vec<usize> = (0..MAX_NR_ZONES)
        .rev()
        .filter(|&z| zones.zone_present[z] != 0)
        .collect();

    // The Q sequence.
    let mut sum_allocated = 0u64;
    // The pfn → zone map (the R record's satisfying zone — the zone
    // spans are disjoint; the pfn identifies the zone uniquely).
    let mut pfn_zone: HashMap<u64, usize> = HashMap::new();
    for zone in 0..MAX_NR_ZONES {
        if zone == ZONE_MOVABLE || zones.zone_spanned[zone] == 0 {
            continue;
        }
        for pfn in zones.zone_start[zone]..zones.zone_start[zone] + zones.zone_spanned[zone] {
            pfn_zone.insert(pfn, zone);
        }
    }

    for rq in &sc.reqs {
        let ac: AllocContext = model.prepare_alloc_context(rq.gfp as u32);
        out.push_str(&format!(
            "Q {} {:x} {:x} {} {}\n",
            rq.order, rq.gfp, rq.flags, ac.migratetype, ac.highest_zoneidx
        ));

        let order = rq.order as u32;
        let flags = rq.flags as u32;
        let page = model
            .get_page_from_freelist(&zonelist, order, flags, &ac)
            .unwrap_or_else(|e| panic!("{}: rmqueue fail-loud: {e:?}", sc.name));

        match page {
            Some(pfn) => {
                let zone = *pfn_zone.get(&pfn).unwrap_or_else(|| panic!(
                    "{}: allocated pfn {pfn:#x} outside every zone span", sc.name
                ));
                out.push_str(&format!("R {} {pfn:x}\n", ZONE_NAMES[zone]));
                sum_allocated += 1u64 << rq.order;
            }
            None => {
                out.push_str("R - -\n");
            }
        }

        // The per-alloc conservation (design D22 :1482-1483 —
        // fail-loud): Σ listed + Σ allocated == the pre-alloc total.
        // (The C side also checks Σ vmstat == Σ listed — the model has
        // no vmstat; recorded.)
        let listed = sum_listed(&model);
        assert_eq!(
            listed + sum_allocated, pre_total,
            "{}: alloc conservation FAIL: {listed} + {sum_allocated} != {pre_total}",
            sc.name
        );

        dump_lists(&model, &mut out);
    }

    out.push_str(&format!("T {}\n", pre_total));
    out
}

#[test]
fn scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/oracle/buddy-alloc/scenarios.txt"
    );
    let scenarios = parse_scenarios(path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");
    assert_eq!(scenarios.len(), 1, "corpus drift: expected 1 scenarios");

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
    // A1: smallest-fit + the expand HEAD-insert order.
    assert!(d.contains("A alloc-syn-smallest-expand\nZ DMA 0 3ff\n"), "{d}");
    assert!(d.contains("F DMA 2 1 1 4 0\n"), "{d}");
    assert!(d.contains("Q 0 0 0 0 2\n"), "{d}");
    assert!(d.contains("R DMA 0\n"), "{d}");
    assert!(d.contains("F DMA 0 0 1 1 1\nF DMA 1 0 1 2 2\n"), "{d}");
    assert!(d.contains("T 4\n"), "{d}");

    if let Ok(p) = env::var("FERRINUX_BUDDYALLOC_DUMP") {
        fs::write(&p, dump).unwrap_or_else(|e| panic!("write dump {}: {}", p, e));
    }
}
