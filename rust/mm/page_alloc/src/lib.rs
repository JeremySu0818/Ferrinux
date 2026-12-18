// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
// F.3a kept the crate fully safe; F.3b needs ONE in-place payload
// constructor (`objfree::BuddyObjModel::init_in_place` — the ~7.6 KiB
// model value cannot be a temporary on the 16 KiB boot stack), whose
// raw writes are provably confined to a caller-pinned static slot.
// The crate default stays `deny`; that one fn carries a documented
// `allow` (reviewed: AGENTS unsafe-invariant rule); every other
// module remains unsafe-free under `deny`.
#![deny(unsafe_code)]

//! Ferrinux in-tree Rust buddy-allocator subset.
//!
//! Baseline-semantics mirror of the boot free path + allocation core
//! (`mm/page_alloc.c`, `mm/memblock.c`, `mm/mm_init.c` — frozen tree
//! v7.3.9 `d88db0afbbce`), used by the x86 early-boot memory flow.
//!
//! # What is mirrored (M-B.11b — the boot free path)
//!
//! [`free`] mirrors the `memblock_free_all` chain end-to-end over the
//! payload's memblock region model: the free-range walk (memory minus
//! reserved — the `__next_mem_range` lockstep intersection), the
//! `__free_memory_core` clamp, the `__free_pages_memory` chunk
//! decomposition, the `split_large_buddy` pageblock cap, and the
//! `__free_one_page` insert+coalesce core — with the design §3.10 D16
//! representation (per-(zone, order, mt) counts + the per-range
//! transient positional index; the full block lists live oracle-side
//! and mirror-side via the [`free::ListSink`] events).
//!
//! # F.3a — the OBJECT track (docs/inventory/08)
//!
//! [`obj`] mirrors `struct page` itself (the DWARF-pinned 64-byte
//! layout + the page flags/page_type/refcount semantics), [`store`]
//! is the flat mem_map arena (the SPARSEMEM_VMEMMAP address
//! translation), and [`objfree`] is the buddy allocator OVER THE REAL
//! PAGE OBJECTS: ZoneObj free areas with intrusive list_heads
//! threaded through the arena, PageBuddy/private-order state, the
//! real NR_FREE_PAGES/managed/totalram counters, the memmap_init +
//! reserved-marking page walks and the `memblock_free_all` free chain.
//! The count model ([`free`]) remains the LIVE payload path until the
//! F.3 units rewire the consumers; the object model is proven
//! equivalent on the SHARED oracle corpus
//! (tests/buddy_obj_oracle_dump.rs — the third side of the byte-diff
//! triangle) plus its own differential tests.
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
pub mod objfree;
pub mod store;

pub use free::{
    boot_free_path_check, BuddyFreeError, BuddyFreeInput, BuddyFreeModel,
    BuddyFreeResult, FreeRangeWalk, ListSink, NoopSink, ZoneSpans,
    zone_spans, MAX_NR_ZONES, MIGRATE_MOVABLE, MIGRATE_PCPTYPES,
    MIGRATE_RECLAIMABLE, MIGRATE_TYPES, MIGRATE_UNMOVABLE, NR_PAGE_ORDERS,
    PAGEBLOCK_MAP_CAP, PAGEBLOCK_NR_PAGES, PAGEBLOCK_ORDER, RANGE_INDEX_CAP,
    ZONE_DMA, ZONE_DMA32, ZONE_MOVABLE, ZONE_NORMAL,
};

pub use alloc::{
    AllocContext, AllocError, BuddyAllocModel, FallbackResult, PcpState,
    RmqueueMode, ALLOC_LIST_CAP, ALLOC_NOFRAGMENT, PAGE_ALLOC_COSTLY_ORDER,
};

pub use obj::{
    PageObj, ObjError, LIST_POISON1, LIST_POISON2, NODES_MASK,
    NODES_PGSHIFT, PAGE_FLAGS_CHECK_AT_PREP, PAGE_OBJ_SIZE, PAGE_TYPE_NONE,
    PGTY_BUDDY, PG_RESERVED, ZONEID_MASK, ZONEID_PGSHIFT, ZONES_MASK,
    ZONES_PGSHIFT,
};

pub use store::PageArena;

pub use objfree::{
    BuddyObjError, BuddyObjModel, FreeArea, ListHead, ZoneObj, FPI_NONE,
    FPI_SKIP_REPORT_NOTIFY, FPI_TO_TAIL, MIGRATE_HIGHATOMIC,
    PAGES_PER_SECTION,
};
