// SPDX-License-Identifier: GPL-2.0-only
//! M-B.11c-c buddy ALLOCATION-path oracle differential (Rust side):
//! parses the SHARED scenario corpus (tools/oracle/buddy-alloc/
//! scenarios.txt) and runs every scenario through the [`buddy`]
//! allocation model (M-B.11c-b — the alloc chain transcription;
//! M-B.12b — the runtime free entry), emitting the canonical dump
//! (A/Z/F/Q/R/W/P/T records) that the C oracle (tools/oracle/
//! buddy-alloc/) must match byte-for-byte (run.sh diffs them).
//!
//! DESIGN BOUNDARY: this file is the DUMP MIRROR only — the corpus
//! parsing + the A/Z/F/Q/R/T emission (the dump format is
//! oracle_main.c run_alloc_scenario-authoritative) + the two corpus
//! families (design §3.10 D22):
//!   - synthetic-list: the I records hand-build the per-(zone, order,
//!     mt) list state (the harness inserts list_add_tail in the given
//!     head-first order — the mirror's push_tail in the same order
//!     reproduces it: the model's Vec[0] IS the list head);
//!   - layout-back: the boot free path OVER REAL PAGE OBJECTS (the
//!     F.3e re-anchor — was the retired count model + the ListSink
//!     log; the OBJECT walk carries the real intrusive list order —
//!     the buddy_obj_oracle_dump C↔object triangle pins it, and the
//!     F.3d payload bridge seeds the same way) produces the lists;
//!     the mirror seeds the alloc model from the object walk (the
//!     D21 block-list representation reconciliation — the M-B.11d
//!     payload bridge is the same transcription).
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
    zone_spans, AllocContext, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MAX_NR_ZONES,
    MIGRATE_MOVABLE, MIGRATE_TYPES, NR_PAGE_ORDERS, NR_SECTION_ROOTS, PAGEBLOCK_NR_PAGES,
    PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_MOVABLE,
};

/// The host-test instantiation (the M-B.11d-d const-generic CAP —
/// 64 = the M-B.11c footprint; the payload runs
/// `BuddyAllocModel<ALLOC_LIST_CAP>` (1024 — the boot-matrix bound).
/// Capacity does not affect behavior below the bound — the corpus
/// states are ≪ 64 (the differential is capacity-neutral; the
/// boot matrix is the empirical CAP-1024 test); the 1.4 MB CAP-1024
/// model would overflow the 2 MiB libtest thread stack).
const TEST_CAP: usize = 64;
type BuddyAllocModel = buddy::BuddyAllocModel<TEST_CAP>;
use memblock::RegionList;
use std::collections::{HashMap, HashSet};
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
    /// The X marks attached to this request (the X lines preceding it
    /// in the stream — M-B.11d-c; applied immediately before the
    /// allocation the marks may feed).
    pre_marks: Vec<u64>,
}

/// The unified record stream (M-B.12c — design §3.11.2): the Q
/// records (allocation) and the W records (runtime free) INTERLEAVE
/// — stream order. The Q-only scenarios' dump output is byte-
/// identical (the restructure is output-neutral).
enum Record {
    Q(AllocReq),
    /// W <pfn> <order> — the runtime free record (the order explicit
    /// — the baseline frees at the given order, __free_pages :5655).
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
    /// The unified record stream (M-B.12c — Q/W interleaved).
    records: Vec<Record>,
    /// The trailing X marks (after the last Q — M-B.11d-c: the
    /// model's mark_page_lru checks still run; no observable dump
    /// effect — no prep_move follows).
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
    // The pending X run (M-B.11d-c): the X lines accumulate here;
    // the next Q attaches them to the request; the scenario end
    // (S/EOF) leaves them as the trailing (post) marks — the harness
    // (oracle_main.c main) is authoritative for the stream semantics.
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
                // The pending X run (if any) belongs to the previous
                // scenario (trailing X records — M-B.11d-c).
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
                // X <pfn> [<pfn>...] — the LRU-allocated marks
                // (M-B.11d-c; the grammar header: stream order — the
                // run attaches to the NEXT Q; trailing runs are the
                // scenario's post marks).
                let pfns: Vec<u64> = args.split_whitespace().map(parse_num).collect();
                assert!(!pfns.is_empty(), "X without pfns: {line}");
                pending_x.extend(pfns);
            }
            'Q' => {
                let mut it = args.split_whitespace();
                let order = parse_num(it.next().expect("Q order"));
                let gfp = parse_num(it.next().expect("Q gfp"));
                let flags = parse_num(it.next().expect("Q flags"));
                // The pending X run attaches to THIS request
                // (stream order — the harness is authoritative).
                let pre_marks = std::mem::take(&mut pending_x);
                cur.as_mut().unwrap().records.push(Record::Q(AllocReq {
                    order,
                    gfp,
                    flags,
                    pre_marks,
                }));
            }
            'W' => {
                // W <pfn> <order> — the runtime free record
                // (M-B.12c — stream order; W records do NOT receive
                // X attachment — design §3.11.2 point 4).
                let mut it = args.split_whitespace();
                let pfn = parse_num(it.next().expect("W pfn"));
                let order = parse_num(it.next().expect("W order"));
                cur.as_mut().unwrap().records.push(Record::W { pfn, order });
            }
            other => panic!("unknown tag {other}: {line}"),
        }
    }
    // The trailing X run (after the last Q) belongs to the last
    // scenario (M-B.11d-c).
    if let Some(sc) = cur.as_mut() {
        sc.post_marks.append(&mut pending_x);
    }
    if let Some(sc) = cur.take() {
        out.push(sc);
    }
    out
}

