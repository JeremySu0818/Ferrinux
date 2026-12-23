// SPDX-License-Identifier: GPL-2.0-only
//! F.4c buddy ALLOCATION-path oracle differential — OBJECT-MODEL side:
//! the THIRD dump leg (the C oracle vs the count-model mirror is the
//! established M-B.11c-c leg, untouched). This file runs the SHARED
//! scenario corpus (tools/oracle/buddy-alloc/scenarios.txt) through the
//! OBJECT-side alloc chain (F.4a — objalloc.rs: get_page_from_free_area,
//! expand, rmqueue_smallest/steal/claim, find_suitable_fallback,
//! prep_move/move_to_free_list, the pcp dispatch, get_page_from_freelist)
//! and the OBJECT-side runtime free (F.4b — objfree.rs `free_page`: the
//! pcp commit/drain + the REAL __free_pages_prepare on arena objects),
//! emitting the SAME canonical dump (A/Z/F/Q/R/W/P/T) the C oracle
//! produces. run.sh diffs both mirrors against the oracle dump.
//!
//! WITNESS INDEPENDENCE: the parser + the sparse-backing helper are
//! DELIBERATE DUPLICATES of the count-model mirror's (the corpus
//! grammar itself is pinned by oracle_main.c — a shared parser would
//! silently migrate a parsing bug into the second witness; the
//! free-corpus precedent). The list ORDER here is the REAL intrusive
//! list walk (the PageObj `buddy_list` links) — head-first, matching
//! the C `list_for_each_entry` walk order the harness dumps; the count
//! mirror's Vec[0]-is-head is the parallel convention.
//!
//! The seeding convention (F.4a): the synthetic family seeds through
//! `oracle_seed_buddy_block` (the harness `apply_initial_lists` —
//! set_buddy_order + the TAIL `__add_to_free_list` + the accounting),
//! applying the documented COHERENCE CONVENTION (the pageblock map of
//! the covered blocks := the record mt, where the harness left it
//! MOVABLE behind a stubbed VM_WARN guard — the F.4c object-vs-C diff
//! is the EMPIRICAL check that the convention has zero observable
//! effect on this corpus: every map-read leg (fallback mt pick, free
//! mt pick, claim walks) must still byte-match.
//!
//! The layout-back family runs the boot free path on THIS model
//! (memmap_init + memblock_free_all over real page objects — the
//! F.3e/F.3d transcription the count mirror seeds from), so its
//! initial lists are the real intrusive lists.
//!
//! The X records drive the REAL `mark_page_lru` (the object sets the
//! real PG_lru flag — the claim's movable-count walk reads real page
//! state; the count mirror's counter-table substitution is not needed
//! here, and the W path's PG_lru clear is the prepare's real
//! PAGE_FLAGS_CHECK_AT_PREP mask, not the count model's
//! `lru_marked` parameter).
//!
//! The P record reads the object model's `pcp` (the shared
//! `crate::alloc::PcpState` machine — F.4b; the count-model P
//! semantics, incl. the :3418 alloc-side halving modeled in the
//! object `rmqueue_pcplist`).

use buddy::{
    BuddyObjModel, MAX_NR_ZONES, MIGRATE_TYPES, MemmapSpan, NR_PAGE_ORDERS, NR_SECTION_ROOTS,
    PAGES_PER_SECTION, PageArena, SECTION_MAP_SIZE, SectionTable, ZONE_MOVABLE, zone_spans,
};
use memblock::RegionList;
use std::collections::HashMap;
use std::env;
use std::fs;

/// page_alloc.c:246-261 zone_names (the reference-config members).
const ZONE_NAMES: [&str; MAX_NR_ZONES] = ["DMA", "DMA32", "Normal", "Movable"];

/// Synthetic stable zone-base identity address (list heads are
/// address-compared, never dereferenced; the arena blocks are REAL —
/// the fixture runs the sparse walks over leaked heap).
const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

// ---------------------------------------------------------------------------
// Corpus parsing — DELIBERATE DUPLICATE of buddy_alloc_oracle_dump.rs
// (witness independence; grammar header scenarios.txt; oracle_main.c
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
    /// The X marks attached to this request (the X lines preceding it
    /// in the stream — applied immediately before the allocation the
    /// marks may feed).
    pre_marks: Vec<u64>,
}

