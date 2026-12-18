// SPDX-License-Identifier: GPL-2.0-only
//! M-B.9c zone/memmap oracle differential (Rust side): parses the
//! SHARED scenario corpus (tools/oracle/zone-memmap/scenarios.txt) and
//! runs every scenario through a clearly-labeled mirror of the zone/
//! memmap computation chain (design docs/design/x86-memory-slice.md
//! §3.8), emitting the canonical dump that the C oracle
//! (tools/oracle/zone-memmap/) must match byte-for-byte (run.sh diffs
//! them).
//!
//! DESIGN BOUNDARY (design §3.8): the mirror below mirrors the FROZEN C
//! control flow (citations inline) — the same transcription layering as
//! the reservation-flows precedent: the PAYLOAD's emission unit
//! (kernel-x86-64/src/main.rs, mb9_end_ram_pfn / mb9_print_last_pfn /
//! mb9_numa_fallback_prints / mb9_zone_cluster / mb9_valid_pfn_count /
//! mb9_emit_unavailable) is the same transcription reviewed against the
//! same citations — the mirror-vs-payload layering residual is recorded
//! (initrd-oracle precedent; trigger: any future edit to either side
//! without the other; the M-B.9b boot evidence — zonemap byte-exact ×4
//! configs — pins the payload on the QEMU facts). The mirror's
//! formatters mirror the payload's ConsoleOut formatters (hash018llx /
//! hashlx / str_pad8 / dec_width — boot-verified) with the kernel's
//! printf semantics (the M-B.5a finding: the kernel emits the base-16
//! SPECIAL prefix UNCONDITIONALLY — Rust `{:#x}` matches, zero -> "0x0").
//!
//! The corpus E lines are the POST-trim e820 table state (the baseline
//! prints PRE-trim; trim_bios_range setup.c:1031 precedes the :1046
//! walk). The R lines are the FINAL post-ingest memory state (nid 0 —
//! the NUMA-flow result, design §3.8 D7).
//!
//! M-B.10 (design §3.9 D14): the dump also carries the zonelist window
//! records — the four mm_core_init prints (Fallback / Built / Policy
//! zone / mem auto-init) + the G guard records (check_highest_zone
//! invoked directly on the scenario's final policy — the Movable-
//! populated domain is out-of-corpus, D9). Derivations are pinned in
//! scenarios.txt (hand-derived FIRST; the first-pass arithmetic slips
//! in the S1/S2/S3/S4/S8 pins were caught by the oracle cross-check —
//! the frozen fragments are the authority; the reservation-flows
//! precedent applies).

use memblock::{pfn_down, pfn_up};
use std::env;
use std::fs;

// ---------------------------------------------------------------------------
// Constants (frozen cites — the same set the C harness uses).
// ---------------------------------------------------------------------------

const PAGE_SHIFT: u32 = 12;
/// MAX_ARCH_PFN (x86_64) = MAXMEM>>PAGE_SHIFT (e820.c:854; MAXMEM =
/// 1<<MAX_PHYSMEM_BITS pgtable_64_types.h:96; MAX_PHYSMEM_BITS = 46
/// non-L5 sparsemem.h:30) — D10 hardware-derived.
const MAX_ARCH_PFN: u64 = 0x4_0000_0000;
/// dma.h:74/77.
const MAX_DMA_PFN: u64 = 0x1000;
const MAX_DMA32_PFN: u64 = 0x10_0000;
/// sparsemem.h:28 (SECTION_SIZE_BITS 27) -> PFN_SECTION_SHIFT 15;
/// mmzone.h:1962 PAGES_PER_SECTION.
const SECTION_SHIFT: u32 = 15;
const PAGES_PER_SECTION: u64 = 1 << SECTION_SHIFT;
/// kernel/bounds.c:21 MAX_NR_ZONES = __MAX_NR_ZONES (mmzone.h:898-973;
/// HIGHMEM/DEVICE config-excluded).
const MAX_NR_ZONES: usize = 4;
const ZONE_MOVABLE: usize = 3;
/// nodemask_types.h:13 MAX_NUMNODES = 1 << NODES_SHIFT (6).
const _MAX_NUMNODES: usize = 64;
/// page_alloc.c:246-260 zone_names (config-excluded entries dropped).
const ZONE_NAMES: [&str; 4] = ["DMA", "DMA32", "Normal", "Movable"];
/// The harness section-table cap (oracle_main.c HARNESS_SECTIONS) —
/// corpus sections fit (max 0xC7); recorded.
const HARNESS_SECTIONS: usize = 256;
/// ZONE_NORMAL / ZONE_DMA (the enum values the G records reference —
/// mmzone.h:898-973; ZONE_MOVABLE above).
const ZONE_NORMAL: usize = 2;
const ZONE_DMA: usize = 0;
/// M-B.10 (design §3.9 step 4): pageblock_nr_pages = 1 <<
/// pageblock_order; pageblock_order = MIN_T(unsigned int,
/// HUGETLB_PAGE_ORDER, PAGE_BLOCK_MAX_ORDER) (pageblock-flags.h:60 —
/// CONFIG_HUGETLB_PAGE=y, HUGETLB_PAGE_SIZE_VARIABLE unset;
/// HUGETLB_PAGE_ORDER = HPAGE_SHIFT - PAGE_SHIFT = 21 - 12 = 9,
/// page_types.h:20-23; PAGE_BLOCK_MAX_ORDER = CONFIG_PAGE_BLOCK_MAX_
/// ORDER = 10, mmzone.h:42-45) -> MIN(9, 10) = 9.
const MB10C_PAGEBLOCK_NR_PAGES: u64 = 1 << 9;
/// MIGRATE_TYPES = 4 (mmzone.h:118-143: UNMOVABLE/MOVABLE/RECLAIMABLE/
/// HIGHATOMIC = PCPTYPES = 3; CONFIG_CMA not set -> no MIGRATE_CMA;
/// CONFIG_MEMORY_ISOLATION not set -> no MIGRATE_ISOLATE).
const MB10C_MIGRATE_TYPES: u64 = 4;