// ---------------------------------------------------------------------------
// The sparse fixture (the F.3e layout-back seed producer — the
// buddy_obj_oracle_dump pattern, legs INDEPENDENT by deliberate
// duplication): real memblocks_present + sparse_init walks over a
// leaked zeroed backing (root table + usemaps + one PMD memmap block
// per present section — real identity addresses); the object free
// path runs over it and the intrusive-list walks seed the alloc
// model.
// ---------------------------------------------------------------------------

/// Synthetic stable zone-base identity address (list heads are
/// address-compared, never dereferenced; the arena blocks are REAL —
/// the fixture below runs the sparse walks over leaked heap).
const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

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

    // The pageblock mt map seed (M-B.12c — the memmap walk product —
    // M-B.11b's memmap_mt_walk, free.rs :610-650: per memory range ×
    // populated zone — the clamped [lo, hi) — the pageblock-aligned
    // pfns → MIGRATE_MOVABLE (the mobility flag 0 at memmap time —
    // build_all_zonelists runs AFTER, the boot order)). The harness's
    // memmap_init runs it in BOTH families (run_layout step 3); the
    // W path READS the map (get_pfnblock_migratetype — the mt for the
    // free — the merge guard + the insert) → the mirror seeds it (the
    // layout-back family's freemodel.run carries the same product —
    // the direct seed reproduces it identically — the walk writes
    // MOVABLE throughout its domain; the M-B.11d payload bridge's
    // seed_pageblock_mt pattern — no force at walk time).
    for &(base, size) in &sc.memory {
        let rs = memblock::pfn_up(base);
        let re = memblock::pfn_down(base.wrapping_add(size));
        if rs >= re {
            continue;
        }
        for zone in 0..MAX_NR_ZONES {
            if zone == ZONE_MOVABLE || zones.zone_present[zone] == 0 {
                continue;
            }
            let zstart = zones.zone_start[zone];
            let zend = zstart + zones.zone_spanned[zone];
            let lo = rs.max(zstart);
            let hi = re.min(zend);
            if lo >= hi {
                continue;
            }
            let mut pfn = lo.div_ceil(PAGEBLOCK_NR_PAGES) * PAGEBLOCK_NR_PAGES;
            while pfn < hi {
                model
                    .seed_pageblock_mt(pfn, MIGRATE_MOVABLE)
                    .unwrap_or_else(|e| panic!("{}: seed_pageblock_mt {pfn:#x}: {e:?}", sc.name));
                pfn += PAGEBLOCK_NR_PAGES;
            }
        }
    }
    // The mobility gate (the build_all_zonelists product — page_alloc.c
    // :6196-6199 — vm_total < PAGEBLOCK_NR_PAGES * MIGRATE_TYPES → the
    // flag — the shared `mobility_disabled_from_present` fold). The
    // set_pageblock_migratetype force (the claim writes + the free
    // path's change_pageblock_range) reads it — the harness carries it
    // in BOTH families (run_layout step 4 — AFTER the memmap walk).
    let mobility_disabled = buddy::mobility_disabled_from_present(&zones.zone_present);
    model.set_mobility_disabled(mobility_disabled);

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
                model.push_tail(zone, order, mt, pfn).unwrap_or_else(|e| {
                    panic!(
                        "{}: push_tail ({zone},{order},{mt},{pfn:#x}): {e:?}",
                        sc.name
                    )
                });
            }
        }
        pre_total = sum_listed(&model);
    } else {
        // Layout-back: the boot free path OVER REAL PAGE OBJECTS
        // (the F.3e re-anchor — was the retired count model + the
        // ListSink replay) + the object-walk seed (the D21 block-list
        // reconciliation — the F.3d payload bridge's walk-in-list-
        // order seeding is the same transcription; the object-vs-C
        // byte triangle in buddy_obj_oracle_dump pins that this order
        // is the C oracle's list order).
        assert!(
            !sc.memory.is_empty(),
            "{}: layout-back scenario needs an R layout",
            sc.name
        );
        let arena = PageArena::new(sparse_backing(&memory));
        let mut obj =
            BuddyObjModel::new(ZONE_BASE, arena, page_window(), &zones, mobility_disabled);
        obj.memmap_init(&memory, max_pfn)
            .unwrap_or_else(|e| panic!("{}: memmap_init: {e:?}", sc.name));
        obj.memmap_init_reserved_pages(&reserved, max_pfn)
            .unwrap_or_else(|e| panic!("{}: reserved: {e:?}", sc.name));
        let freed = obj
            .memblock_free_all(&memory, &reserved, max_low)
            .unwrap_or_else(|e| panic!("{}: object free path fail-loud: {e:?}", sc.name));
        for zone in 0..MAX_NR_ZONES {
            for order in 0..NR_PAGE_ORDERS {
                for mt in 0..MIGRATE_TYPES {
                    if let Err(e) = obj.walk_free_list(zone, order, mt, |pfn| {
                        model.push_tail(zone, order, mt, pfn).unwrap_or_else(|e| {
                            panic!("{}: seed ({zone},{order},{mt},{pfn:#x}): {e:?}", sc.name)
                        });
                        Ok(())
                    }) {
                        panic!("{}: object walk: {e:?}", sc.name);
                    }
                }
            }
        }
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

    // Z lines: the populated zone spans (the C harness's Z dump —
    // spanned != 0; ZONE_MOVABLE never populated — the harness skips
    // it).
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

    // The F dump (the INITIAL state — then after EVERY allocation):
    // the non-empty lists (zone-major, order, mt ascending; head-first).
    let dump_lists = |m: &BuddyAllocModel, out: &mut String| {
        for (zone, &name) in ZONE_NAMES.iter().enumerate() {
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
                    out.push_str(&format!("F {name} {order} {mt} {cnt} {}", cnt << order));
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

    // The record stream (M-B.12c — the unified Q/W sequence).
    let mut sum_allocated = 0u64;
    // The marked set (the W record's lru_marked driver — design
    // §3.11.2): the X runs insert (the harness sets the real PageLRU
    // flag); a W consumes (the model's free_page unmarks — the
    // counter-only table cannot self-condition per-pfn — M-B.11d-b
    // recorded; the unmark fail-loud backstops a divergence —
    // LruNotMarked). The harness's prepare clears the flag
    // unconditionally (PAGE_FLAGS_CHECK_AT_PREP ⊇ PG_lru — page-
    // flags.h:1186-1187); a clean corpus passes both (the mark/unmark
    // balance).
    let mut marked: HashSet<u64> = HashSet::new();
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

    for rec in &sc.records {
        let rq = match rec {
            Record::Q(rq) => rq,
            Record::W { pfn, order } => {
                // The W record (M-B.12c — the runtime free).
                let lru_marked = marked.remove(pfn);
                // The W echo (the harness apply_w_record — the
                // request line — pfn hex / order decimal).
                out.push_str(&format!("W {pfn:x} {order}\n"));
                model
                    .free_page(*pfn, *order as u32, lru_marked)
                    .unwrap_or_else(|e| panic!("{}: W {pfn:#x} order {order}: {e:?}", sc.name));
                // The P record (the pcp pass-through structural
                // check — count == 0 + lens_sum == 0 — the drain-1
                // bound; the state-only fields' evolution — the
                // M-B.12a §3.11 resolutions 2/3).
                let p = model.pcp();
                let lens_sum: usize = p.lens.iter().sum();
                out.push_str(&format!(
                    "P {} {} {} {} {}\n",
                    p.count, lens_sum, p.free_count, p.flags, p.alloc_factor
                ));
                // The conservation (the allocated decrement — the
                // return; the same invariant as the Q path).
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
        };

        // The X marks attached to this request (M-B.11d-c — stream
        // order: applied immediately before the allocation the marks
        // may feed — prep_move's num_movable reads them mid-claim).
        // The model's mark_page_lru fail-louds on ITS visible state
        // (free coverage / capacity / pigeonhole); the harness
        // checks the memmap side (Reserved / PageBuddy / double-mark)
        // — the asymmetry is recorded in apply_x_marks (oracle_main.c).
        for &pfn in &rq.pre_marks {
            model
                .mark_page_lru(pfn)
                .unwrap_or_else(|e| panic!("{}: X mark {pfn:#x}: {e:?}", sc.name));
            marked.insert(pfn);
        }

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

        // The per-alloc conservation (design D22 :1482-1483 —
        // fail-loud): Σ listed + Σ allocated == the pre-alloc total.
        // (The C side also checks Σ vmstat == Σ listed — the model has
        // no vmstat; recorded.)
        let listed = sum_listed(&model);
        assert_eq!(
            listed + sum_allocated,
            pre_total,
            "{}: alloc conservation FAIL: {listed} + {sum_allocated} != {pre_total}",
            sc.name
        );

        dump_lists(&model, &mut out);
    }

    // Trailing X marks (after the last Q — M-B.11d-c: the model's
    // checks still run; no observable dump effect — no prep_move
    // follows). The marked-set insert (the W records all processed —
    // a trailing mark feeding a W would be caught by the harness's
    // PageBuddy check against the freed page — design §3.11.2 point
    // 4).
    for &pfn in &sc.post_marks {
        model
            .mark_page_lru(pfn)
            .unwrap_or_else(|e| panic!("{}: X mark {pfn:#x}: {e:?}", sc.name));
        marked.insert(pfn);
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

    // Sanity pins INDEPENDENT of the oracle binary (the hand
    // derivations pinned in scenarios.txt — the oracle dump is the
    // authority for the byte-exact comparison; the B4/B8 first-pass
    // slips were caught by the oracle cross-check, the recorded
    // instance of the M-B.9c precedent).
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
    // A2: the M request → the CLAIM NOCLAIM gate → the STEAL (no block
    // move — the U page leaves its list; the lists end empty).
    assert!(d.contains("A alloc-syn-steal\n"), "{d}");
    assert!(d.contains("Q 0 8 0 1 2\nR DMA 10\nT 1\n"), "{d}");
    // A3: the FULL claim (current_order 9 >= pageblock_order — the del
    // uses block_type M, the expand start_type U; nr_added 0).
    assert!(d.contains("A alloc-syn-claim-full\n"), "{d}");
    assert!(
        d.contains("F DMA 9 1 1 512 200\nQ 9 0 0 0 2\nR DMA 200\nT 512\n"),
        "{d}"
    );
    // A4: the PARTIAL claim WITH the block move (the 32 free pages
    // M→U; the o4 block 0x200 + the 15 remaining o0 pages 0x211..0x21f).
    assert!(d.contains("A alloc-syn-claim-partial\n"), "{d}");
    assert!(d.contains("R DMA 210\nF DMA 0 0 15 15 211"), "{d}");
    assert!(d.contains("F DMA 4 0 1 16 200\nT 32\n"), "{d}");
    // A5: the claim threshold FAIL (16 + 0 < 256 — M start: alike =
    // movable 0) → the STEAL (the U o4 block splits, nr_added 0).
    assert!(d.contains("A alloc-syn-claim-threshold-fail\n"), "{d}");
    assert!(d.contains("Q 4 8 0 1 2\nR DMA 0\nT 16\n"), "{d}");
    // A6: the multi-zone zonelist (DMA32 first — __GFP_DMA32 highest
    // DMA32; the DMA block stays; the DMA32 claim + expand).
    assert!(
        d.contains("A alloc-syn-multizone\nZ DMA 0 fff\nZ DMA32 1000 1fff\n"),
        "{d}"
    );
    assert!(d.contains("Q 0 4 0 0 1\nR DMA32 1388\n"), "{d}");
    assert!(
        d.contains("F DMA32 0 0 1 1 1389\nF DMA32 1 0 1 2 138a\nT 8\n"),
        "{d}"
    );
    // A7: the zone-straddle guard (the DMA32 end 0x1387 — the pageblock
    // [0x1200, 0x1400) straddles → the claim NULL → the STEAL).
    assert!(d.contains("A alloc-syn-straddle-steal\n"), "{d}");
    assert!(
        d.contains("R DMA32 1300\nF DMA32 0 1 1 1 1301\nF DMA32 1 1 1 2 1302\nT 4\n"),
        "{d}"
    );
    // A8: the watermark-fail path → NULL (the order-9 request with one
    // o0 page; the lists unchanged).
    assert!(d.contains("A alloc-syn-null\n"), "{d}");
    assert!(
        d.contains("Q 9 8 0 1 2\nR - -\nF DMA 0 1 1 1 40\nT 1\n"),
        "{d}"
    );
    // B-alloc-1: the layout-back FULL claim (the boot free path's two
    // o10 M blocks; the o9 U half 0x1200 → list[9][U]).
    assert!(
        d.contains("A alloc-lay-b4-o9\nZ DMA32 1000 17ff\nF DMA32 10 1 2 2048 1000 1400\n"),
        "{d}"
    );
    assert!(
        d.contains("R DMA32 1000\nF DMA32 9 0 1 512 1200\nF DMA32 10 1 1 1024 1400\nT 2048\n"),
        "{d}"
    );
    // B-alloc-2: the layout-back smallest-fit + the order-10 expand
    // cascade (the 10 lower-order M lists, one block each).
    assert!(d.contains("A alloc-lay-b4-expand\n"), "{d}");
    assert!(d.contains("R DMA32 1000\nF DMA32 0 1 1 1 1001\n"), "{d}");
    assert!(
        d.contains("F DMA32 9 1 1 512 1200\nF DMA32 10 1 1 1024 1400\nT 2048\n"),
        "{d}"
    );
    // A9: the ALLOC_NOFRAGMENT gate (the claim min_order 9 — the o4 R
    // block not scanned; the steal skipped) → NULL, lists unchanged.
    assert!(d.contains("A alloc-syn-nofragment\n"), "{d}");
    assert!(
        d.contains("Q 0 0 100 0 2\nR - -\nF DMA 4 2 1 16 0\nT 16\n"),
        "{d}"
    );
    // A10: the multi-Q accumulation (the expand cascade + the o1
    // smallest-hit + the FULL claim with the mixed-mt o8/o9 lists).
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
    // M-B.11d-c — the X-record scenarios (the page-state discipline
    // lifted). The A11/A12 and A14/A15 PAIRS: identical state +
    // request, the ONLY difference the LRU marks → the claim-vs-steal
    // divergence in the post-state's mt field (the pins below anchor
    // on the diverging F records).
    // A11: the marks MET the threshold (32 + 240 = 272 >= 256 — M
    // start: alike = movable) → the claim MOVED both U blocks; the
    // head was consumed → the post-state M o4 = [16] (mt 1).
    assert!(
        d.contains("A alloc-syn-lru-claim-met\nZ DMA 0 7ff\nF DMA 4 0 2 32 0 10\n"),
        "{d}"
    );
    assert!(d.contains("F DMA 4 1 1 16 10\nT 32\n"), "{d}");
    // A12 (control): no marks → 32 + 0 < 256 → the STEAL took only
    // the head → the post-state U o4 = [16] (mt 0).
    assert!(d.contains("A alloc-syn-lru-claim-fail\n"), "{d}");
    assert!(d.contains("F DMA 4 0 1 16 10\nT 32\n"), "{d}");
    // A13: the consumer flow — Q1 steal (48 + 0 < 256), the marks
    // (pfn 0 allocated-by-Q1 + 240 fiat = 241), Q2 claim MET (32 +
    // 241 = 273 >= 256) → the head @16 consumed → the post-state M
    // o4 = [32].
    assert!(
        d.contains("A alloc-syn-lru-consumer-flow\nZ DMA 0 7ff\nF DMA 4 0 3 48 0 10 20\n"),
        "{d}"
    );
    assert!(d.contains("F DMA 4 0 2 32 10 20\n"), "{d}"); // post Q1
    assert!(d.contains("R DMA 10\nF DMA 4 1 1 16 20\nT 48\n"), "{d}"); // post Q2
                                                                       // A14: 257 marks → alike = 512 - 261 = 251 → 4 + 251 = 255 < 256
                                                                       // → the claim FAILED → the steal's expand halves on the M lists
                                                                       // (mt 1).
    assert!(
        d.contains("A alloc-syn-lru-alike-reduced\nZ DMA 0 7ff\nF DMA 2 1 1 4 64\n"),
        "{d}"
    );
    assert!(
        d.contains("Q 0 0 0 0 2\nR DMA 64\nF DMA 0 1 1 1 65\nF DMA 1 1 1 2 66\nT 4\n"),
        "{d}"
    );
    // A15 (control): no marks → alike 508 → 512 >= 256 → the claim
    // MOVED the block to U → the expand halves on the U lists (mt 0).
    assert!(d.contains("A alloc-syn-lru-alike-met\n"), "{d}");
    assert!(
        d.contains("R DMA 64\nF DMA 0 0 1 1 65\nF DMA 1 0 1 2 66\nT 4\n"),
        "{d}"
    );
    // M-B.12c — the W-record scenarios (the runtime free path; the
    // hand derivations pinned in scenarios.txt — the dump above is
    // the oracle-authoritative cross-check).
    // B1: the D21 runtime-owner loop (Q → W → Q → W — the freed
    // block returns to buddy and re-allocates; the P record's
    // free_count 1 after BOTH Ws — the alloc-side rmqueue_pcplist
    // `free_count >>= 1` (:3418 — MODELED in the M-B.12c update)
    // halves between them: W1 += 1 → 1; Q2 >>= 1 → 0; W2 += 1 → 1).
    assert!(
        d.contains("A alloc-syn-w-loop\nZ DMA 0 3ff\nF DMA 2 1 1 4 0\n"),
        "{d}"
    );
    assert!(d.contains("W 0 0\nP 0 0 1 0 0\nF DMA 2 0 1 4 0\n"), "{d}");
    // B2: the buddy_merge_likely TRUE branch (the next-higher-order
    // buddy @8 free → the TAIL insert — 20 (0x14) stays head, 0
    // appended: "F DMA 2 0 2 8 14 0").
    assert!(d.contains("A alloc-syn-w-tail\n"), "{d}");
    assert!(
        d.contains("W 0 0\nP 0 0 1 0 0\nF DMA 2 0 2 8 14 0\n"),
        "{d}"
    );
    // B3 (control): the buddy_merge_likely FALSE branch (no o3 @8 —
    // the HEAD insert — 0 precedes 20: "F DMA 2 0 2 8 0 14").
    assert!(d.contains("A alloc-syn-w-head\n"), "{d}");
    assert!(
        d.contains("W 0 0\nP 0 0 1 0 0\nF DMA 2 0 2 8 0 14\n"),
        "{d}"
    );
    // B4: the direct path (order 4 > 3 — the pcp gate false →
    // split_large_buddy) — the P record ALL ZEROS (the direct path
    // BYPASSES the pcp — no commit — free_count/flags/alloc_factor
    // unchanged).
    assert!(d.contains("A alloc-syn-w-direct\n"), "{d}");
    assert!(
        d.contains("W 10 4\nP 0 0 0 0 0\nF DMA 4 0 1 16 10\n"),
        "{d}"
    );
    // B5: the LRU mark → Q → W flow (the prepare PG_lru clear + the
    // model's conditional unmark — the wiring balance; the W's
    // to_tail TRUE — the check 2 at o1 PageBuddy from Q1's expand).
    assert!(d.contains("A alloc-syn-w-lru\n"), "{d}");
    assert!(
        d.contains("W 0 0\nP 0 0 1 0 0\nF DMA 0 0 1 1 0\nF DMA 1 0 1 2 2\nT 4\n"),
        "{d}"
    );
    // B6: the high-order pcp frees (order 2 — the resolution-3
    // bound: the second W's free_high TRUE → to_free = min(4, 32) =
    // 4 — but the pcp->count == 0 break bounds the net effect to ONE
    // page; the P free_count 4 → 8; the F HEAD insert "10 0" — 16
    // precedes 0).
    assert!(d.contains("A alloc-syn-w-highorder\n"), "{d}");
    assert!(d.contains("W 0 2\nP 0 0 4 1 0\nF DMA 2 0 1 4 0\n"), "{d}");
    assert!(
        d.contains("W 10 2\nP 0 0 8 1 0\nF DMA 2 0 2 8 10 0\nT 8\n"),
        "{d}"
    );

    if let Ok(p) = env::var("FERRINUX_BUDDYALLOC_DUMP") {
        fs::write(&p, dump).unwrap_or_else(|e| panic!("write dump {}: {}", p, e));
    }
}
