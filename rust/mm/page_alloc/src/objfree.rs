// SPDX-License-Identifier: GPL-2.0-only
//! F.3a: the buddy allocator over REAL page objects — the zone /
//! free_area / intrusive-list core + the boot free path and the
//! struct-page init walk (mm/page_alloc.c + mm/mm_init.c +
//! mm/memblock.c + mm/page_alloc.h + include/linux/list.h — frozen
//! tree v7.3.9 `d88db0afbbce`).
//!
//! This is the object-level replacement of the D16 count model
//! ([`crate::free`]): the per-(zone, order, mt) COUNTS + the transient
//! positional index are replaced by the C data structures themselves —
//! [`ZoneObj`] free areas with intrusive list_heads threaded through
//! the [`PageArena`] memmap, PageBuddy/page-private order state on the
//! pages, and the real NR_FREE_PAGES / managed / totalram counters.
//!
//! # Frozen cites
//!
//! - [`ZoneObj`] / [`FreeArea`]: mmzone.h struct zone (the boot-slice
//!   members) + struct free_area (DWARF pin: 72 B — free_list
//!   [MIGRATE_TYPES] @ 0 + nr_free @ 64; gdb on the reference-.config
//!   build btf-20261218T135138Z).
//! - The list ops: list.h __list_add (the WRITE_ONCE order), list_add,
//!   list_add_tail, list_del (__list_del_entry + the LIST_POISON
//!   writes).
//! - The accounting: `account_freepages` (page_alloc.c:789-804 — the
//!   is_migrate_isolate gate false (MEMORY_ISOLATION unset), the CMA
//!   leg dead, the HIGHATOMIC (= MIGRATE_PCPTYPES = 3, mmzone.h:122)
//!   counter leg LIVE).
//! - `__add_to_free_list` (:807-830 — nr_free++ + the
//!   NR_FREE_PAGES_BLOCKS order gate); `__del_page_from_free_list`
//!   (:857-878 — list_del + __ClearPageBuddy + private 0 + nr_free-- +
//!   the blocks counter).
//! - `__free_one_page` (:953-1041): the merge loop with
//!   `find_buddy_page_pfn` (page_alloc.h:201-214) + `page_is_buddy`
//!   (:143-161 — PageBuddy + buddy_order + zone-id) + the pageblock
//!   merge guard (:988-999, `migratetype_is_mergeable`) +
//!   `change_pageblock_range` (:918-927); done_merging: the loop's
//!   last `buddy_pfn` (init 0, :959) + `set_buddy_order` (:727-731) +
//!   the to_tail decision (FPI_TO_TAIL / is_shuffle_order false
//!   (SHUFFLE unset) / `buddy_merge_likely` (:903-916 — the parent's
//!   order+1 buddy: PageBuddy + order + zone-id)) +
//!   `__add_to_free_list`.
//! - `free_one_page` (:1569-1605): the lock leg (single-thread —
//!   elided), the trylock_free_pages llist drain (EMPTY at boot — the
//!   LIVE check), `split_large_buddy` (:1537-1558 — the pageblock-
//!   order cap + the per-piece mt read; the zone comes from the chunk
//!   HEAD (`page_zone(page)` at `__free_pages_ok` :1611 — the MAX_
//!   ORDER block never crosses a 4 KiB-aligned zone limit: chunks are
//!   self-aligned and the limits (16 MiB = 2^12 pfns, 4 GiB = 2^20
//!   pfns) are multiples of every chunk size — the same alignment
//!   argument the count model records).
//! - `__free_pages_ok` (:1607-1616) → `__free_pages_prepare`
//!   (:1331-1476 — the non-debug effect subset: the tail `flags &=
//!   ~PAGE_FLAGS_CHECK_AT_PREP` loop (:1400-1425), the page_type reset
//!   (:1418-1421), the head flag mask + `private = 0` (:1427-1434);
//!   the is_check_pages_enabled / HWPoison legs dead (DEBUG_VM/
//!   MEMORY_FAILURE unset) — recorded).
//! - `__free_pages_core` (:1617-1665 — the MEMINIT_EARLY leg: the
//!   per-page ClearPageReserved + count 0, the `managed_pages += nr`
//!   restore (:1648), then `__free_pages_ok(FPI_TO_TAIL)`; the
//!   unaccepted-memory leg dead).
//! - The memmap init: `memmap_init` (mm_init.c:940-963) +
//!   `memmap_init_zone_range` (:915-938 — the clamp + the persistent
//!   hole_pfn) + `memmap_init_range` (:847-913 — DEFERRED unset: every
//!   pfn gets `__init_single_page`; the pageblock-aligned
//!   `init_pageblock_migratetype(MIGRATE_MOVABLE)`) +
//!   `init_unavailable_range` (:568-583 — valid pfns get
//!   `__init_single_page` + `__SetPageReserved`).
//! - The reserved marking: `memmap_init_reserved_pages`
//!   (memblock.c:2424-2459 — the NOMAP-region leg + the node-id
//!   re-set loop are no-ops for the flat-flag region model (recorded);
//!   the reserved walk: `memmap_init_reserved_range` (:2380-2400) =
//!   valid-pfn `__SetPageReserved` (the init_deferred_page leg dead —
//!   DEFERRED unset)).
//! - `memblock_free_all` (memblock.c:2494-2503): `free_unused_memmap`
//!   early-returns under SPARSEMEM_VMEMMAP (:2283-2286 — the model IS
//!   the VMEMMAP flat translation, [`crate::store`]);
//!   reset_all_zones_managed_pages (the fresh-model equivalent — the
//!   managed counters start at 0 and the free path restores them);
//!   `free_low_memory_core_early` (:2461-2479 — the
//!   memblock_clear_hotplug no-op (no hotplug-flagged regions in the
//!   flat-flag model — recorded), the free-range walk →
//!   `__free_memory_core` (:2351-2370 — the HIGHMEM-unset max_low_pfn
//!   clamp LIVE) → `__free_pages_memory` (:2329-2349 — the chunk
//!   decomposition)); `totalram_pages_add(pages)` (:2502).
//!
//! # Recorded reductions (single-thread boot; F.2 discipline —
//! consistency CHECKS stay LIVE)
//!
//! - zone->lock spin acquire/release: elided (no other CPUs at boot).
//! - compaction_capture: capc NULL at boot → false.
//!   page_reporting_notify_free: PAGE_REPORTING unset → no-op.
//! - page_is_guard: DEBUG_PAGEALLOC unset → false (the guard-merge leg
//!   dead). No compound pages at boot (PG_head never set) — the
//!   compound branches dead.
//! - `page_zone(page)` reads the REAL page flags (zonenum).
//! - List slots hold IDENTITY ADDRESSES; a slot behind a head
//!   reference is resolved against the head of the list the operation
//!   names (C needs no hint — a page's links only ever reference its
//!   own list; the merge/del call sites pass the buddy's ACTUAL
//!   insertion mt, mirroring the C `buddy_mt` usage).
//! - F.3c: the pageblock mt map IS the C usemap — the per-section
//!   `usage->pageblock_flags` 4-bit fields ([`crate::sparse`],
//!   page_alloc.c:335-470); the D16-bounded flat `[u8; CAP]` map that
//!   the F.3a first cut reused from the count model is retired.
//!
//! # F.3c — sparse section backing
//!
//! The memmap is no longer one flat arena: [`crate::sparse`] builds
//! the EXTREME `mem_section` table (root table + chunks), marks
//! sections present from the memblock memory list, allocates one
//! PMD_SIZE memmap block per present section and folds the encoded
//! `section_mem_map` + usemap exactly as `sparse_init_nid` does. The
//! model's `pfn_valid` is the table's `section_present` (+ the x86
//! `pfn < max_pfn` bound) — the same partition the F.3b region-
//! overlap witness computed.

use crate::alloc::{PCP_BATCH_SCALE_MAX, PCPF_FREE_HIGH_BATCH, PCPF_PREV_FREE_HIGH_ORDER};
use crate::free::{
    FreeRangeWalk, MAX_NR_ZONES, MAX_PAGE_ORDER, MIGRATE_MOVABLE, MIGRATE_PCPTYPES, MIGRATE_TYPES,
    NR_PAGE_ORDERS, PAGEBLOCK_NR_PAGES, PAGEBLOCK_ORDER, ZONE_MOVABLE, ZoneSpans,
    migratetype_is_mergeable,
};
use crate::obj::{ObjError, PAGE_FLAGS_CHECK_AT_PREP, PAGE_TYPE_NONE, PG_HEAD, PageObj};
use crate::store::{PageArena, PageData};
use memblock::{RegionList, pfn_down, pfn_up};