// ---------------------------------------------------------------------------
// Corpus parsing (grammar: scenarios.txt header; the C harness
// oracle_main.c is authoritative for the semantics).
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct E820E {
    addr: u64,
    size: u64,
    typ: u32,
}

#[derive(Default)]
struct Scenario {
    name: String,
    e820: Vec<E820E>,
    regions: Vec<(u64, u64)>,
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
                assert_eq!(kind, "zone", "unknown kind: {line}");
                cur = Some(Scenario {
                    name: name.to_string(),
                    ..Default::default()
                });
            }
            'E' => {
                let mut it = args.split_whitespace();
                let e = E820E {
                    addr: parse_num(it.next().expect("E addr")),
                    size: parse_num(it.next().expect("E size")),
                    typ: parse_num(it.next().expect("E type")) as u32,
                };
                cur.as_mut().unwrap().e820.push(e);
            }
            'R' => {
                let mut it = args.split_whitespace();
                let b = parse_num(it.next().expect("R base"));
                let s = parse_num(it.next().expect("R size"));
                cur.as_mut().unwrap().regions.push((b, s));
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
// Kernel-printf mirrors (the payload's ConsoleOut formatters; boot-
// verified in M-B.9b — zonemap byte-exact ×4 configs).
// ---------------------------------------------------------------------------

/// `%#018Lx`: "0x" + zero-padded lowercase hex, minimum 16 digits (the
/// u64 maximum is exactly 16 digits, so the padding width is 16).
fn fmt_hash018lx(v: u64) -> String {
    format!("0x{v:016x}")
}

/// `%#lx`: "0x" + minimal digits — Rust `{:#x}` prepends "0x"
/// UNCONDITIONALLY (zero -> "0x0"), matching the kernel's number()
/// (lib/vsprintf.c — the M-B.5a glibc-divergence finding; S7 exercises
/// the zero edge).
fn fmt_hashlx(v: u64) -> String {
    format!("{v:#x}")
}

/// `%-8s`: left-aligned, space-padded to a minimum width of 8.
fn fmt_pad8(s: &str) -> String {
    format!("{s:<8}")
}

/// `%3d`: right-aligned decimal, width 3.
fn fmt3(v: u64) -> String {
    format!("{v:>3}")
}

// ---------------------------------------------------------------------------
// The frozen-flow mirror (citations = the frozen lines).
// ---------------------------------------------------------------------------

/// e820__end_ram_pfn walk (e820.c:860-894): RAM/ACPI entries only
/// (:871-873); start_pfn >= limit -> skip (:878-879); end_pfn > limit
/// -> last = limit + BREAK (:880-883); MAX_ARCH_PFN clamp (:888-889).
/// The caller owns the "last_pfn =" print (e820.c:891-892, per call).
fn end_ram_pfn(entries: &[E820E], limit_pfn: u64) -> u64 {
    let mut last_pfn: u64 = 0;
    for e in entries {
        if e.typ != 1 /* E820_TYPE_RAM */ && e.typ != 3 /* E820_TYPE_ACPI */ {
            continue;
        }
        let start_pfn = e.addr >> PAGE_SHIFT;
        let end_pfn = e.addr.wrapping_add(e.size) >> PAGE_SHIFT;
        if start_pfn >= limit_pfn {
            continue;
        }
        if end_pfn > limit_pfn {
            last_pfn = limit_pfn;
            break;
        }
        if end_pfn > last_pfn {
            last_pfn = end_pfn;
        }
    }
    if last_pfn > MAX_ARCH_PFN {
        last_pfn = MAX_ARCH_PFN;
    }
    last_pfn
}

/// The post-sparse_init section model: present ⟺ the section intersects
/// memblock.memory (memblocks_present sparse.c:199-215 -> memory_present
/// sparse.c:172-191: sections [start>>SHIFT .. (end-1)>>SHIFT]); every
/// present section is EARLY + HAS_MEM_MAP after sparse_init (sparse.c:
/// 249-256 -> mm/sparse.h:20-39) -> early_section short-circuits the
/// subsection check in first_valid_pfn (mmzone.h:2304) -> every pfn of
/// a present section is valid.
struct SectionModel {
    present: [bool; HARNESS_SECTIONS],
    highest: u64,
}

fn build_sections(regions: &[(u64, u64)]) -> SectionModel {
    let mut m = SectionModel {
        present: [false; HARNESS_SECTIONS],
        highest: 0,
    };
    for &(base, size) in regions {
        let s = pfn_up(base);
        let e = pfn_down(base.wrapping_add(size));
        if s >= e {
            continue; // __next_mem_pfn_range skip (memblock.c:1455)
        }
        let sec_b = s >> SECTION_SHIFT;
        let sec_e = (e - 1) >> SECTION_SHIFT;
        for sec in sec_b..=sec_e {
            assert!(
                (sec as usize) < HARNESS_SECTIONS,
                "section {sec} beyond the corpus cap"
            );
            m.present[sec as usize] = true;
            if sec > m.highest {
                m.highest = sec;
            }
        }
    }
    m
}

/// init_unavailable_range counter (mm_init.c:827-831) under
/// for_each_valid_pfn semantics (mmzone.h:2340-2343): first_valid_pfn
/// (:2295-2316) walks sections upward (capped at __highest_present_
/// section_nr); within a present (EARLY) section EVERY pfn is valid
/// (the early short-circuit) -> the count = |range ∩ present-section
/// union|. next_valid_pfn (:2319-2337) re-checks only at subsection
/// boundaries — count-identical. An empty memory list counts 0
/// (recorded: unreachable — the corpus always has memory).
fn valid_pfn_count(m: &SectionModel, spfn: u64, epfn: u64) -> u64 {
    let mut count: u64 = 0;
    let mut pfn = spfn;
    while pfn < epfn {
        let mut sec = pfn >> SECTION_SHIFT;
        while sec <= m.highest
            && (sec << SECTION_SHIFT) < epfn
            && !m.present[sec as usize]
        {
            sec += 1;
        }
        if sec > m.highest || (sec << SECTION_SHIFT) >= epfn {
            break; // first_valid_pfn returns end_pfn — the loop ends
        }
        let sec_start = sec << SECTION_SHIFT;
        let sec_end = (sec + 1) << SECTION_SHIFT;
        let s = if pfn > sec_start { pfn } else { sec_start };
        let e = if epfn < sec_end { epfn } else { sec_end };
        count += e - s;
        pfn = e;
    }
    count
}

/// The scenario run — mirrors the baseline ordering (the harness flow
/// in oracle_main.c): e820 walks (P/L) -> max_low derivation -> span
/// loop + prints (mm_init.c:1768-1822) -> get_pfn_range_for_nid (N) +
/// Initmem print (:1671-1677) -> calculate_node_totalpages (Z,
/// :1277-1318) -> sparse stub -> memmap_init (:940-977) walk.
fn run_scenario(sc: &Scenario) -> String {
    let mut out = String::new();
    out.push_str(&format!("S {}\n", sc.name));

    // --- setup_arch:1046 the max_pfn walk (the print fires per call,
    // e820.c:891-892; the L record fires INSIDE the walk — dump order
    // L-then-P matches the harness capture).
    let max_pfn = end_ram_pfn(&sc.e820, MAX_ARCH_PFN);
    out.push_str(&format!(
        "L last_pfn = {} max_arch_pfn = {}\n",
        fmt_hashlx(max_pfn),
        fmt_hashlx(MAX_ARCH_PFN)
    ));
    out.push_str(&format!("P 1 {} {}\n", max_pfn, MAX_ARCH_PFN));

    // --- max_low_pfn derivation (setup.c:1069-1072 x86_64 branch +
    // init.c:799-803 paging_init override).
    let mut max_low_pfn = if max_pfn > (1 << 20) {
        let lp = end_ram_pfn(&sc.e820, 1 << 20);
        out.push_str(&format!(
            "L last_pfn = {} max_arch_pfn = {}\n",
            fmt_hashlx(lp),
            fmt_hashlx(MAX_ARCH_PFN)
        ));
        out.push_str(&format!("P 2 {} {}\n", lp, MAX_ARCH_PFN));
        lp
    } else {
        max_pfn
    };
    if max_pfn > max_low_pfn {
        max_low_pfn = max_pfn;
    }

    // --- free_area_init span loop (mm_init.c:1768-1787): start =
    // PHYS_PFN(memblock_start_of_DRAM()) (:1770; memblock.c:1966-1969
    // = regions[0].base); ASCENDING (arch_has_descending_max_zone_pfns
    // = false, :1723-1726); ZONE_MOVABLE skipped.
    let dram_start_pfn = sc
        .regions
        .first()
        .map(|&(b, _)| b >> PAGE_SHIFT)
        .unwrap_or(0); // empty list: recorded unreachable
    let mut max_zone_pfn = [0u64; MAX_NR_ZONES];
    // arch_zone_limits_init (init.c:999-1011) — HIGHMEM/DEVICE excluded.
    max_zone_pfn[0] = MAX_DMA_PFN.min(max_low_pfn);
    max_zone_pfn[1] = MAX_DMA32_PFN.min(max_low_pfn);
    max_zone_pfn[2] = max_low_pfn;
    let mut lowest = [0u64; MAX_NR_ZONES];
    let mut highest = [0u64; MAX_NR_ZONES];
    let mut start_pfn = dram_start_pfn;
    for i in 0..MAX_NR_ZONES {
        if i == ZONE_MOVABLE {
            continue;
        }
        let end = max_zone_pfn[i].max(start_pfn);
        lowest[i] = start_pfn;
        highest[i] = end;
        start_pfn = end;
    }

    // --- "Zone ranges:" (:1793-1808).
    out.push_str("L Zone ranges:\n");
    for i in 0..MAX_NR_ZONES {
        if i == ZONE_MOVABLE {
            continue;
        }
        let body = if lowest[i] == highest[i] {
            "empty".to_string()
        } else {
            format!(
                "[mem {}-{}]",
                fmt_hash018lx(lowest[i] << PAGE_SHIFT),
                fmt_hash018lx((highest[i] << PAGE_SHIFT).wrapping_sub(1))
            )
        };
        // The message = "  %-8s " + body (mm_init.c:1797-1806); the
        // dump prefix is "L " (the harness capture convention).
        let msg = format!("  {} {}", fmt_pad8(ZONE_NAMES[i]), body);
        out.push_str(&format!("L {}\n", msg));
    }

    // --- "Movable zone start for each node" (:1810-1815):
    // zone_movable_pfn[] = 0 in the corpus (D9) -> header only.
    out.push_str("L Movable zone start for each node\n");

    // --- "Early memory node ranges" (:1818-1822): RAW region walk,
    // nid 0 (D7).
    out.push_str("L Early memory node ranges\n");
    for &(base, size) in &sc.regions {
        let s = pfn_up(base);
        let e = pfn_down(base.wrapping_add(size));
        if s >= e {
            continue; // __next_mem_pfn_range skip (memblock.c:1455)
        }
        // The message = "  node %3d: [mem ...]" (mm_init.c:1820-1822).
        out.push_str(&format!(
            "L   node {}: [mem {}-{}]\n",
            fmt3(0),
            fmt_hash018lx(s << PAGE_SHIFT),
            fmt_hash018lx((e << PAGE_SHIFT).wrapping_sub(1))
        ));
    }

    // --- free_area_init_node(0) (:1656-1688): get_pfn_range_for_nid
    // (:1638-1654) + the Initmem print (:1671-1673; the memoryless
    // branch :1677 recorded unreachable — modeled).
    let mut node_start: u64 = u64::MAX; // -1UL sentinel (:1645)
    let mut node_end: u64 = 0;
    for &(base, size) in &sc.regions {
        let s = pfn_up(base);
        let e = pfn_down(base.wrapping_add(size));
        if s >= e {
            continue;
        }
        if s < node_start {
            node_start = s;
        }
        if e > node_end {
            node_end = e;
        }
    }
    if node_start == u64::MAX {
        node_start = 0;
    }
    out.push_str(&format!("N {} {}\n", node_start, node_end));
    if node_start != node_end {
        let initmem_end = if node_end != 0 {
            (node_end << PAGE_SHIFT) - 1
        } else {
            0
        };
        out.push_str(&format!(
            "L Initmem setup node 0 [mem {}-{}]\n",
            fmt_hash018lx(node_start << PAGE_SHIFT),
            fmt_hash018lx(initmem_end)
        ));
    } else {
        out.push_str("L Initmem setup node 0 as memoryless\n");
    }

    // --- calculate_node_totalpages (:1277-1318): per-zone spanned/
    // absent/present. zone_spanned_pages_in_node (:1207-1234): clamp
    // the node range to [zone_low, zone_high]; the movable adjustment
    // (:1132-1155) is a no-op (zone_movable_pfn[] = 0). __absent_pages_
    // in_range (:1161-1175): span − Σ|region ∩ span|. :1303-1305:
    // zone_start = 0 when spanned = 0. pr_debug (:1317) — KERN_DEBUG,
    // recorded unmodeled.
    let mut zone_start = [0u64; MAX_NR_ZONES];
    let mut spanned = [0u64; MAX_NR_ZONES];
    let mut present = [0u64; MAX_NR_ZONES];
    for i in 0..MAX_NR_ZONES {
        let zlow = lowest[i];
        let zhigh = highest[i];
        let zs = node_start.min(zhigh).max(zlow);
        let ze = node_end.min(zhigh).max(zlow);
        let sp = ze - zs;
        let mut absent = sp;
        if zs != ze {
            for &(base, size) in &sc.regions {
                let rs = pfn_up(base);
                let re = pfn_down(base.wrapping_add(size));
                if rs >= re {
                    continue;
                }
                let cs = rs.min(ze).max(zs);
                let ce = re.min(ze).max(zs);
                // saturating_sub: the degenerate rs > re case (a
                // sub-page region — unreachable: ingested regions are
                // page-aligned) would wrap in C; recorded.
                absent = absent.saturating_sub(ce - cs);
            }
        }
        spanned[i] = sp;
        present[i] = sp - absent;
        zone_start[i] = if sp != 0 { zs } else { 0 };
        // Z records: absent DERIVED spanned-present (the fragment
        // stores spanned/present on the zone — the harness derivation,
        // mirrored); populated = present != 0 (mmzone.h:1711-1714).
        out.push_str(&format!(
            "Z {} {} {} {} {} {}\n",
            i,
            zone_start[i],
            spanned[i],
            spanned[i] - present[i],
            present[i],
            if present[i] != 0 { 1 } else { 0 }
        ));
    }

    // --- sparse stub + memmap_init (:940-977): the region × zone walk
    // with a persistent hole_pfn; memmap_init_zone_range (:915-937):
    // clamp to the zone span; start >= end -> early return (hole_pfn
    // NOT updated); the hole when hole < start; hole = end. zone_id = j
    // for EVERY populated zone regardless of the early return (:957-
    // 958). Trailing (:968-976): round_up(last end, PAGES_PER_SECTION);
    // the walk's end_pfn/nid/zone_id persist past the loop.
    let model = build_sections(&sc.regions);
    let mut hole_pfn: u64 = 0;
    let mut zone_id: usize = 0;
    let mut nid: u64 = 0; // D7: node 0
    let mut last_end: u64 = 0;
    for &(base, size) in &sc.regions {
        let s = pfn_up(base);
        let e = pfn_down(base.wrapping_add(size));
        if s >= e {
            continue;
        }
        last_end = e;
        nid = 0;
        for j in 0..MAX_NR_ZONES {
            if present[j] == 0 {
                continue; // populated_zone
            }
            let zstart = zone_start[j];
            let zend = zstart + spanned[j];
            let cs = s.min(zend).max(zstart);
            let ce = e.min(zend).max(zstart);
            if cs < ce {
                if hole_pfn < cs {
                    // init_unavailable_range (:821-836): the count +
                    // the print gated pgcnt != 0 (:833) — a count-0
                    // call emits NO L line (the absence is the
                    // differentiable observation).
                    let pgcnt = valid_pfn_count(&model, hole_pfn, cs);
                    if pgcnt != 0 {
                        out.push_str(&format!(
                            "L On node {}, zone {}: {} pages in unavailable ranges\n",
                            nid, ZONE_NAMES[j], pgcnt
                        ));
                    }
                }
                hole_pfn = ce;
            }
            zone_id = j;
        }
    }
    let trailing_end =
        (last_end + PAGES_PER_SECTION - 1) & !(PAGES_PER_SECTION - 1);
    if hole_pfn < trailing_end {
        let pgcnt = valid_pfn_count(&model, hole_pfn, trailing_end);
        if pgcnt != 0 {
            out.push_str(&format!(
                "L On node {}, zone {}: {} pages in unavailable ranges\n",
                nid, ZONE_NAMES[zone_id], pgcnt
            ));
        }
    }

    // --- M-B.10: the zonelist window (design §3.9 D14; mm_core_init
    // main.c:1062 — AFTER the zone cluster/memmap (mm_core_init_early
    // main.c:1023)). Mirror of the frozen chain: build_all_zonelists
    // (page_alloc.c:6177-6208) + the __build_all_zonelists node loop
    // (:6110-6125) + report_meminit (mm_init.c:2532-2548) + the G
    // guard records (D14c). The Fallback print lives in the FROZEN
    // build_zonelists fragment (:6020-6023 — pr_info + pr_cont("%d ")
    // × nr_nodes + pr_cont("\n"); the trailing space is REAL,
    // byte-verified golden "0 ^M$" ×4).
    //
    // node_order = [0], nr_nodes = 1: single-node dummy NUMA —
    // find_next_best_node's FIRST-IF path (:5917-5921: node 0 unset
    // in the used mask + N_MEMORY -> returns 0 immediately; the
    // distance/penalty loop never runs); the second call finds
    // nothing (node 0 in the mask; for_each_node_state yields only
    // node 0) -> NUMA_NO_NODE -> the while-loop ends (:6004-6016).
    out.push_str("L Fallback order for Node 0: 0 \n");

    // build_zonerefs_node (:5839-5855) + check_highest_zone
    // (mempolicy.h:153-158): zone_type DESCENDING 3->0 (do-while; DMA
    // processed at 0); populated zones; the k != ZONE_MOVABLE guard;
    // policy_zone init 0 (mempolicy.c:134).
    let mut policy_zone: usize = 0;
    let mut k = MAX_NR_ZONES;
    loop {
        k -= 1;
        if present[k] != 0 {
            if k > policy_zone && k != ZONE_MOVABLE {
                policy_zone = k;
            }
        }
        if k == 0 {
            break;
        }
    }

    // nr_free_zone_pages (:5793-5811) with the offset
    // gfp_zone(GFP_HIGHUSER_MOVABLE) = ZONE_MOVABLE = 3 (gfp.h:106-116
    // table entry 0xa + :134-142): the iteration (mmzone.h:1897-1902 +
    // mmzone.c:58-74 — the sentinel zone_idx 0 stops it) covers ALL
    // populated zones; per zone managed - high_wmark with managed =
    // present (mm_init.c:1551/:1348 — the Z computation above) and
    // high_wmark = 0 (pgdat double-zeroed — mm/numa.c:31 memset +
    // memblock.c:1846 zeroing contract; __setup_per_zone_wmarks
    // page_alloc.c:6711-6772 runs only via the postcore_initcall
    // init_per_zone_wmark_min :6838-6855 — AFTER mm_core_init).
    // => vm_total_pages = Σ present (design §3.9 step 3).
    let mut vm_total_pages: u64 = 0;
    for i in 0..MAX_NR_ZONES {
        if present[i] != 0 {
            vm_total_pages += present[i];
        }
    }

    // mobility gate (:6196-6199): STRICT `<` against pageblock_nr_pages
    // * MIGRATE_TYPES = 512 * 4 = 2048.
    let mobility_disabled = if vm_total_pages
        < MB10C_PAGEBLOCK_NR_PAGES * MB10C_MIGRATE_TYPES
    {
        1
    } else {
        0
    };

    // Built print (:6201-6203): nr_online_nodes = 1 (node_set_online ->
    // num_node_state(N_ONLINE), nodemask.h:449-453); str_off_on(0) =
    // "on" (string_choices.h:57-60); TWO spaces after the period
    // (format string).
    out.push_str(&format!(
        "L Built {} zonelists, mobility grouping {}.  Total pages: {}\n",
        1,
        if mobility_disabled == 0 { "on" } else { "off" },
        vm_total_pages
    ));

    // Policy zone print (:6205-6206, #ifdef CONFIG_NUMA = y):
    // zone_names (page_alloc.c:246-260).
    out.push_str(&format!("L Policy zone: {}\n", ZONE_NAMES[policy_zone]));

    // report_meminit (mm_init.c:2658 -> :2532-2548): the config
    // constants (INIT_STACK_ALL_ZERO=y -> "all(zero)" :2538-2539;
    // INIT_ON_ALLOC/FREE_DEFAULT_ON unset -> the static keys MAYBE
    // false, mm.h:5011-5024 -> "off"). The second pr_info (:2547) is
    // gated want_init_on_free() = false -> NOT emitted.
    out.push_str(
        "L mem auto-init: stack:all(zero), heap alloc:off, heap free:off\n",
    );

    // G records (D14c): check_highest_zone invoked DIRECTLY on the
    // scenario's FINAL policy_zone (the kernelcore/movablecore
    // Movable-populated domain is out-of-corpus — D9 — so the
    // k != ZONE_MOVABLE guard is exercised at fragment level; the
    // values differ per scenario policy — differentiable).
    let mut g_policy = policy_zone;
    let mut check_highest = |k: usize, p: &mut usize| {
        if k > *p && k != ZONE_MOVABLE {
            *p = k;
        }
    };
    check_highest(ZONE_MOVABLE, &mut g_policy);
    out.push_str(&format!("G {} {}\n", ZONE_MOVABLE, g_policy));
    check_highest(ZONE_NORMAL, &mut g_policy);
    out.push_str(&format!("G {} {}\n", ZONE_NORMAL, g_policy));
    check_highest(ZONE_DMA, &mut g_policy);
    out.push_str(&format!("G {} {}\n", ZONE_DMA, g_policy));

    out
}

#[test]
fn scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tools/oracle/zone-memmap/scenarios.txt"
    );
    let scenarios = parse_scenarios(path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");
    assert_eq!(scenarios.len(), 12, "corpus drift: expected 12 scenarios");

    let mut dump = String::new();
    for sc in &scenarios {
        dump.push_str(&run_scenario(sc));
    }

    // Sanity assertions independent of the oracle (hand derivations
    // pinned in scenarios.txt — the CORRECTED pins; the first-pass
    // arithmetic slips in the S1/S2/S3/S4/S8 derivations were caught by
    // the oracle cross-check, the frozen fragments are the authority):

    // - qemu-m2048: the boot-evidence cross-validation config.
    let d = run_scenario(&scenarios[0]);
    assert!(d.contains("S qemu-m2048\n"), "{d}");
    assert!(d.contains("P 1 524255 17179869184\n"), "{d}");
    assert!(
        d.contains("Z 0 1 4095 97 3998 1\n"),
        "DMA Z record (the region-2 overlap correction): {d}"
    );
    assert!(
        d.contains("Z 1 4096 520159 0 520159 1\n"),
        "DMA32 Z record: {d}"
    );
    assert!(d.contains("L On node 0, zone DMA: 1 pages in unavailable ranges\n"), "{d}");
    assert!(d.contains("L On node 0, zone DMA: 97 pages in unavailable ranges\n"), "{d}");
    assert!(d.contains("L On node 0, zone DMA32: 33 pages in unavailable ranges\n"), "{d}");
    assert!(!d.contains("Normal:"), "m2048 has no Normal hole: {d}");
    // M-B.10 window (design §3.9): the golden-exact figures + the G
    // guard records (policy DMA32 = 1 -> G 3 1 / G 2 2 / G 0 2).
    assert!(d.contains("L Fallback order for Node 0: 0 \n"), "{d}");
    assert!(
        d.contains("L Built 1 zonelists, mobility grouping on.  Total pages: 524157\n"),
        "m2048 vm_total (golden-exact): {d}"
    );
    assert!(d.contains("L Policy zone: DMA32\n"), "{d}");
    assert!(d.contains("L mem auto-init: stack:all(zero), heap alloc:off, heap free:off\n"), "{d}");
    assert!(d.contains("G 3 1\nG 2 2\nG 0 2\n"), "{d}");

    // - qemu-m4096: THE ATTRIBUTION-TRAP config — two P records, the
    //   Normal:33 attribution (NOT 524321 — the raw-length misreading).
    let d = run_scenario(&scenarios[3]);
    assert!(d.contains("S qemu-m4096\n"), "{d}");
    assert!(d.contains("P 1 1572864 17179869184\n"), "{d}");
    assert!(d.contains("P 2 524255 17179869184\n"), "{d}");
    assert!(
        d.contains("Z 1 4096 1044480 524321 520159 1\n"),
        "DMA32 Z record (absent 0x80021): {d}"
    );
    assert!(d.contains("L On node 0, zone Normal: 33 pages in unavailable ranges\n"), "{d}");
    assert!(!d.contains("DMA32: 33"), "m4096 attributes the trailing hole to Normal: {d}");

    // - edge-above-4g-only: the P2 ZERO edge (the kernel's unconditional
    //   0x prefix — "0x0") + empty DMA/DMA32 + the count-0 hole (no L).
    let d = run_scenario(&scenarios[6]);
    assert!(d.contains("S edge-above-4g-only\n"), "{d}");
    assert!(d.contains("L last_pfn = 0x0 max_arch_pfn = 0x400000000\n"), "{d}");
    assert!(d.contains("P 2 0 17179869184\n"), "{d}");
    assert!(d.contains("L   DMA      empty\n"), "{d}");
    assert!(d.contains("L   DMA32    empty\n"), "{d}");
    assert!(!d.contains("unavailable ranges"), "the count-0 hole emits no line: {d}");

    // - edge-limit-clamp: the e820.c:880-883 limit-clamp + break branch.
    let d = run_scenario(&scenarios[8]);
    assert!(d.contains("S edge-limit-clamp\n"), "{d}");
    assert!(d.contains("P 2 1048576 17179869184\n"), "{d}");
    assert!(d.contains("L On node 0, zone DMA: 128 pages in unavailable ranges\n"), "{d}");

    // - edge-acpi-entry: the ACPI entry joins the walk (P1 = 0x21000);
    //   the node starts at pfn 0x100 -> "DMA: 256" (the corrected pin).
    let d = run_scenario(&scenarios[7]);
    assert!(d.contains("S edge-acpi-entry\n"), "{d}");
    assert!(d.contains("P 1 135168 17179869184\n"), "{d}");
    assert!(d.contains("L On node 0, zone DMA: 256 pages in unavailable ranges\n"), "{d}");
    assert!(d.contains("N 256 65536\n"), "{d}");

    // - edge-zone-boundary-hole: the boundary-crossing hole attributes
    //   to DMA32 with the below-boundary part counted via section 0.
    let d = run_scenario(&scenarios[9]);
    assert!(d.contains("S edge-zone-boundary-hole\n"), "{d}");
    assert!(d.contains("L On node 0, zone DMA32: 4096 pages in unavailable ranges\n"), "{d}");

    // - edge-above-4g-only (S7) window: Normal-only sum + Normal policy.
    let d = run_scenario(&scenarios[6]);
    assert!(
        d.contains("L Built 1 zonelists, mobility grouping on.  Total pages: 524288\n"),
        "S7 Normal-only vm_total: {d}"
    );
    assert!(d.contains("L Policy zone: Normal\n"), "{d}");
    assert!(d.contains("G 3 2\nG 2 2\nG 0 2\n"), "{d}");

    // - edge-tiny-mem-mobility-off (S11): the :6196-6199 TRUE branch
    // (256 < 2048 -> "off") + the first DMA-policy scenario.
    let d = run_scenario(&scenarios[10]);
    assert!(d.contains("S edge-tiny-mem-mobility-off\n"), "{d}");
    assert!(
        d.contains("L Built 1 zonelists, mobility grouping off.  Total pages: 256\n"),
        "S11 mobility-off branch: {d}"
    );
    assert!(d.contains("L Policy zone: DMA\n"), "{d}");
    assert!(d.contains("G 3 0\nG 2 2\nG 0 2\n"), "{d}");

    // - edge-boundary-2048 (S12): the STRICT `<` boundary (2048 < 2048
    // false -> "on").
    let d = run_scenario(&scenarios[11]);
    assert!(d.contains("S edge-boundary-2048\n"), "{d}");
    assert!(
        d.contains("L Built 1 zonelists, mobility grouping on.  Total pages: 2048\n"),
        "S12 boundary edge: {d}"
    );
    assert!(d.contains("L Policy zone: DMA\n"), "{d}");

    if let Ok(p) = env::var("FERRINUX_ZONEMEMMAP_DUMP") {
        fs::write(&p, dump).unwrap_or_else(|e| panic!("write dump {}: {}", p, e));
    }
}