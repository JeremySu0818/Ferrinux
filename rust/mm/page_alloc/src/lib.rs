// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
// F.3a kept the crate fully safe; F.3b added ONE in-place payload
// constructor (`objfree::BuddyObjModel::init_in_place` — the ~7.6 KiB
// model value cannot be a temporary on the 16 KiB boot stack); F.3c
// added the identity-address accessors of the sparse section table +
// the section-backed struct-page reads (`sparse` / `store` — the
// kernel's pfn↔address world is inherently raw). Every reviewed site
// carries its safety invariant at the `allow`; the crate default
// stays `deny` and every other module remains unsafe-free.
#![deny(unsafe_code)]

//! Ferrinux in-tree Rust buddy-allocator subset.
//!
//! Baseline-semantics mirror of the boot free path + allocation core
//! (`mm/page_alloc.c`, `mm/memblock.c`, `mm/mm_init.c` — frozen tree
//! v7.3.9 `d88db0afbbce`), used by the x86 early-boot memory flow.
//!
//! # What is mirrored (F.3e — the boot free path IS the object path)
//!
//! [`objfree`] is the boot `memblock_free_all` over the REAL page
//! objects: the free-range walk over the payload's memblock region
//! model (memory minus reserved — the `__next_mem_range` lockstep
//! intersection, [`free::FreeRangeWalk`]), the `__free_memory_core`
//! clamp, the `__free_pages_memory` chunk decomposition, the
//! `split_large_buddy` pageblock cap and the `__free_one_page`
//! insert+coalesce core — threaded as intrusive list_heads through the
//! sparse memmap with the real section-usemap pageblock fields,
//! PageBuddy/private-order state and the live NR_FREE_PAGES/managed/
//! totalram counters. The M-B.11b COUNT model (`BuddyFreeModel` +
//! the `ListSink` replay, design §3.10 D16) was RETIRED at F.3e with
//! its last consumer; what [`free`] keeps is what every path shares:
//! the frozen constants, the [`free::zone_spans`] zone-geometry
//! mirror and the [`free::mobility_disabled_from_present`] gate.
//!
//! # F.3a — the OBJECT track (docs/inventory/08)
//!
//! [`obj`] mirrors `struct page` itself (the DWARF-pinned 64-byte
//! layout + the page flags/page_type/refcount semantics), [`sparse`]
//! is the SPARSEMEM EXTREME section table + the `sparse_init` walks
//! (root table, chunks, usemaps, one PMD memmap block per present
//! section — F.3c), [`store`] is the section-backed mem_map
//! (the encoded `pfn_to_page` translation), and [`objfree`] is the
//! buddy allocator OVER THE REAL PAGE OBJECTS: ZoneObj free areas
//! with intrusive list_heads threaded through the memmap, the
//! section usemap pageblock fields, PageBuddy/private-order state,
//! the real NR_FREE_PAGES/managed/totalram counters, the
//! memmap_init + reserved-marking page walks and the
//! `memblock_free_all` free chain. The object path is the LIVE
//! payload boot free since F.3e; it was proven equivalent on the
//! SHARED oracle corpus (tests/buddy_obj_oracle_dump.rs — the third
//! side of the byte-diff triangle) plus its own differential tests.
//!
//! # Recorded out-of-slice simplifications (design §3.10 D16/D20)
//!
//! - The per-page struct-page state (PageReserved/refcount effects of
//!   `__free_pages_core`-early) is not modeled — no observable effect
//!   on the free-list state or the conservation invariants.
//! - `__free_pages_prepare` (the boot-fresh-page model: every bad-state
//!   branch cold pre-consumer — design §3.10 step 7) reduces to "pass".
//! - The compaction capture (`task_capc` — the boot task has no capture
//!   control; kcompactd starts later) reduces to "no capture".
//! - The cross-range buddy soundness (the per-range index is sufficient:
//!   a buddy pair straddling a free-range boundary can never match a
//!   previous-range head — the head-block-containment argument,
//!   tools/oracle/buddy-free/README.md) is recorded, not re-derived.
//! - The slowpath allocation subsystems (reclaim/OOM/compaction) and
//!   the D20 recorded-unmodeled list: out of slice (M-B.11c/d triggers).

pub mod alloc;
pub mod free;
pub mod obj;
pub mod objalloc;
pub mod objfree;
pub mod sparse;
pub mod store;

pub use free::{
    mobility_disabled_from_present, FreeRangeWalk, ZoneSpans, zone_spans,
    MAX_NR_ZONES, MIGRATE_MOVABLE, MIGRATE_PCPTYPES, MIGRATE_RECLAIMABLE,
    MIGRATE_TYPES, MIGRATE_UNMOVABLE, NR_PAGE_ORDERS, PAGEBLOCK_MAP_CAP,
    PAGEBLOCK_NR_PAGES, PAGEBLOCK_ORDER, ZONE_DMA, ZONE_DMA32, ZONE_MOVABLE,
    ZONE_NORMAL,
};

pub use alloc::{
    AllocContext, AllocError, BuddyAllocModel, FallbackResult, PcpState,
    RmqueueMode, ALLOC_LIST_CAP, ALLOC_NOFRAGMENT, PAGE_ALLOC_COSTLY_ORDER,
};

pub use obj::{
    PageObj, ObjError, LIST_POISON1, LIST_POISON2, NODES_MASK,
    NODES_PGSHIFT, PAGE_FLAGS_CHECK_AT_PREP, PAGE_OBJ_SIZE, PAGE_TYPE_NONE,
    PGTY_BUDDY, PG_LRU, PG_RESERVED, ZONEID_MASK, ZONEID_PGSHIFT, ZONES_MASK,
    ZONES_PGSHIFT,
};

pub use store::PageArena;

pub use sparse::{
    MemmapSpan, MemSection, MemSectionUsage, SectionTable, SparseError,
    SparseStats, MAX_DMA_ADDRESS, MEM_SECTION_USAGE_SIZE,
    NR_MEM_SECTIONS, NR_SECTION_ROOTS, PFN_SECTION_SHIFT, SECTIONS_PER_ROOT,
    SECTION_HAS_MEM_MAP, SECTION_IS_EARLY, SECTION_IS_ONLINE,
    SECTION_MAP_MASK, SECTION_MAP_SIZE, SECTION_MARKED_PRESENT,
};

pub use objfree::{
    BuddyObjError, BuddyObjModel, FreeArea, ListHead, ZoneObj, FPI_NONE,
    FPI_SKIP_REPORT_NOTIFY, FPI_TO_TAIL, MIGRATE_HIGHATOMIC,
    PAGES_PER_SECTION,
};