/// mmzone.h struct free_area (the DWARF pin at the module head).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FreeArea {
    pub free_list: [ListHead; MIGRATE_TYPES],
    pub nr_free: u64,
}

/// include/linux/list.h struct list_head (the sentinel form inside a
/// FreeArea; the page-embedded form lives in PageObj::next/prev).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ListHead {
    pub next: u64,
    pub prev: u64,
}

const _: () = {
    assert!(core::mem::size_of::<FreeArea>() == 72);
    assert!(core::mem::offset_of!(FreeArea, free_list) == 0);
    assert!(core::mem::offset_of!(FreeArea, nr_free) == 64);
    assert!(core::mem::size_of::<ListHead>() == 16);
};

/// The boot-slice `struct zone` members (mmzone.h; the watermark/
/// pageset/lock members are the consumer-era domain — tracked).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZoneObj {
    /// mmzone.h zone_start_pfn.
    pub zone_start_pfn: u64,
    /// mmzone.h spanned_pages.
    pub spanned_pages: u64,
    /// mmzone.h present_pages.
    pub present_pages: u64,
    /// mmzone.h managed_pages (atomic_long — the plain i64 under the
    /// single-thread reduction).
    pub managed_pages: i64,
    /// The NR_FREE_PAGES zone vmstat (zone_page_state fold).
    pub nr_free_pages: i64,
    /// The NR_FREE_PAGES_BLOCKS vmstat (the add/del order gates —
    /// no boot-slice reader yet, carried for the consumer era).
    pub nr_free_pages_blocks: i64,
    /// zone->nr_free_highatomic (account_freepages HIGHATOMIC leg).
    pub nr_free_highatomic: i64,
    /// zone->initialized (the __free_one_page VM_BUG_ON input — LIVE).
    pub initialized: bool,
    /// mmzone.h struct free_area free_area[MAX_PAGE_ORDERS].
    pub free_area: [FreeArea; NR_PAGE_ORDERS],
}

/// mmzone.h:122 MIGRATE_HIGHATOMIC (= MIGRATE_PCPTYPES, CMA unset).
pub const MIGRATE_HIGHATOMIC: u8 = MIGRATE_PCPTYPES;

/// FPI flags (page_alloc.c:69-98 — the modeled subset; FPI_NOLOCK (1
/// << 2) and FPI_PREPARED (1 << 3) are the runtime-era legs — the
/// fail-loud [`BuddyObjError::FpiLeg`] guards them).
pub const FPI_NONE: u32 = 0;
pub const FPI_SKIP_REPORT_NOTIFY: u32 = 1 << 0;
pub const FPI_TO_TAIL: u32 = 1 << 1;
const FPI_NOLOCK: u32 = 1 << 2;
const FPI_PREPARED: u32 = 1 << 3;

/// The fail-loud errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuddyObjError {
    /// A page-object operation violation (the live VM_BUG colliders).
    Page(ObjError),
    /// A pfn outside the memmap arena reached a page/zone operation
    /// (the validity argument bounds every legitimate read — this is
    /// its LIVE carrier).
    PfnOutOfRange { pfn: u64 },
    /// `VM_BUG_ON(!zone_is_initialized)` (page_alloc.c:968).
    ZoneUninitialized { zone: usize },
    /// `VM_BUG_ON_PAGE(pfn & ((1 << order) - 1))` (page_alloc.c:971).
    MisalignedFree { pfn: u64, order: u32 },
    /// `VM_BUG_ON_PAGE(bad_range(zone, page))` (page_alloc.c:972) —
    /// the span-containment leg (the present sub-legs are DEBUG-only —
    /// recorded).
    BadRange { pfn: u64, zone: usize },
    /// A list walk reached an address that is neither the list head
    /// nor an arena page (the LIST_POISON catcher domain — LIVE).
    CorruptList { addr: u64 },
    /// The free path found a page to delete from a list whose state
    /// denies list membership (fail-loud).
    NotOnList { pfn: u64 },
    /// The zone trylock_free_pages llist with content (the FPI_NOLOCK
    /// runtime leg — never at boot; fail-loud).
    LlistDrain,
    /// `VM_WARN_ONCE(get_pageblock_migratetype(page) != migratetype)`
    /// (the add/del guards — LIVE as an error).
    MigratetypeMismatch { pfn: u64, expected: u8, found: u8 },
    /// An X mark (PageLRU) on a PageBuddy page (the harness
    /// `apply_x_marks` "already listed" fatal — the LRU-page-not-free
    /// invariant).
    MarkOnBuddy { pfn: u64 },
    /// An X mark on an already-PageLRU page (the
    /// `VM_BUG_ON_FOLIO(folio_test_lru)` analogue).
    MarkLruDup { pfn: u64 },
    /// An X mark on a Reserved page (the harness "is Reserved
    /// (hole/tail)" fatal — an LRU page is real consumer memory).
    MarkOnReserved { pfn: u64 },
    /// An oracle-corpus seed on an already-PageBuddy page (the harness
    /// `apply_initial_lists` "already listed" fatal — no
    /// double-listing).
    SeedListed { pfn: u64 },
    /// An oracle-corpus seed on a Reserved page (the harness
    /// `apply_initial_lists` "is Reserved (hole/tail)" fatal).
    SeedReserved { pfn: u64 },
    /// The runtime free entry reached a PageBuddy page (the
    /// ___free_pages single-drop refcount guard's OBJECT analogue —
    /// the count model's `FreeOnFreePage`; the real flag is the state
    /// evidence).
    FreeOnFreePage { pfn: u64 },
    /// The array-model pcp list at capacity (the boot-pageset drain
    /// proof bounds the real length to 1 — the
    /// `free_frozen_page_commit` gate; LIVE as an error if the proof
    /// is ever violated).
    PcpOverflow,
    /// An unimplemented FPI leg (FPI_NOLOCK/FPI_PREPARED).
    FpiLeg(u32),
    /// order > MAX_PAGE_ORDER.
    OrderRange { order: u32 },
    /// A pageblock-order subtraction underflow (caller discipline —
    /// change_pageblock_range is order >= pageblock_order only).
    OrderUnderflow { order: u32 },
}

impl From<ObjError> for BuddyObjError {
    fn from(e: ObjError) -> Self {
        BuddyObjError::Page(e)
    }
}

/// PAGES_PER_SECTION (mmzone.h:1962 + include/linux/sparsemem.h:27
/// SECTION_SIZE_BITS 27) — the memmap/validity section granularity.
/// F.3c: the definition moved to [`crate::sparse`] (the upstream
/// sparsemem.h home); re-exported for the payload memmap sizing and
/// the historical import paths.
pub use crate::sparse::PAGES_PER_SECTION;

/// The list-slot reference: an arena page or one zone free-list head.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Slot {
    Page(u64),
    Head(usize, usize, u8),
}

/// The buddy allocator over real page objects (see the module
/// documentation).
pub struct BuddyObjModel<'a> {
    pub zones: [ZoneObj; MAX_NR_ZONES],
    pub memmap: PageArena<'a>,
    /// The DIRECT-MAP byte window (M-B.22 — the slab bytes ARE the
    /// page blocks: slub.c:3495 `start = slab_address(slab)`; design
    /// docs/design/backing-owned-pages.md). Consumers key access by
    /// kernel address; the window covers the managed span.
    pub page_data: PageData<'a>,
    /// The node id (the single-node boot slice).
    pub node_id: u64,
    /// The identity address of `zones[0]` — the C `struct zone *`
    /// values stored in the list links. CALLER-PINNED STABILITY (the
    /// PageArena base_addr contract; the payload uses a static).
    zone_base_addr: u64,
    /// The build_all_zonelists mobility gate (the
    /// change_pageblock_range force input — the count model's
    /// derivation).
    pub mobility_disabled: bool,
    /// `totalram_pages()` (the memblock_free_all fold).
    pub totalram_pages: u64,
    /// mm_init.c:127 `highest_memmap_pfn`.
    pub highest_memmap_pfn: u64,
    /// The zone trylock_free_pages llist heads (free_one_page's drain
    /// input — always EMPTY at boot; the LIVE check carrier).
    trylock_free_pages: [u64; MAX_NR_ZONES],
    /// The pages freed by the LAST [`Self::memblock_free_all`] run.
    pub last_freed: u64,
    /// The pcp bookkeeping (F.4b — the runtime `free_the_page` era;
    /// the D19 boot pageset: high_min = high_max = 0, batch = 1).
    /// The count model's [`crate::alloc::PcpState`] type is REUSED
    /// (the shared pcp state machine — the list content is the array
    /// model, not the PageObj `pcp_list` intrusive links; the
    /// intrusive pcp links are the payload pcp-era tracked leg,
    /// recorded — the drain bound makes the content unobservable
    /// beyond the P records the array reproduces exactly).
    pub pcp: crate::alloc::PcpState,
}

