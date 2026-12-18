// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![forbid(unsafe_code)]

//! Ferrinux in-tree Rust memblock subset.
//!
//! Baseline-semantics mirror of the `mm/memblock.c` region-list operations
//! the x86 early-boot memory flow uses, plus the `e820__memblock_setup`
//! ingestion bridge — pinned reference tree Linux stable v7.3.9, commit
//! `d88db0afbbce`. Design note: `docs/design/x86-memory-slice.md` §3.3/§3.5
//! /§4 (M-B.5c).
//!
//! - [`region`] — the sorted/disjoint/minimal region list (`memblock_add_range`
//!   memblock.c:610-714, `memblock_remove_range`, `__next_mem_pfn_range`
//!   page accounting memblock.c:1446-1472) and its page/intersection
//!   queries. Recorded out-of-slice simplifications (array resize, NUMA,
//!   movable-node, region flags) are enumerated in that module's doc with
//!   citations.
//! - [`alloc`] — the allocation subset `relocate_initrd` exercises (M-B.7,
//!   design §3.6): `__next_mem_range_rev` free-range iterator,
//!   `__memblock_find_range_top_down` search, `memblock_alloc_range_nid`
//!   slice (top-down — `memblock.bottom_up == false` is the kernel-proper
//!   fact), `memblock_phys_free` early-boot branch, plus the recorded
//!   slice MODELS for the `pfn_range_is_mapped` predicate and the
//!   `PFN_PHYS(max_pfn_mapped)` allocation bound.
//! - [`ingest`] — `e820__memblock_setup` (e820.c:1288-1348): per sanitized
//!   e820 entry, `SOFT_RESERVED` -> reserve, `RAM` -> add, overflow/other
//!   -> skip. The `memblock_set_current_limit(ISA_END_ADDRESS)` /
//!   `memblock_allow_resize()` preamble is recorded as not affecting the
//!   added regions (current_limit constrains allocation/resize only —
//!   see [`region`]).
//!
//! This crate is test-only tooling for the kernel image in the sense that
//! it is linked INTO the kernel (it is kernel logic); the C oracles under
//! `tools/oracle/` are the differential harnesses and are never linked.

pub mod alloc;
pub mod region;

use e820::{E820Entry, E820_TYPE_RAM, E820_TYPE_SOFT_RESERVED};
pub use region::{
    pfn_down, pfn_up, Region, RegionList, MemblockError, MEMBLOCK_MAX_REGIONS,
    PAGE_SHIFT, PAGE_SIZE,
};

/// Mirror of `e820__memblock_setup`'s ingestion loop (e820.c:1332-1347),
/// over an already-sanitized (and, per the payload's pipeline, trim_bios
///_-range-adjusted) e820 table.
///
/// Baseline per-entry logic (e820.c:1334-1346):
/// ```c
/// end = entry->addr + entry->size;
/// if (end != (resource_size_t)end)   // overflow guard
///     continue;
/// if (entry->type == E820_TYPE_SOFT_RESERVED)
///     memblock_reserve(entry->addr, entry->size);
/// if (entry->type != E820_TYPE_RAM)
///     continue;
/// memblock_add(entry->addr, entry->size);
/// ```
///
/// The overflow guard is a no-op on x86_64: `resource_size_t` is `u64`
/// (CONFIG_PHYS_ADDR_T_64BIT), so `end != (resource_size_t)end` is always
/// false; moreover a successful `e820__update_table` already bails on any
/// `addr + size < addr` entry (e820.c:352-355, design note §3.2), so no
/// ingested entry can overflow. It is recorded here rather than silently
/// dropped. `memblock_reserve` for SOFT_RESERVED falls through to the
/// `!= RAM` check and is NOT added (SOFT_RESERVED != RAM) — mirrored.
///
/// Returns the number of entries that resulted in a `memblock_add` (RAM),
/// for evidence/counting; reservation count is not separately returned (the
/// reserved list reflects it).
pub fn ingest_e820_table(
    table: &[E820Entry],
    memory: &mut RegionList,
    reserved: &mut RegionList,
) -> Result<usize, MemblockError> {
    let mut added = 0usize;
    for e in table.iter() {
        // Overflow guard: no-op on x86_64 (resource_size_t == u64) and
        // unreachable after a successful sanitize — see doc.
        let _end = e.addr.wrapping_add(e.size);

        if e.r#type == E820_TYPE_SOFT_RESERVED {
            reserved.add(e.addr, e.size)?;
        }
        if e.r#type != E820_TYPE_RAM {
            continue;
        }
        memory.add(e.addr, e.size)?;
        added += 1;
    }
    Ok(added)
}