enum Record {
    Q(AllocReq),
    /// W <pfn> <order> — the runtime free record.
    W {
        pfn: u64,
        order: u64,
    },
}

#[derive(Default)]
struct Scenario {
    name: String,
    memory: Vec<(u64, u64)>,
    reserved: Vec<(u64, u64)>,
    max_low: Option<u64>,
    ilists: Vec<InitialList>,
    /// The unified record stream (Q/W interleaved).
    records: Vec<Record>,
    /// The trailing X marks (after the last Q — the model's
    /// mark_page_lru checks still run; no observable dump effect —
    /// no prep_move follows).
    post_marks: Vec<u64>,
}

/// The page byte window (M-B.22): the buddy model never touches it
/// (no SLUB byte consumer in these fixtures — the window only needs
/// to exist, docs/design/backing-owned-pages.md §4).
fn page_window() -> buddy::PageData<'static> {
    buddy::PageData::new(0, Box::leak(vec![0u8; 4096].into_boxed_slice()))
}

fn parse_num(s: &str) -> u64 {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).unwrap_or_else(|e| panic!("bad hex {s}: {e}"))
    } else {
        s.parse().unwrap_or_else(|e| panic!("bad decimal {s}: {e}"))
    }
}

fn parse_scenarios(path: &str) -> Vec<Scenario> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let mut out: Vec<Scenario> = Vec::new();
    let mut cur: Option<Scenario> = None;
    // The pending X run: the X lines accumulate here; the next Q
    // attaches them to the request; the scenario end (S/EOF) leaves
    // them as the trailing (post) marks (oracle_main.c main is
    // authoritative for the stream semantics).
    let mut pending_x: Vec<u64> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let tag = line.as_bytes()[0] as char;
        let args = line[1..].trim_start();
        match tag {
            'S' => {
                if let Some(sc) = cur.as_mut() {
                    sc.post_marks.append(&mut pending_x);
                }
                if let Some(sc) = cur.take() {
                    out.push(sc);
                }
                let mut it = args.split_whitespace();
                let name = it
                    .next()
                    .unwrap_or_else(|| panic!("S without name: {line}"));
                let kind = it
                    .next()
                    .unwrap_or_else(|| panic!("S without kind: {line}"));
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
                cur.as_mut().unwrap().ilists.push(InitialList {
                    zone,
                    order,
                    mt,
                    pfns,
                });
            }
            'X' => {
                let pfns: Vec<u64> = args.split_whitespace().map(parse_num).collect();
                assert!(!pfns.is_empty(), "X without pfns: {line}");
                pending_x.extend(pfns);
            }
            'Q' => {
                let mut it = args.split_whitespace();
                let order = parse_num(it.next().expect("Q order"));
                let gfp = parse_num(it.next().expect("Q gfp"));
                let flags = parse_num(it.next().expect("Q flags"));
                let pre_marks = std::mem::take(&mut pending_x);
                cur.as_mut().unwrap().records.push(Record::Q(AllocReq {
                    order,
                    gfp,
                    flags,
                    pre_marks,
                }));
            }
            'W' => {
                // W <pfn> <order> — the runtime free record (stream
                // order; W records do NOT receive X attachment).
                let mut it = args.split_whitespace();
                let pfn = parse_num(it.next().expect("W pfn"));
                let order = parse_num(it.next().expect("W order"));
                cur.as_mut().unwrap().records.push(Record::W { pfn, order });
            }
            other => panic!("unknown tag {other}: {line}"),
        }
    }
    if let Some(sc) = cur.as_mut() {
        sc.post_marks.append(&mut pending_x);
    }
    if let Some(sc) = cur.take() {
        out.push(sc);
    }
    out
}

// ---------------------------------------------------------------------------
// The sparse host backing — DELIBERATE DUPLICATE (witness independence).
// ---------------------------------------------------------------------------