impl<'a> BuddyObjModel<'a> {
    /// The model over an arena + page window. `zone_base_addr` is the
    /// STABLE identity address of the zones array (see the field docs
    /// — the links hold these addresses). The free-list heads are
    /// INIT_LIST_HEAD-ed (free_area_init_core's INIT_LIST_HEAD loop —
    /// the empty-list self-links carry the head ADDRESSES exactly as
    /// C). `spans` are the node-clamped zone spans (the payload: the
    /// Mb9ZoneModel; the mirror: [`crate::free::zone_spans`]).
    pub fn new(
        zone_base_addr: u64,
        memmap: PageArena<'a>,
        page_data: PageData<'a>,
        spans: &ZoneSpans,
        mobility_disabled: bool,
    ) -> Self {
        let zones = core::array::from_fn(|z| Self::build_zone(z, spans, zone_base_addr));
        BuddyObjModel {
            zones,
            memmap,
            page_data,
            node_id: 0,
            zone_base_addr,
            mobility_disabled,
            totalram_pages: 0,
            highest_memmap_pfn: 0,
            pcp: crate::alloc::PcpState::new(),
            trylock_free_pages: [0; MAX_NR_ZONES],
            last_freed: 0,
        }
    }

    /// Build ONE zone (the free_area_init_core INIT_LIST_HEAD loop —
    /// the empty-list self-links carry the head address derived from
    /// `zone_base_addr`). Shared by [`Self::new`] and
    /// [`Self::init_in_place`].
    fn build_zone(z: usize, spans: &ZoneSpans, zone_base_addr: u64) -> ZoneObj {
        let zone_size = core::mem::size_of::<ZoneObj>() as u64;
        let fa_off = core::mem::offset_of!(ZoneObj, free_area) as u64;
        let mut zone = ZoneObj {
            zone_start_pfn: spans.zone_start[z],
            spanned_pages: spans.zone_spanned[z],
            present_pages: spans.zone_present[z],
            managed_pages: 0,
            nr_free_pages: 0,
            nr_free_pages_blocks: 0,
            nr_free_highatomic: 0,
            initialized: spans.zone_spanned[z] != 0,
            free_area: [FreeArea {
                free_list: [ListHead { next: 0, prev: 0 }; MIGRATE_TYPES],
                nr_free: 0,
            }; NR_PAGE_ORDERS],
        };
        for (o, area) in zone.free_area.iter_mut().enumerate() {
            for (mt, head) in area.free_list.iter_mut().enumerate() {
                let a =
                    zone_base_addr + z as u64 * zone_size + fa_off + o as u64 * 72 + mt as u64 * 16;
                head.next = a;
                head.prev = a;
            }
        }
        zone
    }

