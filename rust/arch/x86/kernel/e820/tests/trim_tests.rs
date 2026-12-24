// SPDX-License-Identifier: GPL-2.0-only
//! M-B.5c host tests for the e820 trim primitives (arch/x86/kernel/e820/src/trim.rs).
//!
//! Verifies `range_update` / `range_remove` case-by-case and the composed
//! `trim_bios_range` against the golden -m 2048 page-0-trim expectation
//! (design note §3.5): the low RAM region [0, 0x9fc00) must become
//! [0x1000, 0x9fc00) with page 0 flipped to RESERVED, so the memblock
//! ingestion downstream yields physpages = 524157.
//!
//! NOTE: `E820Entry` is `#[repr(C, packed)]`; taking a reference to a field
//! (which `assert_eq!` does) is flagged E0793. Fields are therefore read
//! by value into plain tuples/locals before comparison.

use e820::*;

/// Read an entry's fields by value (avoids packed-field references).
fn f(e: E820Entry) -> (u64, u64, u32) {
    (e.addr, e.size, e.r#type)
}

/// Collect (addr, size) of every entry of the given type, in table order.
fn entries_of_type(entries: &[E820Entry], nr: u32, t: E820Type) -> Vec<(u64, u64)> {
    entries[..nr as usize]
        .iter()
        .filter(|e| e.r#type == t)
        .map(|e| (e.addr, e.size))
        .collect()
}

#[test]
fn trim_bios_range_golden_page0() {
    // QEMU -m 2048 low+high RAM (the two RAM entries; reserved entries do
    // not affect the RAM extraction). e820 (addr, size): low RAM covers
    // page 0.
    let mut entries = vec![
        E820Entry {
            addr: 0,
            size: 0,
            r#type: 0
        };
        E820_MAX_ENTRIES
    ];
    let mut nr = 0u32;
    range_add(&mut entries, &mut nr, 0x0, 0x9fc00, E820_TYPE_RAM);
    range_add(&mut entries, &mut nr, 0x100000, 0x7FEDF000, E820_TYPE_RAM);
    assert_eq!(nr, 2);

    let mut scratch = UpdateScratch::new();
    trim_bios_range(&mut entries, &mut nr, &mut scratch);

    // Page 0 flipped to RESERVED; low RAM now starts at 0x1000.
    let ram = entries_of_type(&entries, nr, E820_TYPE_RAM);
    assert_eq!(ram, vec![(0x1000, 0x9ec00), (0x100000, 0x7FEDF000)]);
    // The reserved page-0 entry exists.
    let res = entries_of_type(&entries, nr, E820_TYPE_RESERVED);
    assert!(
        res.contains(&(0x0, 0x1000)),
        "page-0 RESERVED missing: {:?}",
        res
    );

    // Downstream memblock ingestion of these RAM regions => 524157 pages.
    // (Cross-check with the memblock crate's golden test.)
    let a = (0x1000u64 + 0x9ec00) >> 12; // PFN_DOWN(0x9fc00)
    let a_start = (0x1000u64 + 4095) >> 12; // PFN_UP(0x1000)
    let b = (0x100000u64 + 0x7FEDF000) >> 12; // PFN_DOWN(0x7ffdf000)
    let b_start = (0x100000u64 + 4095) >> 12; // PFN_UP(0x100000)
    assert_eq!((a - a_start) + (b - b_start), 524157);
}

#[test]
fn trim_bios_range_no_page0_ram_is_identity() {
    // If page 0 is NOT RAM (already trimmed by the loader/map), the update
    // finds no RAM to retype; the map is unchanged by trim (modulo the
    // BIOS-range removal, also a no-op here).
    let mut entries = vec![
        E820Entry {
            addr: 0,
            size: 0,
            r#type: 0
        };
        E820_MAX_ENTRIES
    ];
    let mut nr = 0u32;
    range_add(&mut entries, &mut nr, 0x1000, 0x9ec00, E820_TYPE_RAM);
    range_add(&mut entries, &mut nr, 0x100000, 0x7FEDF000, E820_TYPE_RAM);
    let mut scratch = UpdateScratch::new();
    trim_bios_range(&mut entries, &mut nr, &mut scratch);
    let ram = entries_of_type(&entries, nr, E820_TYPE_RAM);
    assert_eq!(ram, vec![(0x1000, 0x9ec00), (0x100000, 0x7FEDF000)]);
}

#[test]
fn range_update_fully_covered() {
    // [0x1000, 0x2000) RAM entirely inside the update range -> retyped.
    let mut entries = vec![
        E820Entry {
            addr: 0,
            size: 0,
            r#type: 0
        };
        16
    ];
    let mut nr = 0u32;
    range_add(&mut entries, &mut nr, 0x1000, 0x1000, E820_TYPE_RAM);
    let updated = range_update(
        &mut entries,
        &mut nr,
        0x0,
        0x4000,
        E820_TYPE_RAM,
        E820_TYPE_RESERVED,
    );
    assert_eq!(updated, 0x1000);
    assert_eq!(f(entries[0]), (0x1000, 0x1000, E820_TYPE_RESERVED));
}

#[test]
fn range_update_straddle() {
    // Entry [0, 0x2000) RAM straddles update range [0x1000, 0x1800):
    // middle [0x1000,0x1800) -> new_type, tail [0x1800,0x2000) stays
    // old_type, head kept by shrinking the original.
    let mut entries = vec![
        E820Entry {
            addr: 0,
            size: 0,
            r#type: 0
        };
        16
    ];
    let mut nr = 0u32;
    range_add(&mut entries, &mut nr, 0x0, 0x2000, E820_TYPE_RAM);
    let updated = range_update(
        &mut entries,
        &mut nr,
        0x1000,
        0x800,
        E820_TYPE_RAM,
        E820_TYPE_RESERVED,
    );
    assert_eq!(updated, 0x800);
    // original shrunk to head [0, 0x1000)
    assert_eq!(f(entries[0]), (0x0, 0x1000, E820_TYPE_RAM));
    // appended middle [0x1000, 0x800) RESERVED + tail [0x1800, 0x800) RAM
    let all: Vec<(u64, u64, u32)> = entries[..nr as usize].iter().map(|&e| f(e)).collect();
    assert!(
        all.contains(&(0x1000, 0x800, E820_TYPE_RESERVED)),
        "{:?}",
        all
    );
    assert!(all.contains(&(0x1800, 0x800, E820_TYPE_RAM)), "{:?}", all);
}

#[test]
fn range_update_partial_head() {
    // Entry [0, 0x2000) RAM, update range [0x1000, 0x3000): partial
    // (entry ends inside the range). Overlap [0x1000, 0x2000) -> new_type;
    // entry keeps head [0, 0x1000).
    let mut entries = vec![
        E820Entry {
            addr: 0,
            size: 0,
            r#type: 0
        };
        16
    ];
    let mut nr = 0u32;
    range_add(&mut entries, &mut nr, 0x0, 0x2000, E820_TYPE_RAM);
    range_update(
        &mut entries,
        &mut nr,
        0x1000,
        0x2000,
        E820_TYPE_RAM,
        E820_TYPE_RESERVED,
    );
    assert_eq!(f(entries[0]), (0x0, 0x1000, E820_TYPE_RAM));
    let all: Vec<(u64, u64, u32)> = entries[..nr as usize].iter().map(|&e| f(e)).collect();
    assert!(
        all.contains(&(0x1000, 0x1000, E820_TYPE_RESERVED)),
        "{:?}",
        all
    );
}

#[test]
fn range_remove_fully_covered_zeroes() {
    let mut entries = vec![
        E820Entry {
            addr: 0,
            size: 0,
            r#type: 0
        };
        16
    ];
    let mut nr = 0u32;
    range_add(&mut entries, &mut nr, 0x1000, 0x1000, E820_TYPE_RAM);
    range_remove(&mut entries, &mut nr, 0x0, 0x4000, E820_TYPE_RAM);
    // entry zeroed (size 0)
    assert_eq!(f(entries[0]), (0, 0, 0));
}

#[test]
fn range_remove_filter_respects_type() {
    // A RESERVED entry inside the remove range is untouched (filter = RAM).
    let mut entries = vec![
        E820Entry {
            addr: 0,
            size: 0,
            r#type: 0
        };
        16
    ];
    let mut nr = 0u32;
    range_add(&mut entries, &mut nr, 0x1000, 0x1000, E820_TYPE_RESERVED);
    range_remove(&mut entries, &mut nr, 0x0, 0x4000, E820_TYPE_RAM);
    assert_eq!(f(entries[0]), (0x1000, 0x1000, E820_TYPE_RESERVED));
}

#[test]
fn range_remove_straddle_keeps_head_appends_tail() {
    let mut entries = vec![
        E820Entry {
            addr: 0,
            size: 0,
            r#type: 0
        };
        16
    ];
    let mut nr = 0u32;
    range_add(&mut entries, &mut nr, 0x0, 0x2000, E820_TYPE_RAM);
    range_remove(&mut entries, &mut nr, 0x1000, 0x800, E820_TYPE_RAM);
    // original shrunk to head [0, 0x1000)
    assert_eq!(f(entries[0]).0, 0x0);
    assert_eq!(f(entries[0]).1, 0x1000);
    let all: Vec<(u64, u64)> = entries[..nr as usize]
        .iter()
        .map(|e| (e.addr, e.size))
        .collect();
    assert!(all.contains(&(0x1800, 0x800)), "{:?}", all); // tail appended
}