fn sparse_backing(memory: &RegionList) -> SectionTable<'static> {
    let max_pfn = memory
        .iter()
        .map(|r| (r.base + r.size) >> 12)
        .max()
        .unwrap_or(0);
    let nsec = max_pfn.div_ceil(PAGES_PER_SECTION).max(1);
    let need = NR_SECTION_ROOTS * 8
        + (nsec as usize + 4) * SECTION_MAP_SIZE as usize
        + (nsec as usize) * 64
        + 65536;
    let mut backing = vec![0u64; need.div_ceil(8) + PMD_ALIGN as usize / 8];
    let raw = backing.as_mut_ptr() as u64;
    let base = (raw + PMD_ALIGN - 1) & !(PMD_ALIGN - 1);
    std::mem::forget(backing);
    // SAFETY (test): leaked buffer, sized `need + 2 MiB` (base ≤
    // raw + 2 MiB); the roots slice and the bump cursor regions are
    // disjoint; base is 2 MiB-aligned.
    let roots = unsafe { core::slice::from_raw_parts_mut(base as *mut u64, NR_SECTION_ROOTS) };
    let memmaps = Box::leak(vec![MemmapSpan::ZERO; 64].into_boxed_slice());
    let mut cursor = base + (NR_SECTION_ROOTS * 8) as u64;
    let mut alloc = move |size: u64, align: u64, _min: u64| -> u64 {
        cursor = (cursor + align - 1) & !(align - 1);
        let a = cursor;
        cursor += size;
        a
    };
    let mut table = SectionTable::new(roots, memmaps);
    table
        .memblocks_present(memory, &mut alloc)
        .expect("memblocks_present");
    table.sparse_init(memory, &mut alloc).expect("sparse_init");
    table
}

// ---------------------------------------------------------------------------
// The scenario run on the OBJECT model + the dump emission
// (oracle_main.c run_alloc_scenario is authoritative for the format).
// ---------------------------------------------------------------------------

/// The head-first pfns of the (zone, order, mt) list (the real
/// intrusive walk — the cycle guard is inside `walk_free_list`).
fn list_pfns(m: &BuddyObjModel<'_>, zone: usize, order: usize, mt: usize) -> Vec<u64> {
    let mut v = Vec::new();
    m.walk_free_list(zone, order, mt, |pfn| {
        v.push(pfn);
        Ok(())
    })
    .expect("walk_free_list");
    v
}