    /// The PAYLOAD boot-site constructor: build the model IN PLACE at
    /// `dst` (the whole value — the four zones + the 4 KiB pageblock
    /// map — exceeds a safe boot-stack temporary, so no stack copy:
    /// each zone is built in a small local and written, the byte
    /// arrays are written with `write_bytes`). `zone_base_addr` is
    /// DERIVED from `dst` — the identity address the zones array
    /// lives at (the list links are pure address arithmetic, so the
    /// value is self-consistent from the moment it exists; the
    /// [`Self::zone_base_addr`] caller-pinned-stability contract is
    /// discharged by the static `dst`).
    ///
    /// # Safety
    /// * `dst` is valid for writing a `BuddyObjModel`, correctly
    ///   aligned, and not concurrently accessed for the write
    ///   duration (the payload's dedicated static + single-threaded
    ///   early boot).
    /// * `memmap` satisfies the [`PageArena`] caller-pinned-stability
    ///   contract for at least the model's lifetime (the payload:
    ///   memblock-RESERVED memory, never freed while the boot slice
    ///   runs).
    #[allow(unsafe_code)] // see the crate-level note (the single
    // reviewed exception): the raw writes here are the payload
    // static-slot in-place construction (boot-stack budget).
    pub unsafe fn init_in_place(
        dst: *mut BuddyObjModel<'a>,
        memmap: PageArena<'a>,
        page_data: PageData<'a>,
        spans: &ZoneSpans,
        mobility_disabled: bool,
    ) {
        // SAFETY: the caller contract (dst valid, aligned for the
        // type — hence for every field, `zones` included).
        let zone_base_addr = unsafe {
            (dst as *const u8).add(core::mem::offset_of!(BuddyObjModel<'a>, zones)) as u64
        };
        // SAFETY: the caller contract above; every field of the
        // target is written exactly once below and the function
        // performs NO read of the target before completion (the
        // per-field `addr_of_mut!` place expressions only take
        // addresses).
        unsafe {
            for z in 0..MAX_NR_ZONES {
                let zone = Self::build_zone(z, spans, zone_base_addr);
                core::ptr::addr_of_mut!((*dst).zones[z]).write(zone);
            }
            core::ptr::addr_of_mut!((*dst).memmap).write(memmap);
            core::ptr::addr_of_mut!((*dst).page_data).write(page_data);
            core::ptr::addr_of_mut!((*dst).node_id).write(0);
            core::ptr::addr_of_mut!((*dst).zone_base_addr).write(zone_base_addr);
            core::ptr::addr_of_mut!((*dst).mobility_disabled).write(mobility_disabled);
            core::ptr::addr_of_mut!((*dst).totalram_pages).write(0);
            core::ptr::addr_of_mut!((*dst).highest_memmap_pfn).write(0);
            core::ptr::addr_of_mut!((*dst).trylock_free_pages)
                .cast::<u8>()
                .write_bytes(0, MAX_NR_ZONES * core::mem::size_of::<u64>());
            core::ptr::addr_of_mut!((*dst).last_freed).write(0);
            core::ptr::addr_of_mut!((*dst).pcp).write(crate::alloc::PcpState::new());
        }
    }

    /// The identity address of the `free_list[mt]` head of
    /// (zone, order) — the C `&area->free_list[mt]`.
    pub(crate) fn head_addr(&self, zone: usize, order: usize, mt: usize) -> u64 {
        self.zone_base_addr
            + zone as u64 * core::mem::size_of::<ZoneObj>() as u64
            + core::mem::offset_of!(ZoneObj, free_area) as u64
            + order as u64 * 72
            + mt as u64 * 16
    }

    // ------------------------------------------------------------------
    // The slot accessors.
    // ------------------------------------------------------------------

    /// The link VALUE identifying a slot — the C `&list_head` address:
    /// `&page->buddy_list` (= page + 8) for pages, the head address
    /// for sentinels.
    pub(crate) fn slot_key(&self, s: Slot) -> u64 {
        match s {
            Slot::Page(pfn) => self.memmap.list_key_of(pfn),
            Slot::Head(z, o, mt) => self.head_addr(z, o, mt as usize),
        }
    }

    pub(crate) fn read_next(&self, s: Slot) -> u64 {
        match s {
            Slot::Page(pfn) => self
                .memmap
                .page(pfn)
                .map(|p| p.next)
                .unwrap_or(crate::obj::LIST_POISON1),
            Slot::Head(z, o, mt) => self.zones[z].free_area[o].free_list[mt as usize].next,
        }
    }

    fn read_prev(&self, s: Slot) -> u64 {
        match s {
            Slot::Page(pfn) => self
                .memmap
                .page(pfn)
                .map(|p| p.prev)
                .unwrap_or(crate::obj::LIST_POISON2),
            Slot::Head(z, o, mt) => self.zones[z].free_area[o].free_list[mt as usize].prev,
        }
    }

    fn write_next(&mut self, s: Slot, v: u64) {
        match s {
            Slot::Page(pfn) => {
                if let Some(p) = self.memmap.page_mut(pfn) {
                    p.next = v;
                }
            }
            Slot::Head(z, o, mt) => self.zones[z].free_area[o].free_list[mt as usize].next = v,
        }
    }

    fn write_prev(&mut self, s: Slot, v: u64) {
        match s {
            Slot::Page(pfn) => {
                if let Some(p) = self.memmap.page_mut(pfn) {
                    p.prev = v;
                }
            }
            Slot::Head(z, o, mt) => self.zones[z].free_area[o].free_list[mt as usize].prev = v,
        }
    }

    /// Resolve a stored link address into a slot. `head` is the head
    /// of the list the operation names (the recorded C deviation): an
    /// address equal to the head resolves to it; otherwise the arena
    /// resolves it to a page; anything else is corruption (LIVE).
    fn resolve_slot(&self, addr: u64, head: Slot) -> Result<Slot, BuddyObjError> {
        if matches!(head, Slot::Head(..)) && addr == self.slot_key(head) {
            return Ok(head);
        }
        match self.memmap.pfn_of_list_key(addr) {
            Some(pfn) => Ok(Slot::Page(pfn)),
            None => Err(BuddyObjError::CorruptList { addr }),
        }
    }

    // ------------------------------------------------------------------
    // The list.h primitives (the WRITE_ONCE order preserved — the
    // single-thread reduction is value-equivalent).
    // ------------------------------------------------------------------

    /// `__list_add(new, prev, next)`.
    fn list_add_slots(&mut self, new: Slot, prev: Slot, next: Slot) {
        let new_key = self.slot_key(new);
        let next_key = self.slot_key(next);
        let prev_key = self.slot_key(prev);
        self.write_prev(next, new_key);
        self.write_next(new, next_key);
        self.write_prev(new, prev_key);
        self.write_next(prev, new_key);
    }

    /// `list_add(new, head)`.
    fn list_add(&mut self, new: Slot, head: Slot) -> Result<(), BuddyObjError> {
        let next = self.resolve_slot(self.read_next(head), head)?;
        self.list_add_slots(new, head, next);
        Ok(())
    }

    /// `list_add_tail(new, head)`.
    pub(crate) fn list_add_tail(&mut self, new: Slot, head: Slot) -> Result<(), BuddyObjError> {
        let prev = self.resolve_slot(self.read_prev(head), head)?;
        self.list_add_slots(new, prev, head);
        Ok(())
    }

    /// `list_del(entry)` (the __list_del_entry links + the POISON
    /// writes; the __list_del_entry_valid catcher is the LIVE
    /// resolve_slot).
    pub(crate) fn list_del(&mut self, entry: Slot, head: Slot) -> Result<(), BuddyObjError> {
        let next_addr = self.read_next(entry);
        let prev_addr = self.read_prev(entry);
        let next = self.resolve_slot(next_addr, head)?;
        let prev = self.resolve_slot(prev_addr, head)?;
        self.write_prev(next, prev_addr);
        self.write_next(prev, next_addr);
        self.write_next(entry, crate::obj::LIST_POISON1);
        self.write_prev(entry, crate::obj::LIST_POISON2);
        Ok(())
    }

    /// `list_move_tail(entry, head)` (list.h — the `__list_del_entry`
    /// unlink (validity-checked, NO POISON writes: the entry stays
    /// live through the move) + the `list_add_tail` insert). C's
    /// `move_to_free_list` (page_alloc.c:832-856, the claim move) is
    /// the consumer (F.4a objalloc). The `old_head` is the entry's
    /// CURRENT list head (the sentinel-resolution context of the
    /// unlink leg); the entry's neighbour links are spliced, its own
    /// links are rewritten by the tail insert.
    pub(crate) fn list_move_tail(
        &mut self,
        entry: Slot,
        old_head: Slot,
        new_head: Slot,
    ) -> Result<(), BuddyObjError> {
        // __list_del_entry: the neighbours splice, NO poison.
        let next_addr = self.read_next(entry);
        let prev_addr = self.read_prev(entry);
        let next = self.resolve_slot(next_addr, old_head)?;
        let prev = self.resolve_slot(prev_addr, old_head)?;
        self.write_prev(next, prev_addr);
        self.write_next(prev, next_addr);
        // list_add_tail: the TAIL insert under new_head (rewrites the
        // entry's own links — the live-move leg).
        let prev_slot = self.resolve_slot(self.read_prev(new_head), new_head)?;
        self.list_add_slots(entry, prev_slot, new_head);
        Ok(())
    }

    // ------------------------------------------------------------------
    // The pageblock migratetype map — the section USEMAP
    // (usage->pageblock_flags, page_alloc.c:335-470; F.3c — this
    // replaced the count model's flat [u8; CAP] map).
    // ------------------------------------------------------------------

    pub(crate) fn set_pageblock_mt(&mut self, pfn: u64, mt: u8) -> Result<(), BuddyObjError> {
        self.memmap
            .table
            .set_pageblock_migratetype(pfn, mt)
            .map_err(|_| BuddyObjError::PfnOutOfRange { pfn })
    }

    /// `get_pfnblock_migratetype` (page_alloc.c:441-454). Unmapped
    /// sections read 0 (the old flat map's unwritten semantics — a
    /// C-world access never reaches them).
    pub fn get_pfnblock_migratetype(&self, pfn: u64) -> u8 {
        self.memmap.table.get_pageblock_migratetype(pfn)
    }

    /// The final pageblock mt at `pfn` (the U-line carrier — the count
    /// model's accessor).
    pub fn pageblock_mt_at(&self, pfn: u64) -> u8 {
        self.get_pfnblock_migratetype(pfn)
    }

    /// `change_pageblock_range` (page_alloc.c:918-927 + the
    /// set_pageblock_migratetype mobility force — the count model's
    /// representation).
    pub(crate) fn change_pageblock_range(
        &mut self,
        buddy_pfn: u64,
        order: u32,
        mt: u8,
    ) -> Result<(), BuddyObjError> {
        if order < PAGEBLOCK_ORDER {
            return Err(BuddyObjError::OrderUnderflow { order });
        }
        let nr_pageblocks = 1u64 << (order - PAGEBLOCK_ORDER);
        let mut pfn = buddy_pfn;
        for _ in 0..nr_pageblocks {
            let mut mt = mt;
            if self.mobility_disabled && mt < MIGRATE_PCPTYPES {
                mt = crate::free::MIGRATE_UNMOVABLE;
            }
            self.set_pageblock_mt(pfn, mt)?;
            pfn += PAGEBLOCK_NR_PAGES;
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // The vmstat accounting + the free-list membership ops.
    // ------------------------------------------------------------------

    /// `account_freepages` (page_alloc.c:789-804).
    pub(crate) fn account_freepages(&mut self, zone: usize, nr: i64, mt: u8) {
        // is_migrate_isolate: MEMORY_ISOLATION unset → false (dead).
        self.zones[zone].nr_free_pages += nr;
        // is_migrate_cma: CMA unset → false (dead).
        if mt == MIGRATE_HIGHATOMIC {
            self.zones[zone].nr_free_highatomic += nr;
        }
    }

    /// `__add_to_free_list` (page_alloc.c:807-830).
    pub(crate) fn add_to_free_list(
        &mut self,
        pfn: u64,
        zone: usize,
        order: usize,
        mt: u8,
        tail: bool,
    ) -> Result<(), BuddyObjError> {
        let found = self.get_pfnblock_migratetype(pfn);
        if found != mt {
            return Err(BuddyObjError::MigratetypeMismatch {
                pfn,
                expected: mt,
                found,
            });
        }
        let head = Slot::Head(zone, order, mt);
        let new = Slot::Page(pfn);
        if tail {
            self.list_add_tail(new, head)?;
        } else {
            self.list_add(new, head)?;
        }
        self.zones[zone].free_area[order].nr_free += 1;
        if order as u32 >= PAGEBLOCK_ORDER {
            // !is_migrate_isolate — always true (recorded).
            self.zones[zone].nr_free_pages_blocks += 1i64 << order;
        }
        Ok(())
    }

    /// `__del_page_from_free_list` (page_alloc.c:857-878).
    pub(crate) fn del_page_from_free_list(
        &mut self,
        pfn: u64,
        zone: usize,
        order: usize,
        mt: u8,
    ) -> Result<(), BuddyObjError> {
        let found = self.get_pfnblock_migratetype(pfn);
        if found != mt {
            return Err(BuddyObjError::MigratetypeMismatch {
                pfn,
                expected: mt,
                found,
            });
        }
        // page_reported → __ClearPageReported: PAGE_REPORTING unset →
        // never reported (recorded).
        self.list_del(Slot::Page(pfn), Slot::Head(zone, order, mt))?;
        let page = self
            .memmap
            .page_mut(pfn)
            .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
        page.clear_buddy()?;
        page.set_page_private(0);
        self.zones[zone].free_area[order].nr_free -= 1;
        if order as u32 >= PAGEBLOCK_ORDER {
            self.zones[zone].nr_free_pages_blocks -= 1i64 << order;
        }
        Ok(())
    }

    /// The ACCOUNTED `del_page_from_free_list`
    /// (page_alloc.c:880-886 = the internal del + the NR_FREE_PAGES
    /// unaccount) — the removal leg the rmqueue paths use (the
    /// rmqueue_smallest body `list_entry + del_page_from_free_list`
    /// lands whole with the alloc-consumer unit; this is the real
    /// C operation, exposed for the free/re-free sequences).
    pub fn del_page_from_free_list_accounted(
        &mut self,
        pfn: u64,
        zone: usize,
        order: usize,
        mt: u8,
    ) -> Result<(), BuddyObjError> {
        self.del_page_from_free_list(pfn, zone, order, mt)?;
        self.account_freepages(zone, -(1i64 << order), mt);
        Ok(())
    }

    /// Walk a free list in LIST ORDER (head-first), visiting each
    /// block's pfn — the STRICT integrity walk (every non-head
    /// address must resolve to an arena page; LIVE corruption +
    /// cycle guards).
    pub fn walk_free_list(
        &self,
        zone: usize,
        order: usize,
        mt: usize,
        mut visit: impl FnMut(u64) -> Result<(), BuddyObjError>,
    ) -> Result<(), BuddyObjError> {
        let head = Slot::Head(zone, order, mt as u8);
        let head_addr = self.slot_key(head);
        let mut addr = self.read_next(head);
        // The cycle guard: the area's nr_free bounds the list length
        // (the LIVE counter — a corrupt cycle would trip it).
        let mut budget = self.zones[zone].free_area[order].nr_free + 1;
        while addr != head_addr {
            budget -= 1;
            if budget == 0 {
                return Err(BuddyObjError::CorruptList { addr });
            }
            let pfn = match self.memmap.pfn_of_list_key(addr) {
                Some(p) => p,
                None => return Err(BuddyObjError::CorruptList { addr }),
            };
            visit(pfn)?;
            addr = match self.memmap.page(pfn) {
                Some(p) => p.next,
                None => return Err(BuddyObjError::CorruptList { addr }),
            };
        }
        Ok(())
    }

    /// The per-(zone, order, mt) list length (the walk — INDEPENDENT
    /// of the area counters).
    pub fn free_list_len(&self, zone: usize, order: usize, mt: usize) -> usize {
        let mut n = 0usize;
        self.walk_free_list(zone, order, mt, |_| {
            n += 1;
            Ok(())
        })
        .expect("free list walk");
        n
    }

    // ------------------------------------------------------------------
    // The zone/pfn helpers.
    // ------------------------------------------------------------------

    /// `page_zone(page)` — the REAL page-state read (flags zonenum).
    pub fn page_zone(&self, pfn: u64) -> Result<usize, BuddyObjError> {
        let z = self
            .memmap
            .page(pfn)
            .ok_or(BuddyObjError::PfnOutOfRange { pfn })?
            .zonenum();
        if z >= MAX_NR_ZONES as u64 {
            return Err(BuddyObjError::PfnOutOfRange { pfn });
        }
        Ok(z as usize)
    }

    fn page(&self, pfn: u64) -> Result<&PageObj, BuddyObjError> {
        self.memmap
            .page(pfn)
            .ok_or(BuddyObjError::PfnOutOfRange { pfn })
    }

    // ------------------------------------------------------------------
    // The buddy core.
    // ------------------------------------------------------------------

    /// `__free_one_page` (page_alloc.c:953-1041).
    fn free_one_page_core(
        &mut self,
        mut pfn: u64,
        zone: usize,
        mut order: u32,
        mt: u8,
        fpi: u32,
    ) -> Result<(), BuddyObjError> {
        if !self.zones[zone].initialized {
            return Err(BuddyObjError::ZoneUninitialized { zone });
        }
        if order > MAX_PAGE_ORDER {
            return Err(BuddyObjError::OrderRange { order });
        }
        if pfn & ((1u64 << order) - 1) != 0 {
            return Err(BuddyObjError::MisalignedFree { pfn, order });
        }
        {
            let z = &self.zones[zone];
            if pfn < z.zone_start_pfn || pfn >= z.zone_start_pfn + z.spanned_pages {
                return Err(BuddyObjError::BadRange { pfn, zone });
            }
        }

        self.account_freepages(zone, 1i64 << order, mt);

        // The loop's last-computed buddy (C init 0 — :959).
        let mut buddy_pfn = 0u64;
        while order < MAX_PAGE_ORDER {
            let mut buddy_mt = mt;
            // compaction_capture: capc NULL at boot → false.

            buddy_pfn = pfn ^ (1u64 << order); // __find_buddy_pfn
            // find_buddy_page_pfn + page_is_buddy — the arena bound is
            // the validity argument's LIVE carrier.
            let buddy = self
                .memmap
                .page(buddy_pfn)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn: buddy_pfn })?;
            if !buddy.is_buddy() {
                break; // page_is_guard false (DEBUG_PAGEALLOC unset)
            }
            if buddy.buddy_order() != order as u64 {
                break;
            }
            if self.page(pfn)?.zone_id() != buddy.zone_id() {
                break;
            }
            if order >= PAGEBLOCK_ORDER {
                buddy_mt = self.get_pfnblock_migratetype(buddy_pfn);
                if mt != buddy_mt
                    && !(migratetype_is_mergeable(mt) && migratetype_is_mergeable(buddy_mt))
                {
                    break;
                }
            }
            // The buddy leaves its OWN list (the insertion mt). The
            // BARE __del_page_from_free_list: the NR_FREE_PAGES total
            // was accounted ONCE for the block at the loop top
            // (page_alloc.c:975) and merges do not change the page
            // total — only the list membership (the accounted
            // del_page_from_free_list is the rmqueue path's entry).
            self.del_page_from_free_list(buddy_pfn, zone, order as usize, buddy_mt)?;
            if buddy_mt != mt {
                self.change_pageblock_range(buddy_pfn, order, mt)?;
            }
            let combined = buddy_pfn & pfn;
            pfn = combined;
            order += 1;
        }

        // done_merging (:1026).
        let page = self
            .memmap
            .page_mut(pfn)
            .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
        page.set_buddy_order(order as u64)?;

        let mut to_tail = fpi & FPI_TO_TAIL != 0;
        if !to_tail {
            // is_shuffle_order: SHUFFLE_PAGE_ALLOCATOR unset → false.
            to_tail = self.buddy_merge_likely(pfn, buddy_pfn, order)?;
        }
        self.add_to_free_list(pfn, zone, order as usize, mt, to_tail)?;
        // page_reporting_notify_free: PAGE_REPORTING unset → no-op.
        Ok(())
    }

    /// `buddy_merge_likely` (page_alloc.c:903-916) — given the loop's
    /// final (pfn, buddy_pfn, order): the parent block's order+1 buddy
    /// must be a matching buddy (PageBuddy + same order + same zone
    /// id).
    fn buddy_merge_likely(
        &self,
        pfn: u64,
        buddy_pfn: u64,
        order: u32,
    ) -> Result<bool, BuddyObjError> {
        if order >= MAX_PAGE_ORDER - 1 {
            return Ok(false);
        }
        let higher_pfn = buddy_pfn & pfn;
        let higher_buddy_pfn = higher_pfn ^ (1u64 << (order + 1));
        let higher = self.page(higher_pfn)?;
        let hb = match self.memmap.page(higher_buddy_pfn) {
            Some(p) => p,
            // The C never bounds-checks (the validity argument); the
            // arena miss means "no buddy here" — the loop just failed
            // for the same reason and broke, so this case implies a
            // buddy of the parent block ABOVE the loop's reach:
            // unreachable at boot. Treat as no-buddy (the C's NULL).
            None => return Ok(false),
        };
        if !hb.is_buddy() || hb.buddy_order() != (order + 1) as u64 {
            return Ok(false);
        }
        if higher.zone_id() != hb.zone_id() {
            return Ok(false);
        }
        Ok(true)
    }

    /// `free_one_page` (page_alloc.c:1569-1605) — the lock leg elided
    /// (single-thread), the llist drain LIVE-checked empty, the
    /// FPI_NOLOCK/FPI_PREPARED legs fail loud.
    fn free_one_page(
        &mut self,
        zone: usize,
        pfn: u64,
        order: u32,
        fpi: u32,
    ) -> Result<(), BuddyObjError> {
        if fpi & (FPI_NOLOCK | FPI_PREPARED) != 0 {
            return Err(BuddyObjError::FpiLeg(fpi));
        }
        if self.trylock_free_pages.iter().any(|h| *h != 0) {
            return Err(BuddyObjError::LlistDrain);
        }
        self.split_large_buddy(zone, pfn, order, fpi)
    }

    /// `split_large_buddy` (page_alloc.c:1537-1558).
    fn split_large_buddy(
        &mut self,
        zone: usize,
        mut pfn: u64,
        mut order: u32,
        fpi: u32,
    ) -> Result<(), BuddyObjError> {
        let end = pfn + (1u64 << order);
        if order > PAGEBLOCK_ORDER {
            order = PAGEBLOCK_ORDER;
        }
        loop {
            let mt = self.get_pfnblock_migratetype(pfn);
            self.free_one_page_core(pfn, zone, order, mt, fpi)?;
            pfn += 1u64 << order;
            if pfn == end {
                break;
            }
        }
        Ok(())
    }

    /// `__free_pages_prepare` (page_alloc.c:1331-1476) — the LIVE
    /// effect subset (the module citations); always true (the
    /// HWPoison early-exit is dead — MEMORY_FAILURE unset).
    fn free_pages_prepare(&mut self, pfn: u64, order: u32) -> Result<bool, BuddyObjError> {
        let nr = 1u64 << order;
        // `compound = PageCompound(page)` (the :1381 VM_BUG_ON's
        // subject — debug-only, dead) — the head's PG_head mark
        // (page-flags.h PG_head; set by the __GFP_COMP prep).
        let compound = order > 0
            && self
                .memmap
                .page(pfn)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn })?
                .flags
                & PG_HEAD
                != 0;
        if order > 0 {
            for i in 1..nr {
                let p = self
                    .memmap
                    .page_mut(pfn + i)
                    .ok_or(BuddyObjError::PfnOutOfRange { pfn: pfn + i })?;
                if compound {
                    // `free_tail_page_prepare` (page_alloc.c:
                    // 1106-1196): the CONFIG_DEBUG_VM checks are dead
                    // (is_check_pages_enabled false); the UNCONDITIONAL
                    // `out:` leg — `page->mapping = NULL;
                    // clear_compound_head(page)` (page-flags.h:283-286,
                    // WRITE_ONCE(compound_info, 0)). Without it a stale
                    // tail mask could mis-resolve a later block
                    // (B4a, docs/design/backing-owned-pages.md §7).
                    p.mapping = 0;
                    p.next = 0;
                }
                p.flags &= !PAGE_FLAGS_CHECK_AT_PREP;
            }
        }
        let head = self
            .memmap
            .page_mut(pfn)
            .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
        // folio_test_anon false (no anon pages at boot); the
        // page_has_type reset (:1418-1421):
        if head.page_type != PAGE_TYPE_NONE {
            head.page_type = PAGE_TYPE_NONE;
        }
        // page_cpupid_reset_last: LAST_CPUPID width 0 → dead.
        head.prep_free_flags();
        Ok(true)
    }

