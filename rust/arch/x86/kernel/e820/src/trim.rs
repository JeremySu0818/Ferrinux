// SPDX-License-Identifier: GPL-2.0-only
//! e820 table-modification primitives + the x86 `trim_bios_range` boot step.
//!
//! Baseline mirrors (frozen tree v7.3.9 `d88db0afbbce`):
//! - [`range_update`] — `__e820__range_update` (e820.c:476-541).
//! - [`range_remove`] — `e820__range_remove` (e820.c:555-608).
//! - [`trim_bios_range`] — `trim_bios_range` (arch/x86/kernel/setup.c:753-775),
//!   the setup_arch step that runs BEFORE `e820__memblock_setup` ingestion
//!   (setup.c:1031 vs :1089) and produces the page-0-trimmed RAM map the
//!   memblock flow consumes (design note §3.5).
//!
//! # Append-during-iteration (faithful to the baseline)
//!
//! The baseline's update/remove loops iterate `idx < table->nr_entries`
//! (re-evaluated each iteration) while `__e820__range_add` APPENDS split
//! portions, growing `nr_entries` mid-loop. The appended portions are
//! re-visited but always skipped: a `new_type` portion fails the
//! `type != old_type` / `filter_type` gate, and an appended same-type tail
//! (at `>= end`) has no overlap with `[start, end)` (its partial-overlap
//! branch hits `final_start >= final_end`). This mirror reproduces that
//! with a `while idx < *nr` loop (re-reading `*nr`), so the observable
//! post-sanitize table matches. The table-full drop of
//! `__e820__range_add` (e820.c:170-177) is not exercised here (trim adds
//! at most a couple of portions to a 320-entry table).

use crate::append::range_add;
use crate::sanitize::{update_table, UpdateOutcome, UpdateScratch};
use crate::types::{E820Entry, E820Type, E820_TYPE_RAM, E820_TYPE_RESERVED};

/// x86 page size (the baseline `PAGE_SIZE`; arch/x86 PAGE_SHIFT = 12).
pub const PAGE_SIZE: u64 = 4096;
/// `BIOS_BEGIN` / `BIOS_END` (arch/x86/include/asm/e820/types.h:96-97):
/// the PC BIOS area 640K->1M that some BIOSes misreport as RAM.
pub const BIOS_BEGIN: u64 = 0x000a0000;
pub const BIOS_END: u64 = 0x00100000;

/// Mirror of `__e820__range_update` (e820.c:476-541): change every
/// `old_type` coverage of `[start, start+size)` to `new_type`, splitting
/// entries as needed (appending the moved portions via [`range_add`]).
/// Returns the total bytes re-typed (`real_updated_size`).
///
/// `BUG_ON(old_type == new_type)` (e820.c:482) is a `debug_assert` + the
/// overflow clamp (e820.c:484-485) mirrors `memblock`-style saturation.
/// Caller invariant: single-threaded early boot; table has append room.
pub fn range_update(
    entries: &mut [E820Entry],
    nr: &mut u32,
    start: u64,
    size: u64,
    old_type: E820Type,
    new_type: E820Type,
) -> u64 {
    debug_assert!(old_type != new_type, "BUG_ON(old_type == new_type)");
    // e820.c:484-485: clamp size so start+size does not wrap.
    let size = if size > u64::MAX.wrapping_sub(start) {
        u64::MAX.wrapping_sub(start)
    } else {
        size
    };
    let end = start.wrapping_add(size);
    let mut updated = 0u64;
    let mut idx = 0usize;
    // e820.c:494: `for (idx = 0; idx < table->nr_entries; idx++)` — the
    // bound is re-evaluated as range_add appends (see module doc).
    while idx < *nr as usize {
        let e = entries[idx];
        if e.r#type != old_type {
            idx += 1;
            continue;
        }
        let entry_end = e.addr.wrapping_add(e.size);
        // e820.c:504-509: completely covered -> retype in place.
        if e.addr >= start && entry_end <= end {
            entries[idx].r#type = new_type;
            updated = updated.wrapping_add(e.size);
            idx += 1;
            continue;
        }
        // e820.c:511-518: new range completely covered (entry straddles)
        // -> append the middle (new_type) + tail (old_type), keep head.
        if e.addr < start && entry_end > end {
            let _ = range_add(entries, nr, start, size, new_type);
            let _ = range_add(entries, nr, end, entry_end.wrapping_sub(end), e.r#type);
            entries[idx].size = start.wrapping_sub(e.addr);
            updated = updated.wrapping_add(size);
            idx += 1;
            continue;
        }
        // e820.c:520-538: partial overlap -> append the overlap as
        // new_type, shrink the entry to its remaining head or tail.
        let final_start = if start > e.addr { start } else { e.addr };
        let final_end = if end < entry_end { end } else { entry_end };
        if final_start >= final_end {
            idx += 1;
            continue;
        }
        let _ = range_add(entries, nr, final_start, final_end - final_start, new_type);
        updated = updated.wrapping_add(final_end - final_start);
        entries[idx].size = entries[idx].size.wrapping_sub(final_end - final_start);
        if e.addr < final_start {
            // kept the head; addr unchanged
            idx += 1;
            continue;
        }
        entries[idx].addr = final_end;
        idx += 1;
    }
    updated
}