/// Σ listed pages over the object model's lists (the conservation
/// carrier).
fn sum_listed(m: &BuddyObjModel<'_>) -> u64 {
    let mut sum = 0u64;
    for zone in 0..MAX_NR_ZONES {
        for order in 0..NR_PAGE_ORDERS {
            for mt in 0..MIGRATE_TYPES {
                sum += (list_pfns(m, zone, order, mt).len() as u64) << order;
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

    // max_pfn = the max PFN_DOWN(R end); max_low_pfn = the L input or
    // max_pfn (the harness derivations).
    let mut max_pfn = 0u64;
    for &(base, size) in &sc.memory {
        let end = memblock::pfn_down(base.wrapping_add(size));
        if end > max_pfn {
            max_pfn = end;
        }
    }
    let max_low = sc.max_low.unwrap_or(max_pfn);

    let zones = zone_spans(&memory, max_low);

    // The mobility gate (the build_all_zonelists product — the shared
    // fold; the model's force legs read it).
    let mobility_disabled = buddy::mobility_disabled_from_present(&zones.zone_present);

    // THE OBJECT MODEL: real page objects over the sparse arena. The
    // memmap_init is the REAL walk (the page objects' flags, the
    // Reserved marks and the pageblock mt map := MOVABLE writes —
    // the C harness's run_layout step 3 in BOTH families — no
    // separate seed_pageblock_mt leg exists or is needed here).
    let arena = PageArena::new(sparse_backing(&memory));
    let mut model = BuddyObjModel::new(ZONE_BASE, arena, page_window(), &zones, mobility_disabled);
    model
        .memmap_init(&memory, max_pfn)
        .unwrap_or_else(|e| panic!("{}: memmap_init: {e:?}", sc.name));
    model
        .memmap_init_reserved_pages(&reserved, max_pfn)
        .unwrap_or_else(|e| panic!("{}: reserved: {e:?}", sc.name));

    // The initial state: the I records (synthetic) or the boot free
    // path (layout-back).
    let pre_total;
    if !sc.ilists.is_empty() {
        // Synthetic: the harness `apply_initial_lists` transcription —
        // `oracle_seed_buddy_block` (set_buddy_order + the TAIL
        // __add_to_free_list in the given head-first order + the
        // accounting + the coherence convention on the pageblock map).
        // The cheap checks (order alignment, zone span); the rest
        // (Reserved/zone-mismatch/double-listing) the object's OWN
        // live guards enforce — SeedReserved / SeedListed /
        // PfnOutOfRange (STRICTER than the count mirror, which leans
        // on the C oracle for those — the object fails loud HERE).
        for il in &sc.ilists {
            let zone = il.zone as usize;
            let order = il.order as usize;
            let mt = il.mt as usize;
            assert!(zone < MAX_NR_ZONES, "{}: I zone {zone}", sc.name);
            assert!(order < NR_PAGE_ORDERS, "{}: I order {order}", sc.name);
            assert!(mt < MIGRATE_TYPES, "{}: I mt {mt}", sc.name);
            let blk = 1u64 << order;
            for &pfn in &il.pfns {
                assert_eq!(
                    pfn & (blk - 1),
                    0,
                    "{}: I pfn {pfn:#x} not order-{order} aligned",
                    sc.name
                );
                let zstart = zones.zone_start[zone];
                let zend = zstart + zones.zone_spanned[zone];
                assert!(
                    zstart <= pfn && pfn + blk <= zend,
                    "{}: I block [{pfn:#x}, {}) outside zone {zone}",
                    sc.name,
                    pfn + blk
                );
                model
                    .oracle_seed_buddy_block(zone, order, mt, pfn)
                    .unwrap_or_else(|e| {
                        panic!("{}: seed ({zone},{order},{mt},{pfn:#x}): {e:?}", sc.name)
                    });
            }
        }
        pre_total = sum_listed(&model);
    } else {
        // Layout-back: the boot free path on THIS model — the lists
        // the walk dumps ARE the object's real lists (no seeding;
        // the buddy_obj_oracle_dump free-corpus triangle already pins
        // their order against C).
        assert!(
            !sc.memory.is_empty(),
            "{}: layout-back scenario needs an R layout",
            sc.name
        );
        let freed = model
            .memblock_free_all(&memory, &reserved, max_low)
            .unwrap_or_else(|e| panic!("{}: object free path fail-loud: {e:?}", sc.name));
        pre_total = freed;
        debug_assert_eq!(
            pre_total,
            sum_listed(&model),
            "{}: free-path conservation",
            sc.name
        );
    }

    let mut out = String::new();
    out.push_str(&format!("A {}\n", sc.name));

    // Z lines: the populated zone spans (spanned != 0; ZONE_MOVABLE
    // never populated).
    for (zone, &name) in ZONE_NAMES.iter().enumerate() {
        if zone == ZONE_MOVABLE || zones.zone_spanned[zone] == 0 {
            continue;
        }
        out.push_str(&format!(
            "Z {name} {:x} {:x}\n",
            zones.zone_start[zone],
            zones.zone_start[zone] + zones.zone_spanned[zone] - 1
        ));
    }

    // The F dump (the INITIAL state — then after EVERY record): the
    // non-empty lists (zone-major, order, mt ascending; head-first —
    // the real intrusive walk order).
    let dump_lists = |m: &BuddyObjModel<'_>, out: &mut String| {
        for (zone, &name) in ZONE_NAMES.iter().enumerate() {
            if zone == ZONE_MOVABLE || zones.zone_spanned[zone] == 0 {
                continue;
            }
            for order in 0..NR_PAGE_ORDERS {
                for mt in 0..MIGRATE_TYPES {
                    let pfns = list_pfns(m, zone, order, mt);
                    if pfns.is_empty() {
                        continue;
                    }
                    let cnt = pfns.len() as u64;
                    out.push_str(&format!("F {name} {order} {mt} {cnt} {}", cnt << order));
                    for pfn in pfns {
                        out.push_str(&format!(" {pfn:x}"));
                    }
                    out.push('\n');
                }
            }
        }
    };
    dump_lists(&model, &mut out);

    // The zonelist: the populated zones DESCENDING (build_zonerefs_node
    // — populated_zone = present_pages != 0).
    let zonelist: Vec<usize> = (0..MAX_NR_ZONES)
        .rev()
        .filter(|&z| zones.zone_present[z] != 0)
        .collect();

    // The pfn → zone map (the R record's satisfying zone — the zone
    // spans are disjoint).
    let mut pfn_zone: HashMap<u64, usize> = HashMap::new();
    for zone in 0..MAX_NR_ZONES {
        if zone == ZONE_MOVABLE || zones.zone_spanned[zone] == 0 {
            continue;
        }
        for pfn in zones.zone_start[zone]..zones.zone_start[zone] + zones.zone_spanned[zone] {
            pfn_zone.insert(pfn, zone);
        }
    }

    // The record stream.
    let mut sum_allocated = 0u64;
    for rec in &sc.records {
        match rec {
            Record::W { pfn, order } => {
                // The W echo (the harness apply_w_record — pfn hex /
                // order decimal).
                out.push_str(&format!("W {pfn:x} {order}\n"));
                // The OBJECT runtime free (F.4b): the real
                // ___free_pages double-drop guard (PageBuddy → fail
                // loud), the REAL __free_pages_prepare (the PG_lru
                // clear included — no bookkeeping parameter), the pcp
                // commit/drain (the object model's shared PcpState),
                // the __free_one_page merge.
                model
                    .free_page(*pfn, *order as u32)
                    .unwrap_or_else(|e| panic!("{}: W {pfn:#x} order {order}: {e:?}", sc.name));
                // The P record (the pcp pass-through structural check
                // — count == 0 + lens_sum == 0 — the drain-1 bound;
                // the state-only fields' evolution).
                let p = &model.pcp;
                let lens_sum: usize = p.lens.iter().sum();
                out.push_str(&format!(
                    "P {} {} {} {} {}\n",
                    p.count, lens_sum, p.free_count, p.flags, p.alloc_factor
                ));
                sum_allocated -= 1u64 << order;
                let listed = sum_listed(&model);
                assert_eq!(
                    listed + sum_allocated,
                    pre_total,
                    "{}: W conservation FAIL: {listed} + {sum_allocated} != {pre_total}",
                    sc.name
                );
                dump_lists(&model, &mut out);
                continue;
            }
            Record::Q(rq) => {
                // The X marks attached to this request (stream order:
                // applied immediately before the allocation the marks
                // may feed — prep_move/claim movable counts read the
                // REAL PG_lru flags). The object's mark_page_lru
                // fail-louds on the real state (PageBuddy / double
                // mark / Reserved — the harness apply_x_marks checks,
                // as LIVE guards).
                for &pfn in &rq.pre_marks {
                    model
                        .mark_page_lru(pfn)
                        .unwrap_or_else(|e| panic!("{}: X mark {pfn:#x}: {e:?}", sc.name));
                }

                let ac = model.prepare_alloc_context(rq.gfp as u32);
                out.push_str(&format!(
                    "Q {} {:x} {:x} {} {}\n",
                    rq.order, rq.gfp, rq.flags, ac.migratetype, ac.highest_zoneidx
                ));

                let page = model
                    .get_page_from_freelist(
                        rq.gfp as u32,
                        &zonelist,
                        rq.order as u32,
                        rq.flags as u32,
                        &ac,
                    )
                    .unwrap_or_else(|e| panic!("{}: rmqueue fail-loud: {e:?}", sc.name));
                match page {
                    Some(pfn) => {
                        let zone = *pfn_zone.get(&pfn).unwrap_or_else(|| {
                            panic!(
                                "{}: allocated pfn {pfn:#x} outside every zone span",
                                sc.name
                            )
                        });
                        out.push_str(&format!("R {} {pfn:x}\n", ZONE_NAMES[zone]));
                        sum_allocated += 1u64 << rq.order;
                    }
                    None => {
                        out.push_str("R - -\n");
                    }
                }
            }
        }

        // The per-record conservation: Σ listed + Σ allocated == the
        // pre-record total.
        let listed = sum_listed(&model);
        assert_eq!(
            listed + sum_allocated,
            pre_total,
            "{}: conservation FAIL: {listed} + {sum_allocated} != {pre_total}",
            sc.name
        );

        dump_lists(&model, &mut out);
    }

    // Trailing X marks (after the last Q: the checks still run; no
    // observable dump effect — no prep_move follows).
    for &pfn in &sc.post_marks {
        model
            .mark_page_lru(pfn)
            .unwrap_or_else(|e| panic!("{}: X mark {pfn:#x}: {e:?}", sc.name));
    }

    out.push_str(&format!("T {}\n", pre_total));
    out
}

#[test]
fn scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tools/oracle/buddy-alloc/scenarios.txt"
    );
    let scenarios = parse_scenarios(path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");
    assert_eq!(scenarios.len(), 23, "corpus drift: expected 23 scenarios");

    let mut dump = String::new();
    for sc in &scenarios {
        dump.push_str(&run_scenario(sc));
    }

    // The sanity pins are the count mirror's (same expected bytes —
    // BOTH models must equal the C oracle; the pins are
    // oracle-derived hand derivations pinned in scenarios.txt, so
    // this file keeps an INDEPENDENT copy).
    let d = &dump;
    // A1: smallest-fit + the expand HEAD-insert order.
    assert!(
        d.contains("A alloc-syn-smallest-expand\nZ DMA 0 3ff\n"),
        "{d}"
    );
    assert!(d.contains("F DMA 2 1 1 4 0\n"), "{d}");
    assert!(d.contains("Q 0 0 0 0 2\n"), "{d}");
    assert!(d.contains("R DMA 0\n"), "{d}");
    assert!(d.contains("F DMA 0 0 1 1 1\nF DMA 1 0 1 2 2\n"), "{d}");
    assert!(d.contains("T 4\n"), "{d}");
    // A2: the M request → the CLAIM NOCLAIM gate → the STEAL.
    assert!(d.contains("A alloc-syn-steal\n"), "{d}");
    assert!(d.contains("Q 0 8 0 1 2\nR DMA 10\nT 1\n"), "{d}");
    // A3: the FULL claim.
    assert!(d.contains("A alloc-syn-claim-full\n"), "{d}");
    assert!(
        d.contains("F DMA 9 1 1 512 200\nQ 9 0 0 0 2\nR DMA 200\nT 512\n"),
        "{d}"
    );
    // A4: the PARTIAL claim WITH the block move.
    assert!(d.contains("A alloc-syn-claim-partial\n"), "{d}");
    assert!(d.contains("R DMA 210\nF DMA 0 0 15 15 211"), "{d}");
    assert!(d.contains("F DMA 4 0 1 16 200\nT 32\n"), "{d}");
    // A5: the claim threshold FAIL → the STEAL.
    assert!(d.contains("A alloc-syn-claim-threshold-fail\n"), "{d}");
    assert!(d.contains("Q 4 8 0 1 2\nR DMA 0\nT 16\n"), "{d}");
    // A6: the multi-zone zonelist.
    assert!(
        d.contains("A alloc-syn-multizone\nZ DMA 0 fff\nZ DMA32 1000 1fff\n"),
        "{d}"
    );
    assert!(d.contains("Q 0 4 0 0 1\nR DMA32 1388\n"), "{d}");
    assert!(
        d.contains("F DMA32 0 0 1 1 1389\nF DMA32 1 0 1 2 138a\nT 8\n"),
        "{d}"
    );
    // A7: the zone-straddle guard → the STEAL.
    assert!(d.contains("A alloc-syn-straddle-steal\n"), "{d}");
    assert!(
        d.contains("R DMA32 1300\nF DMA32 0 1 1 1 1301\nF DMA32 1 1 1 2 1302\nT 4\n"),
        "{d}"
    );
    // A8: the watermark-fail path → NULL.
    assert!(d.contains("A alloc-syn-null\n"), "{d}");
    assert!(
        d.contains("Q 9 8 0 1 2\nR - -\nF DMA 0 1 1 1 40\nT 1\n"),
        "{d}"
    );
    // B-alloc-1: the layout-back FULL claim.
    assert!(
        d.contains("A alloc-lay-b4-o9\nZ DMA32 1000 17ff\nF DMA32 10 1 2 2048 1000 1400\n"),
        "{d}"
    );
    assert!(
        d.contains("R DMA32 1000\nF DMA32 9 0 1 512 1200\nF DMA32 10 1 1 1024 1400\nT 2048\n"),
        "{d}"
    );
    // B-alloc-2: the layout-back smallest-fit + order-10 expand.
    assert!(d.contains("A alloc-lay-b4-expand\n"), "{d}");
    assert!(d.contains("R DMA32 1000\nF DMA32 0 1 1 1 1001\n"), "{d}");
    assert!(
        d.contains("F DMA32 9 1 1 512 1200\nF DMA32 10 1 1 1024 1400\nT 2048\n"),
        "{d}"
    );
    // A9: the ALLOC_NOFRAGMENT gate → NULL, lists unchanged.
    assert!(d.contains("A alloc-syn-nofragment\n"), "{d}");
    assert!(
        d.contains("Q 0 0 100 0 2\nR - -\nF DMA 4 2 1 16 0\nT 16\n"),
        "{d}"
    );
    // A10: the multi-Q accumulation.
    assert!(d.contains("A alloc-lay-b4-multi\n"), "{d}");
    assert!(d.contains("Q 1 8 0 1 2\nR DMA32 1002\n"), "{d}");
    assert!(d.contains("Q 8 0 0 0 2\nR DMA32 1400\n"), "{d}");
    assert!(
        d.contains("F DMA32 8 0 1 256 1500\nF DMA32 8 1 1 256 1100\n"),
        "{d}"
    );
    assert!(
        d.contains("F DMA32 9 0 1 512 1600\nF DMA32 9 1 1 512 1200\nT 2048\n"),
        "{d}"
    );
    // A11/A12: the LRU-mark claim-vs-steal pair.
    assert!(
        d.contains("A alloc-syn-lru-claim-met\nZ DMA 0 7ff\nF DMA 4 0 2 32 0 10\n"),
        "{d}"
    );
    assert!(d.contains("F DMA 4 1 1 16 10\nT 32\n"), "{d}");
    assert!(d.contains("A alloc-syn-lru-claim-fail\n"), "{d}");
    assert!(d.contains("F DMA 4 0 1 16 10\nT 32\n"), "{d}");
    // A13: the consumer flow.
    assert!(
        d.contains("A alloc-syn-lru-consumer-flow\nZ DMA 0 7ff\nF DMA 4 0 3 48 0 10 20\n"),
        "{d}"
    );
    assert!(d.contains("F DMA 4 0 2 32 10 20\n"), "{d}");
    assert!(d.contains("R DMA 10\nF DMA 4 1 1 16 20\nT 48\n"), "{d}");
    // A14/A15: the alike-reduced vs alike-met pair.
    assert!(
        d.contains("A alloc-syn-lru-alike-reduced\nZ DMA 0 7ff\nF DMA 2 1 1 4 64\n"),
        "{d}"
    );
    assert!(
        d.contains("Q 0 0 0 0 2\nR DMA 64\nF DMA 0 1 1 1 65\nF DMA 1 1 1 2 66\nT 4\n"),
        "{d}"
    );
    assert!(d.contains("A alloc-syn-lru-alike-met\n"), "{d}");
    assert!(
        d.contains("R DMA 64\nF DMA 0 0 1 1 65\nF DMA 1 0 1 2 66\nT 4\n"),
        "{d}"
    );
    // B1-B6: the W-record scenarios (the F.4b object runtime free).
    assert!(
        d.contains("A alloc-syn-w-loop\nZ DMA 0 3ff\nF DMA 2 1 1 4 0\n"),
        "{d}"
    );
    assert!(d.contains("W 0 0\nP 0 0 1 0 0\nF DMA 2 0 1 4 0\n"), "{d}");
    assert!(d.contains("A alloc-syn-w-tail\n"), "{d}");
    assert!(
        d.contains("W 0 0\nP 0 0 1 0 0\nF DMA 2 0 2 8 14 0\n"),
        "{d}"
    );
    assert!(d.contains("A alloc-syn-w-head\n"), "{d}");
    assert!(
        d.contains("W 0 0\nP 0 0 1 0 0\nF DMA 2 0 2 8 0 14\n"),
        "{d}"
    );
    assert!(d.contains("A alloc-syn-w-direct\n"), "{d}");
    assert!(
        d.contains("W 10 4\nP 0 0 0 0 0\nF DMA 4 0 1 16 10\n"),
        "{d}"
    );
    assert!(d.contains("A alloc-syn-w-lru\n"), "{d}");
    assert!(
        d.contains("W 0 0\nP 0 0 1 0 0\nF DMA 0 0 1 1 0\nF DMA 1 0 1 2 2\nT 4\n"),
        "{d}"
    );
    assert!(d.contains("A alloc-syn-w-highorder\n"), "{d}");
    assert!(d.contains("W 0 2\nP 0 0 4 1 0\nF DMA 2 0 1 4 0\n"), "{d}");
    assert!(
        d.contains("W 10 2\nP 0 0 8 1 0\nF DMA 2 0 2 8 10 0\nT 8\n"),
        "{d}"
    );

    if let Ok(p) = env::var("FERRINUX_BUDDYOBJALLOC_DUMP") {
        fs::write(&p, dump).unwrap_or_else(|e| panic!("write dump {}: {}", p, e));
    }
}