    /// `__free_pages_ok` (page_alloc.c:1607-1616). The runtime-era
    /// free entry (FPI flags as given; the boot path reaches it via
    /// [`Self::free_pages_core`]).
    pub fn free_pages_ok(&mut self, pfn: u64, order: u32, fpi: u32) -> Result<(), BuddyObjError> {
        let zone = self.page_zone(pfn)?;
        if self.free_pages_prepare(pfn, order)? {
            self.free_one_page(zone, pfn, order, fpi)?;
        }
        Ok(())
    }

    /// `__free_pages_core` (page_alloc.c:1617-1665 — the MEMINIT_EARLY
    /// leg).
    pub fn free_pages_core(&mut self, pfn: u64, order: u32) -> Result<(), BuddyObjError> {
        let nr = 1u64 << order;
        for i in 0..nr {
            let p = self
                .memmap
                .page_mut(pfn + i)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn: pfn + i })?;
            p.clear_reserved();
            p.set_ref_count(0);
        }
        let zone = self.page_zone(pfn)?;
        // atomic_long_add(nr_pages, &page_zone(page)->managed_pages)
        // (:1648).
        self.zones[zone].managed_pages += nr as i64;
        // page_contains_unaccepted: UNACCEPTED_MEMORY unset → false.
        self.free_pages_ok(pfn, order, FPI_TO_TAIL)
    }

    // ------------------------------------------------------------------
    // The memmap init walk + the reserved marking (mm_init.c /
    // memblock.c — the module citations).
    // ------------------------------------------------------------------

    /// The model `pfn_valid` (x86-64): the SPARSEMEM section table's
    /// `section_present` (SECTION_MARKED_PRESENT — set by
    /// `memory_present` over the memblock memory list, sparse.c:
    /// 175-196) ∧ `pfn < max_pfn` (the x86 bound). The same
    /// partition the F.3b region-overlap witness computed — the
    /// table IS that marking now. PUB for the payload state gates —
    /// the walk products (initialized / reserved / zero page
    /// classes) are checked against exactly this validity partition.
    pub fn pfn_valid(&self, pfn: u64, max_pfn: u64) -> bool {
        pfn < max_pfn && self.memmap.table.section_present_pfn(pfn)
    }

    /// `memmap_init` (mm_init.c:940-963) + `memmap_init_zone_range`
    /// (:915-938) + `memmap_init_range` (:847-913) + the hole
    /// `init_unavailable_range` (:568-583). Every written pfn is in a
    /// PRESENT section (region ∩ zone, or valid holes) — the section
    /// table backs exactly those (F.3c).
    pub fn memmap_init(&mut self, memory: &RegionList, max_pfn: u64) -> Result<(), BuddyObjError> {
        let mut hole_pfn = 0u64;
        for r in memory.iter() {
            let rs = pfn_up(r.base);
            let re = pfn_down(r.base.wrapping_add(r.size));
            if rs >= re {
                continue; // __next_mem_pfn_range skip
            }
            for j in 0..MAX_NR_ZONES {
                if j == ZONE_MOVABLE {
                    continue; // empty pre-userconfig (the movable_zone
                    // leg; the payload boot slice: ZONE_MOVABLE is
                    // never populated — spans 0 — the guard is the
                    // populated_zone skip below, kept for clarity)
                }
                if self.zones[j].present_pages == 0 {
                    continue; // populated_zone
                }
                let zstart = self.zones[j].zone_start_pfn;
                let zend = zstart + self.zones[j].spanned_pages;
                let lo = rs.max(zstart);
                let hi = re.min(zend);
                if lo >= hi {
                    continue; // the clamp's empty leg
                }
                self.memmap_init_range(lo, hi, j)?;
                if hole_pfn < lo {
                    self.init_unavailable_range(hole_pfn, lo, j, max_pfn)?;
                }
                hole_pfn = hi;
            }
        }
        Ok(())
    }

    fn memmap_init_range(
        &mut self,
        start: u64,
        end: u64,
        zone: usize,
    ) -> Result<(), BuddyObjError> {
        if end - 1 > self.highest_memmap_pfn {
            self.highest_memmap_pfn = end - 1;
        }
        let mut pfn = start;
        while pfn < end {
            let self_key = self.memmap.list_key_of(pfn);
            let page = self
                .memmap
                .page_mut(pfn)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
            // defer_init: DEFERRED_STRUCT_PAGE_INIT unset → the
            // MEMINIT_EARLY loop never breaks (:923-929).
            page.init_single_page(pfn, zone as u64, self.node_id, self_key);
            if pfn.is_multiple_of(PAGEBLOCK_NR_PAGES) {
                // init_pageblock_migratetype(page, MIGRATE_MOVABLE,
                // false) (page_alloc.c:548-572) — the mobility flag 0
                // pre-build_all_zonelists keeps MOVABLE.
                self.set_pageblock_mt(pfn, MIGRATE_MOVABLE)?;
            }
            pfn += 1;
        }
        Ok(())
    }

    fn init_unavailable_range(
        &mut self,
        spfn: u64,
        epfn: u64,
        zone: usize,
        max_pfn: u64,
    ) -> Result<(), BuddyObjError> {
        let mut pfn = spfn;
        while pfn < epfn {
            if self.pfn_valid(pfn, max_pfn) {
                let self_key = self.memmap.list_key_of(pfn);
                let page = self
                    .memmap
                    .page_mut(pfn)
                    .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
                page.init_single_page(pfn, zone as u64, self.node_id, self_key);
                page.set_reserved();
            }
            pfn += 1;
        }
        Ok(())
    }

    /// `memmap_init_reserved_pages` (memblock.c:2424-2459) — the
    /// reserved-region valid-pfn `__SetPageReserved` walk.
    pub fn memmap_init_reserved_pages(
        &mut self,
        reserved: &RegionList,
        max_pfn: u64,
    ) -> Result<(), BuddyObjError> {
        for r in reserved.iter() {
            let spfn = pfn_down(r.base);
            let epfn = pfn_up(r.base.wrapping_add(r.size));
            let mut pfn = spfn;
            while pfn < epfn {
                if self.pfn_valid(pfn, max_pfn) {
                    let page = self
                        .memmap
                        .page_mut(pfn)
                        .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
                    page.set_reserved();
                }
                pfn += 1;
            }
        }
        Ok(())
    }

    /// `memblock_free_all` (memblock.c:2494-2503 — the module
    /// citations). RETURNS the freed count and stores it in
    /// `last_freed`.
    pub fn memblock_free_all(
        &mut self,
        memory: &RegionList,
        reserved: &RegionList,
        max_low_pfn: u64,
    ) -> Result<u64, BuddyObjError> {
        // free_unused_memmap: SPARSEMEM_VMEMMAP → early return
        // (mm_init.c:2283-2286) — the per-section blocks ARE the
        // VMEMMAP memmap (crate::store + crate::sparse).
        // reset_all_zones_managed_pages: the fresh-model equivalent.
        // memblock_clear_kho_scratch_only: no KHO scratch (the flat-
        // flag model — recorded).
        let mut count = 0u64;
        for (start, end) in FreeRangeWalk::new(memory, reserved) {
            count += self.free_memory_core(start, end, max_low_pfn)?;
        }
        self.totalram_pages += count;
        self.last_freed = count;
        Ok(count)
    }

    /// `__free_memory_core` (memblock.c:2351-2370).
    fn free_memory_core(
        &mut self,
        start: u64,
        end: u64,
        max_low_pfn: u64,
    ) -> Result<u64, BuddyObjError> {
        let start_pfn = pfn_up(start);
        let mut end_pfn = pfn_down(end);
        if end_pfn > max_low_pfn {
            end_pfn = max_low_pfn; // HIGHMEM unset — the LIVE clamp
        }
        if start_pfn >= end_pfn {
            return Ok(0);
        }
        self.free_pages_memory(start_pfn, end_pfn)?;
        Ok(end_pfn - start_pfn)
    }

    /// `__free_pages_memory` (memblock.c:2329-2349).
    fn free_pages_memory(&mut self, mut start: u64, end: u64) -> Result<(), BuddyObjError> {
        while start < end {
            let mut order = if start == 0 {
                MAX_PAGE_ORDER
            } else {
                MAX_PAGE_ORDER.min(start.trailing_zeros())
            };
            while start + (1u64 << order) > end {
                order -= 1;
            }
            self.free_pages_core(start, order)?;
            start += 1u64 << order;
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // The counters (the Memory:-line carriers — F.3d consumes).
    // ------------------------------------------------------------------

    /// `free_reserved_pages` (page_alloc.c:6543-6560) — the boot-
    /// reserved page release: per-page `set_page_count(0)` +
    /// `ClearPageReserved` (the `VM_WARN_ON_ONCE(!PageReserved)`
    /// precondition materialized as a fail-loud error, and the
    /// VM_WARN geometry legs) + the `adjust_managed_page_count`
    /// fold (zone `managed_pages` + `totalram_pages` — page_zone of
    /// the BASE page, the C fold site :6556). THE FREE-LIST INSERTION
    /// (`__free_frozen_pages(page, order, FPI_NONE)`) belongs to the
    /// runtime owner in the D21 split — the payload follows with the
    /// alloc model's `free_page` (the recorded F.1 division; the
    /// PGTY_buddy field of a RUNTIME-listed page lives in that world,
    /// the object lists are the boot-free era's).
    /// `setup_per_zone_lowmem_reserve()` (the third
    /// `adjust_managed_page_count` fold) recomputes the lowmem
    /// reserves — deferred with its first payload consumer (no
    /// reader at this boot time; tracked).
    pub fn free_reserved_pages(&mut self, pfn: u64, order: u32) -> Result<(), BuddyObjError> {
        if order > MAX_PAGE_ORDER {
            return Err(BuddyObjError::OrderRange { order });
        }
        let nr = 1u64 << order;
        if pfn & (nr - 1) != 0 {
            return Err(BuddyObjError::MisalignedFree { pfn, order });
        }
        // page_zone(base) — the zonenum off the REAL flags (the
        // memmap_init attribution, re-pinned by the STATE GATE).
        let zone = self.page(pfn)?.zonenum() as usize;
        // Fail-loud ATOMICITY (deviation-vs-C leg note: C's
        // VM_WARN_ON_ONCE is non-fatal and the loop continues; the
        // model HALTS on the violation, so the legs are validated
        // fully before ANY mutation — the halted boot never sees a
        // partially released extent).
        for i in 0..nr {
            let page = self
                .memmap
                .page(pfn + i)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn: pfn + i })?;
            if !page.is_reserved() {
                return Err(BuddyObjError::Page(ObjError::NotReserved { pfn: pfn + i }));
            }
        }
        for i in 0..nr {
            // SAFETY-free: `page_mut` is the checked accessor (the
            // &mut grant is the sole-accessor proof).
            let page = self
                .memmap
                .page_mut(pfn + i)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn: pfn + i })?;
            page.set_ref_count(0);
            page.clear_reserved();
        }
        self.zones[zone].managed_pages += nr as i64;
        self.totalram_pages += nr;
        // :6556 — `__free_frozen_pages(page, order, FPI_NONE)` (the
        // F.4d runtime-owner leg: the real buddy free of the freshly
        // unreserved pages — the pcp commit/drain at order <= 3, the
        // __free_pages_ok direct path above).
        self.free_frozen_pages(pfn, order)
    }

    /// Buddy-membership read over the REAL intrusive walks (the
    /// PageBuddy analogue): `Ok(true)` when `pfn` is covered by any
    /// free block — direct head or coalesced interior. The F.1
    /// initrd-release functional gate asserts EVERY freed page
    /// becomes discoverable here (AGENTS.md 2026-12-19: functional
    /// verification inspects actual state, not just emitted bytes).
    pub fn pfn_in_buddy(&self, pfn: u64) -> Result<bool, BuddyObjError> {
        for z in 0..MAX_NR_ZONES {
            for o in 0..NR_PAGE_ORDERS {
                for mt in 0..MIGRATE_TYPES {
                    let mut found = false;
                    let nr = 1u64 << o;
                    self.walk_free_list(z, o, mt, |head| {
                        if head <= pfn && pfn - head < nr {
                            found = true;
                        }
                        Ok(())
                    })?;
                    if found {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// `nr_free_pages()` (mm_inline.h — the global NR_FREE_PAGES
    /// fold over the zone vmstats).
    pub fn nr_free_pages(&self) -> u64 {
        self.zones.iter().map(|z| z.nr_free_pages as u64).sum()
    }

    /// `totalram_pages()` (the mm.h fold).
    pub fn totalram_pages(&self) -> u64 {
        self.totalram_pages
    }

    /// The listed-pages total across all free lists (the conservation
    /// carrier — INDEPENDENT of the counters: every list entry
    /// contributes 1 << order by the walk).
    pub fn listed_page_total(&self) -> Result<u64, BuddyObjError> {
        let mut total = 0u64;
        for z in 0..MAX_NR_ZONES {
            for o in 0..NR_PAGE_ORDERS {
                for mt in 0..MIGRATE_TYPES {
                    let mut n = 0u64;
                    self.walk_free_list(z, o, mt, |_| {
                        n += 1;
                        Ok(())
                    })?;
                    total += n << o;
                }
            }
        }
        Ok(total)
    }
}

// ===========================================================================
// F.4b: the runtime free chain (the `__free_pages`/`free_the_page` pcp
// era) — the OBJECT counterpart of the count model's `alloc.rs::free_page`
// chain (the M-B.12b/M-B.12c transcription, same C citations). The state
// transitions are the REAL ones: `__free_pages_prepare` is the arena
// page's real flags/page_type reset (the `lru_marked` caller-knowledge
// parameter of the count model is UNNECESSARY — the real PG_lru flag is
// cleared by the real CHECK_AT_PREP mask exactly as C does), and the
// merge legs are the object model's own `__free_one_page` machinery
// (boot and runtime share it in C — they share it here).
// ===========================================================================

impl<'a> BuddyObjModel<'a> {
    /// `order_to_pindex` (page_alloc.c:655-665) — the THP branch
    /// (:657-662) dead (TRANSPARENT_HUGEPAGE unset):
    /// `MIGRATE_PCPTYPES * order + migratetype` (the count model's
    /// verified pure function, re-cited for the independent impl).
    fn obj_order_to_pindex(mt: u8, order: u32) -> usize {
        (MIGRATE_PCPTYPES as usize) * (order as usize) + (mt as usize)
    }

    /// `pindex_to_order` (page_alloc.c:667-677) — the inverse (the THP
    /// branch :671-674 dead).
    fn obj_pindex_to_order(pindex: usize) -> usize {
        pindex / (MIGRATE_PCPTYPES as usize)
    }

    /// `__free_frozen_pages` (page_alloc.c:2975-3020) — the frozen
    /// free entry (the caller pre-sets the refcount; the live
    /// consumer is `free_reserved_pages` :6556). The FPI_NOLOCK
    /// llist leg is dead (single-threaded boot), pcp_spin_trylock
    /// always succeeds (no lock in the model).
    pub fn free_frozen_pages(&mut self, pfn: u64, order: u32) -> Result<(), BuddyObjError> {
        let zone = self.page_zone(pfn)?;
        if !self.pcp_allowed_order(order) {
            // :2984-2987 — __free_pages_ok (the prepare is INSIDE —
            // the single-prepare invariant across both branches).
            return self.free_pages_ok(pfn, order, FPI_NONE);
        }
        // :3036 — the prepare (a false return SKIPS the free in C;
        // the object's free_pages_prepare fail-louds on the invariant
        // violations instead — the recorded collider convention).
        self.free_pages_prepare(pfn, order)?;
        let mut mt = self.get_pfnblock_migratetype(pfn);
        if mt >= MIGRATE_PCPTYPES {
            // :3000-3010 — the isolate branch DEAD (MEMORY_ISOLATION
            // unset); HIGHATOMIC/CMA free as MOVABLE.
            mt = MIGRATE_MOVABLE;
        }
        self.free_frozen_page_commit(zone, pfn, order, mt)
    }

    /// `free_the_page` (`__free_pages` :5610-5657 fold, the M-B.12c
    /// boot-time reductions) — the runtime free entry for one
    /// single-dropped block. The object-visible single-drop guard: a
    /// PageBuddy page hits [`BuddyObjError::FreeOnFreePage`] (the real
    /// flag replaces the count model's list-membership scan). The
    /// pcp/direct gate `pcp_allowed_order` (objalloc); the prepare is
    /// the REAL [`Self::free_pages_prepare`] (the object's
    /// `__free_pages_prepare` :1331-1474 alive surface — flags +
    /// page_type + private reset on the arena object).
    pub fn free_page(&mut self, pfn: u64, order: u32) -> Result<(), BuddyObjError> {
        {
            let page = self
                .memmap
                .page(pfn)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
            if page.is_buddy() {
                return Err(BuddyObjError::FreeOnFreePage { pfn });
            }
        }
        let zone = self.page_zone(pfn)?;
        if self.pcp_allowed_order(order) {
            // :2988 — the prepare BEFORE the commit (the frozen
            // ordering preserved).
            self.free_pages_prepare(pfn, order)?;
            let mut mt = self.get_pfnblock_migratetype(pfn);
            if mt >= MIGRATE_PCPTYPES {
                // The :3000-3009 clamp: the isolate→free_one_page
                // branch is DEAD (MEMORY_ISOLATION unset — the
                // is_migrate_isolate idiom above), the HIGHATOMIC/CMA
                // legs treat the block as MOVABLE.
                mt = MIGRATE_MOVABLE;
            }
            self.free_frozen_page_commit(zone, pfn, order, mt)?;
        } else {
            // The order > PAGE_ALLOC_COSTLY_ORDER direct path
            // (:2983-2986): __free_pages_ok's body WITHOUT a second
            // prepare (it runs here, :1613 — then the free_one_page
            // wrapper :1569-1605 with its recorded boot reductions,
            // the llist drain LIVE-checked inside).
            self.free_pages_prepare(pfn, order)?;
            self.free_one_page(zone, pfn, order, FPI_NONE)?;
        }
        Ok(())
    }

    /// `nr_pcp_high` (page_alloc.c:2816-2862) — the boot pageset
    /// reduction (the count model's verified body: the clamp of the
    /// all-zero triple is 0 → the early return; the watermark-boost
    /// tail dead — recorded there).
    fn obj_nr_pcp_high(&mut self) -> usize {
        let high = self.pcp.high.clamp(self.pcp.high_min, self.pcp.high_max);
        self.pcp.high = high;
        if high == 0 {
            return 0;
        }
        high
    }

    /// `nr_pcp_free` (page_alloc.c:2864-2905) — the boot branch:
    /// `high (0) < batch (1)` → 1; the free_high leg
    /// `min(count, batch << PCP_BATCH_SCALE_MAX)` (the resolution-3
    /// bound: the drain loop's count break caps the net effect — the
    /// count model's pin).
    fn obj_nr_pcp_free(&self, batch: usize, high: usize, free_high: bool) -> usize {
        if free_high {
            return self.pcp.count.min(batch << PCP_BATCH_SCALE_MAX);
        }
        if high < batch {
            return 1;
        }
        batch
    }

    /// `free_frozen_page_commit` (page_alloc.c:2871-2971) — the pcp
    /// commit (the HEAD `list_add` :2890 + `pcp->count += 1 << order`
    /// :2891), the batch/free_high state legs (:2893-2910, the state-
    /// only resolution-3 fields — observable via the P record), and
    /// the drain gate (`count < high` never true at boot — the drain
    /// runs with to_free = 1). The count model's verified
    /// transcription (alloc.rs:2190-2270); the only substitution: the
    /// drain's per-page leg calls the OBJECT
    /// [`Self::free_one_page`] (FPI_NONE — the mt read moves INSIDE
    /// the merge machinery, the same map value at the same instant).
    fn free_frozen_page_commit(
        &mut self,
        zone: usize,
        pfn: u64,
        order: u32,
        mt: u8,
    ) -> Result<(), BuddyObjError> {
        self.pcp.alloc_factor >>= 1;
        let pindex = Self::obj_order_to_pindex(mt, order);
        let n = self.pcp.lens[pindex];
        if n >= crate::alloc::PCP_LIST_CAP {
            return Err(BuddyObjError::PcpOverflow);
        }
        for i in (0..n).rev() {
            self.pcp.lists[pindex][i + 1] = self.pcp.lists[pindex][i];
        }
        self.pcp.lists[pindex][0] = pfn;
        self.pcp.lens[pindex] = n + 1;
        self.pcp.count += 1usize << order;

        let batch = self.pcp.batch;
        let mut free_high = false;
        if order != 0 && order <= crate::alloc::PAGE_ALLOC_COSTLY_ORDER {
            free_high = self.pcp.free_count >= (batch + self.pcp.high_min / 2)
                && (self.pcp.flags & PCPF_PREV_FREE_HIGH_ORDER != 0)
                && ((self.pcp.flags & PCPF_FREE_HIGH_BATCH == 0) || self.pcp.count >= batch);
            self.pcp.flags |= PCPF_PREV_FREE_HIGH_ORDER;
        } else if self.pcp.flags & PCPF_PREV_FREE_HIGH_ORDER != 0 {
            self.pcp.flags &= !PCPF_PREV_FREE_HIGH_ORDER;
        }
        if self.pcp.free_count < (batch << PCP_BATCH_SCALE_MAX) {
            self.pcp.free_count += 1usize << order;
        }

        let high = self.obj_nr_pcp_high();
        if self.pcp.count < high {
            return Ok(());
        }
        let mut to_free = self.obj_nr_pcp_free(batch, high, free_high);
        while to_free > 0 && self.pcp.count > 0 {
            let to_free_batched = to_free.min(batch);
            self.obj_free_pcppages_bulk(zone, to_free_batched as i64, pindex)?;
            to_free -= to_free_batched;
            if to_free == 0 || self.pcp.count == 0 {
                break;
            }
        }
        Ok(())
    }

    /// `free_pcppages_bulk` (page_alloc.c:1506-1560) — the round-robin
    /// drain: `count = min(pcp->count, count)`; the pindex scan wraps;
    /// the pop takes the TAIL entry (`list_last_entry` :1521); the mt
    /// read (:1524 — the object merge reads it internally, the same
    /// instant); per page `count -= nr_pages; pcp->count -=
    /// nr_pages;` then the free_one_page leg.
    fn obj_free_pcppages_bulk(
        &mut self,
        zone: usize,
        count: i64,
        pindex: usize,
    ) -> Result<(), BuddyObjError> {
        let mut count = (self.pcp.count as i64).min(count);
        let mut pindex = pindex as i64 - 1;
        while count > 0 {
            let pi;
            loop {
                pindex += 1;
                if pindex > crate::alloc::NR_PCP_LISTS as i64 - 1 {
                    pindex = 0;
                }
                let candidate = pindex as usize;
                if !self.pcp.list_empty(candidate) {
                    pi = candidate;
                    break;
                }
            }
            let order = Self::obj_pindex_to_order(pi) as u32;
            let nr_pages = 1usize << order;
            loop {
                let ln = self.pcp.lens[pi];
                debug_assert!(ln > 0, "the round-robin found a non-empty list");
                let page_pfn = self.pcp.lists[pi][ln - 1];
                self.pcp.lens[pi] = ln - 1;
                count -= nr_pages as i64;
                self.pcp.count -= nr_pages;
                self.free_one_page(zone, page_pfn, order, FPI_NONE)?;
                if count <= 0 || self.pcp.list_empty(pi) {
                    break;
                }
            }
        }
        Ok(())
    }
}