/// Mirror of `e820__range_remove` (e820.c:555-608): remove the
/// `[start, start+size)` coverage from entries matching `filter_type` (a
/// zero `filter_type` matches every type). Fully-covered entries are
/// zeroed (size 0 — dropped by the subsequent [`update_table`]); straddling
/// entries keep their head and append the tail; partial overlaps shrink.
/// Caller invariant: single-threaded early boot; table has append room.
pub fn range_remove(
    entries: &mut [E820Entry],
    nr: &mut u32,
    start: u64,
    size: u64,
    filter_type: E820Type,
) {
    // e820.c:560-561: clamp size.
    let size = if size > u64::MAX.wrapping_sub(start) {
        u64::MAX.wrapping_sub(start)
    } else {
        size
    };
    let end = start.wrapping_add(size);
    let mut idx = 0usize;
    while idx < *nr as usize {
        let e = entries[idx];
        // e820.c:574-575: type filter (0 = no filter).
        if filter_type != 0 && e.r#type != filter_type {
            idx += 1;
            continue;
        }
        let entry_end = e.addr.wrapping_add(e.size);
        // e820.c:579-583: completely covered -> zero the entry.
        if e.addr >= start && entry_end <= end {
            entries[idx] = E820Entry {
                addr: 0,
                size: 0,
                r#type: 0,
            };
            idx += 1;
            continue;
        }
        // e820.c:585-590: new range completely covered -> append tail,
        // keep head.
        if e.addr < start && entry_end > end {
            let _ = range_add(entries, nr, end, entry_end.wrapping_sub(end), e.r#type);
            entries[idx].size = start.wrapping_sub(e.addr);
            idx += 1;
            continue;
        }
        // e820.c:592-606: partial overlap -> shrink to head or tail.
        let final_start = if start > e.addr { start } else { e.addr };
        let final_end = if end < entry_end { end } else { entry_end };
        if final_start >= final_end {
            idx += 1;
            continue;
        }
        entries[idx].size = entries[idx].size.wrapping_sub(final_end - final_start);
        if e.addr < final_start {
            idx += 1;
            continue;
        }
        entries[idx].addr = final_end;
        idx += 1;
    }
}

/// Mirror of `trim_bios_range` (arch/x86/kernel/setup.c:753-775), invoked
/// by setup_arch at :1031 — AFTER the e820 table is printed (so the printed
/// BIOS-e820 lines remain the PRE-trim sanitized map, matching the golden)
/// and BEFORE `e820__memblock_setup` ingestion (:1089):
/// ```c
/// e820__range_update(0, PAGE_SIZE, E820_TYPE_RAM, E820_TYPE_RESERVED);
/// e820__range_remove(BIOS_BEGIN, BIOS_END - BIOS_BEGIN, E820_TYPE_RAM);
/// e820__update_table(e820_table);
/// ```
/// The first page is BIOS-owned but "generally not listed as such in the
/// E820 table" (setup.c:756-763 comment), so it is flipped to RESERVED;
/// the 640K->1M PC BIOS area is removed from RAM if a BIOS misreported it.
/// The trailing `e820__update_table` re-sanitizes (the baseline ignores its
/// return; mirrored). `nr` is updated to the sanitized count.
///
/// Caller invariant: single-threaded early boot; `entries` is the kernel
/// e820 table, `scratch` the update sweep scratch.
pub fn trim_bios_range(entries: &mut [E820Entry], nr: &mut u32, scratch: &mut UpdateScratch) {
    let _updated = range_update(entries, nr, 0, PAGE_SIZE, E820_TYPE_RAM, E820_TYPE_RESERVED);
    range_remove(
        entries,
        nr,
        BIOS_BEGIN,
        BIOS_END - BIOS_BEGIN,
        E820_TYPE_RAM,
    );
    if let UpdateOutcome::Done { new_nr } = update_table(entries, *nr, scratch) {
        *nr = new_nr;
    }
    // UpdateOutcome::Skipped: table untouched (nr unchanged) — mirrors the
    // baseline ignoring e820__update_table's return (setup.c:774).
}
