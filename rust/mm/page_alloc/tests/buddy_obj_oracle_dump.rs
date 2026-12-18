// SPDX-License-Identifier: GPL-2.0-only
//! F.3a object-model oracle differential (Rust side, THIRD leg):
//! parses the SHARED scenario corpus
//! (tools/oracle/buddy-free/scenarios.txt) and runs every scenario
//! through the OBJECT model (`buddy::objfree` — real struct-page
//! state, intrusive lists), emitting the SAME canonical B/Z/U/F/T
//! dump as the C oracle and the count model
//! (tests/buddy_free_oracle_dump.rs — the parsing/grammar there is the
//! source of the corpus format; duplicated here deliberately to keep
//! the three legs independent witnesses). run.sh diffs oracle vs
//! count vs OBJECT — the object core is thereby pinned byte-for-byte
//! against the frozen C for the entire corpus, not just the count
//! model's self-consistency.
//!
//! The F lines read the OBJECT model's real free lists (walk_free_
//! list — the intrusive-list ground truth); the T line is the
//! memblock_free_all total; the U lines the object model's own
//! pageblock map.

use buddy::{
    zone_spans, BuddyObjModel, PageArena, PageObj, MIGRATE_TYPES,
    NR_PAGE_ORDERS, PAGEBLOCK_NR_PAGES, MAX_NR_ZONES, ZONE_MOVABLE,
};
use memblock::RegionList;
use std::env;
use std::fs;

/// sparsemem.h:28 (SECTION_SIZE_BITS 27) -> PFN_SECTION_SHIFT 15;
/// mmzone.h:1962 PAGES_PER_SECTION.
const PAGES_PER_SECTION: u64 = 1 << 15;
/// page_alloc.c:246-261 zone_names (the reference-config members).
const ZONE_NAMES: [&str; MAX_NR_ZONES] = ["DMA", "DMA32", "Normal", "Movable"];

/// Synthetic stable zone-base / arena-base identity addresses.
const ARENA_BASE: u64 = 0x2000_0000_0000;
const ZONE_BASE: u64 = 0x3000_0000_0000;

#[derive(Default)]
struct Scenario {
    name: String,
    memory: Vec<(u64, u64)>,
    reserved: Vec<(u64, u64)>,
    max_low: Option<u64>,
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

fn run_scenario(sc: &Scenario) -> String {
    let mut memory = RegionList::new();
    for &(base, size) in &sc.memory {
        memory.add(base, size).expect("corpus R add");
    }
    let mut reserved = RegionList::new();
    for &(base, size) in &sc.reserved {
        reserved.add(base, size).expect("corpus B add");
    }

    let mut max_pfn = 0u64;
    for &(base, size) in &sc.memory {
        let end = memblock::pfn_down(base.wrapping_add(size));
        if end > max_pfn {
            max_pfn = end;
        }
    }
    let max_low = sc.max_low.unwrap_or(max_pfn);

    let spans = zone_spans(&memory, max_low);
    let model_end = (max_pfn + PAGES_PER_SECTION - 1) & !(PAGES_PER_SECTION - 1);
    let mut pages = vec![PageObj::default(); model_end as usize];
    let mobility_disabled =
        spans.zone_present.iter().sum::<u64>() < 512 * MIGRATE_TYPES as u64;
    let arena = PageArena {
        base_pfn: 0,
        base_addr: ARENA_BASE,
        pages: pages.as_mut_slice(),
    };
    let mut model =
        BuddyObjModel::new(ZONE_BASE, arena, &spans, mobility_disabled);
    model
        .memmap_init(&memory, max_pfn)
        .unwrap_or_else(|e| panic!("{}: memmap_init: {e:?}", sc.name));
    model
        .memmap_init_reserved_pages(&memory, &reserved, max_pfn)
        .unwrap_or_else(|e| panic!("{}: reserved: {e:?}", sc.name));
    let total = model
        .memblock_free_all(&memory, &reserved, max_low)
        .unwrap_or_else(|e| panic!("{}: free_all: {e:?}", sc.name));

    let mut out = String::new();
    out.push_str(&format!("B {}\n", sc.name));

    for (zone, &name) in ZONE_NAMES.iter().enumerate() {
        if zone == ZONE_MOVABLE || spans.zone_spanned[zone] == 0 {
            continue;
        }
        out.push_str(&format!(
            "Z {name} {:x} {:x}\n",
            spans.zone_start[zone],
            spans.zone_start[zone] + spans.zone_spanned[zone] - 1
        ));
    }

    let mut pfn = 0u64;
    while pfn < model_end {
        out.push_str(&format!("U {:x} {}\n", pfn, model.pageblock_mt_at(pfn)));
        pfn += PAGEBLOCK_NR_PAGES;
    }

    // F lines from the REAL intrusive lists (head-first walk).
    for (zone, &name) in ZONE_NAMES.iter().enumerate() {
        if zone == ZONE_MOVABLE || spans.zone_spanned[zone] == 0 {
            continue;
        }
        for order in 0..NR_PAGE_ORDERS {
            for mt in 0..MIGRATE_TYPES {
                let mut list: Vec<u64> = Vec::new();
                model
                    .walk_free_list(zone, order, mt, |p| {
                        list.push(p);
                        Ok(())
                    })
                    .unwrap_or_else(|e| {
                        panic!("{}: walk {zone}/{order}/{mt}: {e:?}", sc.name)
                    });
                if list.is_empty() {
                    continue;
                }
                let cnt = list.len() as u64;
                out.push_str(&format!(
                    "F {name} {order} {mt} {cnt} {}",
                    cnt << order
                ));
                for &b in &list {
                    out.push_str(&format!(" {b:x}"));
                }
                out.push('\n');
            }
        }
    }

    out.push_str(&format!("T {total}\n"));
    out
}

#[test]
fn scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tools/oracle/buddy-free/scenarios.txt"
    );
    let scenarios = parse_scenarios(path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");
    assert_eq!(scenarios.len(), 8, "corpus drift: expected 8 scenarios");

    let mut dump = String::new();
    for sc in &scenarios {
        dump.push_str(&run_scenario(sc));
    }

    // The object side must reproduce the count model's pinned
    // derivations (buddy_free_oracle_dump.rs) INDEPENDENTLY of the
    // oracle binary.
    let d = &dump;
    assert!(d.contains("B b1-tiny-256\nZ DMA 100 1ff\n"), "{d}");
    assert!(d.contains("F DMA 8 0 1 256 100\n"), "{d}");
    assert!(d.contains("T 256\n"), "{d}");
    assert!(d.contains("B b4-max-low-clamp\n"), "{d}");
    assert!(d.contains("F DMA32 10 1 2 2048 1000 1400\n"), "{d}");
    assert!(d.contains("F DMA32 9 1 2 1024 1600 1800\n"), "{d}");
    assert!(d.contains("F DMA32 10 1 1 1024 1000\n"), "{d}");
    assert_eq!(d.matches("T 256\n").count(), 1);
    assert_eq!(d.matches("T 2048\n").count(), 3, "B2/B4/B8: {d}");
    assert_eq!(d.matches("T 1536\n").count(), 1);

    if let Ok(path) = env::var("FERRINUX_BUDDYOBJ_DUMP") {
        fs::write(&path, &dump)
            .unwrap_or_else(|e| panic!("write {path}: {e}"));
    }
}
