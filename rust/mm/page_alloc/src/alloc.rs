// SPDX-License-Identifier: GPL-2.0-only
//! M-B.11c allocation core — baseline-semantics mirror (design §3.10
//! D21/D22 + the M-B.11c-a refinement).
//!
//! Frozen citations (line-verified against the frozen tree v7.3.9
//! `d88db0afbbce`, 2026-12-17):
//!
//! - [`BuddyAllocModel::rmqueue_smallest`] mirrors `__rmqueue_smallest`
//!   (page_alloc.c:1921-1944): the smallest-fit scan (order →
//!   NR_PAGE_ORDERS; `get_page_from_free_area` = the list HEAD,
//!   :886-891 list_first_entry_or_null) + `page_del_and_expand`
//!   (:1762-1771).
//! - [`BuddyAllocModel::expand`] mirrors `expand` (page_alloc.c:1734-
//!   1760): the high→low split — the upper half goes to the HEAD of
//!   `free_list[high]` (`__add_to_free_list` tail=FALSE → list_add
//!   :1754 — NOT the free path's tail); `set_buddy_order`; the loop
//!   adds the low→high-1 halves; the returned page is the LOW half.
//!
//! # The D21 representation (the layering resolution)
//!
//! The allocation core is KERNEL LOGIC → it lives in the library,
//! no_std + deny(unsafe_code) for this module (unsafe-free), with a
//! FIXED-CAPACITY block-list store
//! (the [`crate::free::BuddyFreeModel`] fixed-array precedent — NOT
//! Vec). The per-(zone, order, mt) lists are fixed arrays (LIST ORDER
//! index 0 = HEAD); overflow fails loud (the RANGE_INDEX_CAP
//! precedent). The CAPACITY is a CONST GENERIC (`BuddyAllocModel<
//! CAP>` — the M-B.11d-d D16 OPEN POINT resolution: [`ALLOC_LIST_CAP`]
//! = 1024 is the PAYLOAD configuration's capacity — the boot-matrix
//! bound; the host tests instantiate a smaller CAP (64 — the
//! M-B.11c footprint; capacity does not affect behavior below the
//! bound, and the 1.4 MB CAP-1024 model overflows the 2 MiB libtest
//! stack). The HOST bridge (tests/) populates the lists from the
//! free-path ListSink output, runs the alloc sequence; the payload
//! bridge (M-B.11d-d) instantiates `BuddyAllocModel<ALLOC_LIST_CAP>`
//! as a static and seeds it from the boot free path's ListSink events
//! (the D21 reconciliation).
//!
//! # Piece (1) scope (the M-B.11c-b decomposition)
//!
//! This module currently covers decomposition piece (1): the
//! block-list store + `get_page_from_free_area` (head) + `expand` +
//! `page_del_and_expand` + `__rmqueue_smallest`. The later pieces add:
//! (2) the fallbacks table + should_try_claim_block +
//! find_suitable_fallback + __rmqueue_steal; (3) FULL claim; (4)
//! PARTIAL claim (the prep_move page-state count); (5) the boot-time
//! reductions (get_page_from_freelist/rmqueue/rmqueue_buddy/__rmqueue
//! dispatch + the ac construction). NO stubs — each piece lands
//! complete + unit-pinned before the next.

use crate::free::{
    MAX_NR_ZONES, MAX_PAGE_ORDER, MIGRATE_MOVABLE, MIGRATE_PCPTYPES,
    MIGRATE_RECLAIMABLE, MIGRATE_TYPES, MIGRATE_UNMOVABLE, NR_PAGE_ORDERS,
    PAGEBLOCK_MAP_CAP, PAGEBLOCK_ORDER, PAGEBLOCK_NR_PAGES, ZONE_DMA,
    ZONE_DMA32, ZONE_MOVABLE, ZONE_NORMAL,
};

// ---------------------------------------------------------------------------
// Constants.
// ---------------------------------------------------------------------------

/// The PAYLOAD configuration's per-(zone, order, mt) list capacity
/// (the `BuddyAllocModel<ALLOC_LIST_CAP>` instantiation — the M-B.11d-d
/// payload bridge static; the host tests instantiate a smaller CAP —
/// 64, the M-B.11c footprint). The M-B.11d-d DECISION (the D16 OPEN
/// POINT — design §3.10 M-B.11d refinement point 4): 64 → 1024 for
/// the payload INTEGRATION path. The derivation:
///
/// - the binding constraint is the o10 list (coalescing cannot pass
///   MAX_PAGE_ORDER — the blocks never merge beyond order 10): the
///   m4096 boot free state's DMA32 o10 list ~768 entries (the
///   below-4G free range ~3 GB / 4 MiB per o10 block — the M-B.11b
///   range-index evidence); m2048 ~512; m512 ~124; m256 ~60. The
///   theoretical maximum for ANY 4 GiB geometry (single zone, single
///   contiguous range) = 4 GiB / 4 MiB = 1024 — CAP 1024 is the
///   principled bound for the planned boot-matrix scope (m4096 the
///   largest; the boot matrix IS the empirical capacity test — the
///   overflow fail-louds).
/// - the alternatives were rejected on the record: heap-backed Vec
///   (the slice payload has no heap — a later unit); the interval/
///   free-block model (the buddy LIST-ORDER semantics — the head
///   selection + the expand HEAD insertion + the pfn-ordered tail
///   appends are observable — the interval representation risks
///   semantic drift for a memory figure that is the §3.4 image-
///   specific class, reported-not-required); the arena re-representation
///   (faithful but a large transcription + re-verification effort for
///   the same class — recorded as the future option if the .bss
///   budget tightens with the real consumers).
/// - the cost: lists = MAX_NR_ZONES(4) × NR_PAGE_ORDERS(11) ×
///   MIGRATE_TYPES(4) × CAP × 8 B = 1408·CAP bytes — CAP 1024 ≈
///   1.375 MiB of .bss (the model statics are const-zero — the
///   M-B.11b precedent); the Memory: section figures move (the §3.4
///   image-specific class; the reg comparison covers the early
///   protocol block only — the Memory: line is the flag-boot opt-in;
///   the check_meminfo hard checks [1]-[4] + the replacement-side
///   available+reserved == total identity hold).
///
/// Overflow FAILS LOUD (the RANGE_INDEX_CAP precedent) — the
/// corpus-sized M-B.11c states (≪ CAP) are behavior-neutral under
/// the raise (the 17-scenario oracle DIFF-PASS re-verifies).
pub const ALLOC_LIST_CAP: usize = 1024;

/// The pageblock size in pages (PAGEBLOCK_NR_PAGES = 1 << 9 = 512) as
/// usize — the per-pageblock block-collection bound (a 512-page
/// pageblock holds at most 512 free blocks — each >= 1 page).
const PAGEBLOCK_NR: usize = PAGEBLOCK_NR_PAGES as usize;

/// ALLOC_NOFRAGMENT (page_alloc.h:44-48 — `0x100` under
/// CONFIG_ZONE_DMA32, which the reference config pins `=y`; `0x0`
/// otherwise). `__rmqueue_claim`'s min_order gate reads it
/// (:2414 — do not steal from freelists belonging to other pageblocks,
/// orders < pageblock_order). The corpus supplies `alloc_flags`; this
/// is the mask the gate tests.
pub const ALLOC_NOFRAGMENT: u32 = 0x100;

/// PAGE_ALLOC_COSTLY_ORDER (mmzone.h:63 — 3). `pcp_allowed_order`
/// (:679-688): order <= this → the pcp lists are used; the THP branch
/// (is_pmd_order) is dead (CONFIG_TRANSPARENT_HUGEPAGE unset — the
/// reference config). NR_LOWORDER_PCP_LISTS = MIGRATE_PCPTYPES *
/// (PAGE_ALLOC_COSTLY_ORDER + 1) = 3 * 4 = 12 (mmzone.h:828);
/// NR_PCP_THP = 0 (:826, THP unset) → NR_PCP_LISTS = 12 (:829).
pub const PAGE_ALLOC_COSTLY_ORDER: u32 = 3;

/// GFP_MOVABLE_MASK (page_alloc.h:307 — `__GFP_RECLAIMABLE |
/// __GFP_MOVABLE` = BIT(4) | BIT(3) = 0x18) + GFP_MOVABLE_SHIFT
/// (:308 — 3). gfp_migratetype (:310-324) decodes the migratetype from
/// the gfp mobility bits. The ___GFP_MOVABLE / ___GFP_RECLAIMABLE bit
/// positions (gfp_types.h:30-31 enum — bits 3, 4) are pinned by the
/// BUILD_BUG_ONs (page_alloc.h:313-317).
const GFP_MOVABLE_MASK: u32 = 0x18;
const GFP_MOVABLE_SHIFT: u32 = 3;

/// GFP_ZONEMASK (gfp_types.h:110 — `__GFP_DMA | __GFP_HIGHMEM |
/// __GFP_DMA32 | __GFP_MOVABLE` = BIT(0)|BIT(1)|BIT(2)|BIT(3) = 0xF).
/// gfp_zone (gfp.h:134-143) indexes the GFP_ZONE_TABLE (:106-115) by
/// `gfp & GFP_ZONEMASK`.
const GFP_ZONEMASK: u32 = 0xF;

// ---------------------------------------------------------------------------
// M-B.12b constants — the runtime free path (the pcp pageset).
// ---------------------------------------------------------------------------

/// NR_PCP_THP (mmzone.h:824-826 — 2 under CONFIG_TRANSPARENT_HUGEPAGE,
/// 0 otherwise). The reference config pins THP unset → 0.
const NR_PCP_THP: usize = 0;

/// NR_LOWORDER_PCP_LISTS (mmzone.h:828 — `MIGRATE_PCPTYPES *
/// (PAGE_ALLOC_COSTLY_ORDER + 1)` = 3 * 4 = 12).
const NR_LOWORDER_PCP_LISTS: usize =
    MIGRATE_PCPTYPES as usize * (PAGE_ALLOC_COSTLY_ORDER as usize + 1);

/// NR_PCP_LISTS (mmzone.h:829 — `NR_LOWORDER_PCP_LISTS + NR_PCP_THP`
/// = 12 + 0 = 12). The THP lists (:824-826 — the pmd-order slots) are
/// dead (THP unset).
const NR_PCP_LISTS: usize = NR_LOWORDER_PCP_LISTS + NR_PCP_THP;

/// PCPF_PREV_FREE_HIGH_ORDER (mmzone.h:843 — BIT(0)) +
/// PCPF_FREE_HIGH_BATCH (:844 — BIT(1)) — the pcp flags (u8, protected
/// by pcp->lock — single-threaded, the lock unmodeled).
///
/// PCPF_FREE_HIGH_BATCH is written ONLY by the CPU cache-info pageset
/// setup (page_alloc.c:6440-6458 — the data-cache-slice-size gate);
/// the harness's boot pageset init (oracle_main.c harness_pcp_init —
/// memset 0 + the boot high/batch) never runs it → the flag is 0
/// throughout the slice (the `!FREE_HIGH_BATCH ||` condition
/// short-circuits TRUE — recorded; the cache-info setup is out of
/// slice — no CPU-topology unit yet).
const PCPF_PREV_FREE_HIGH_ORDER: u8 = 0b1;
const PCPF_FREE_HIGH_BATCH: u8 = 0b10;

/// CONFIG_PCP_BATCH_SCALE_MAX (the reference config
/// defconfig-20261217T021654Z/.config — `=5`; mm/Kconfig:710). The
/// slice configuration pin (the shift in the free_high to_free bound +
/// the free_count threshold — :2902/:2911).
const PCP_BATCH_SCALE_MAX: usize = 5;

/// PCP_LIST_CAP — the model's per-pcp-list capacity. The structural
/// bound under the boot pageset (the D19 free-side pass-through —
/// M-B.12a §3.11 resolution 2): every commit adds EXACTLY one entry
/// and the drain-1 removes it in the SAME record (nr_pcp_free's
/// "PCP disabled or boot pageset" branch returns 1 — :3388-3390
/// region; the drain loop breaks at `pcp->count == 0`) → no list ever
/// holds more than one entry; between records ALL lists are empty.
/// CAP 1 is the tightest faithful bound — an overflow fail-loud is a
/// structural-invariant violation (the D16 fail-loud philosophy). The
/// pageset-tuning trigger (sysctl/pcp_batch_init scaling — a future
/// unit makes pageset tuning observable) recorded: the model grows
/// then (the harness's lists are real kernel lists — unbounded).
const PCP_LIST_CAP: usize = 1;

/// The boot pageset values (page_alloc.c:6080-6082 BOOT_PAGESET_HIGH
/// 0 / BOOT_PAGESET_BATCH 1 + per_cpu_pages_init :6332-6352 — the
/// harness copy precedent: oracle_main.c BOOT_PAGESET_HIGH/BATCH +
/// harness_pcp_init). The D19/D21 pass-through: high_min = high_max =
/// 0 → nr_pcp_high's clamp([0,0]) = 0 → the `!high` early return;
/// batch = 1 → nr_pcp_free's `high < batch` branch returns 1.
const BOOT_PAGESET_HIGH: usize = 0;
const BOOT_PAGESET_BATCH: usize = 1;

// ---------------------------------------------------------------------------
// Errors (fail-loud — D16/D21).
// ---------------------------------------------------------------------------

/// Fail-loud errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllocError {
    /// A list overflowed its capacity (the CAP const-generic bound —
    /// the payload configuration: ALLOC_LIST_CAP).
    ListOverflow,
    /// A removal targeted an empty list (internal — caller discipline).
    EmptyList,
    /// `del_pfn` targeted a pfn NOT in its list (the M-B.11d-d sink
    /// replay discipline — the mirror's ListLog.deleted panic
    /// analogue: "deleted not in its list").
    NotListed,
    /// The zone index is outside 0..MAX_NR_ZONES (internal — caller
    /// discipline; the baseline's zone pointer is always valid).
    ZoneOutOfRange,
    /// The page-state table (M-B.11d-b): a mark/unmark targeted a pfn
    /// covered by a free (buddy) block — the LRU-page-not-free
    /// invariant. The baseline's state machine never has a PageLRU
    /// page inside a buddy block (the lru-add path
    /// VM_BUG_ON_FOLIO(folio_test_lru) — mm/folio.c:498; the free
    /// paths take PG_lru pages only after isolation clears it).
    LruOnFreePage,
    /// The page-state table (M-B.11d-b): an unmark targeted a
    /// pageblock with a zero LRU count (the counter-only table's
    /// detectable unmarked-page case).
    LruNotMarked,
    /// The page-state table (M-B.11d-b): the pageblock LRU counter
    /// reached pageblock_nr (512 — the legitimate maximum for 512
    /// distinct pages); a further mark is a duplicate (pigeonhole) →
    /// fail-loud (the baseline's VM_BUG_ON_FOLIO(folio_test_lru)
    /// analogue — mm/folio.c:498).
    LruCounterOverflow,
    /// The runtime free entry (M-B.12b): the W record targeted a pfn
    /// covered by a free (buddy) block — the page is ALREADY free
    /// (double-free). The baseline's `put_page_testzero` (___free_pages
    /// page_alloc.c:5610-5636) reaches the free path only on the
    /// refcount 1→0 transition; an already-free page has refcount 0
    /// (the put underflows — the WARN family, never the free path).
    /// The model's W record IS the single drop (no refcount state —
    /// recorded), so the pfn-in-free-block scan ([`BuddyAllocModel::
    /// pfn_in_free_block`] — the model's PageBuddy analogue) is the
    /// fail-loud check (the corpus discipline: every W pfn comes from
    /// a prior Q allocation — never free at W time).
    FreeOnFreePage,
}

/// The fallbacks table (page_alloc.c:1953-1957): when the requested
/// migratetype's lists are depleted, the fallback order —
/// `[MIGRATE_UNMOVABLE] = { MIGRATE_RECLAIMABLE, MIGRATE_MOVABLE }`,
/// `[MIGRATE_MOVABLE] = { MIGRATE_RECLAIMABLE, MIGRATE_UNMOVABLE }`,
/// `[MIGRATE_RECLAIMABLE] = { MIGRATE_UNMOVABLE, MIGRATE_MOVABLE }`.
/// Indexed [start_mt][0..MIGRATE_PCPTYPES-1] (the PCPTYPES-1 = 2
/// fallbacks per PCP type).
const FALLBACKS: [[u8; MIGRATE_PCPTYPES as usize - 1]; MIGRATE_PCPTYPES as usize] = [
    // UNMOVABLE -> { RECLAIMABLE, MOVABLE }
    [MIGRATE_RECLAIMABLE, MIGRATE_MOVABLE],
    // MOVABLE -> { RECLAIMABLE, UNMOVABLE }
    [MIGRATE_RECLAIMABLE, MIGRATE_UNMOVABLE],
    // RECLAIMABLE -> { UNMOVABLE, MOVABLE }
    [MIGRATE_UNMOVABLE, MIGRATE_MOVABLE],
];

/// The `find_suitable_fallback` result (page_alloc.c:2292-2315; the
/// enum fallback_result — FALLBACK_FOUND/EMPTY/NOCCLAIM).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallbackResult {
    /// A fallback migratetype has a free block (the mt_out is set).
    Found,
    /// No fallback block (the order is empty OR no fallback mt is
    /// non-empty).
    Empty,
    /// claimable && !should_try_claim_block — the claim is not
    /// worthwhile for this order/mt (the steal path passes
    /// claimable=false → never NoClaim).
    NoClaim,
}

/// The `rmqueue_mode` (page_alloc.c:2481-2486) — the `__rmqueue`
/// dispatch's sticky mode (the baseline's `*mode` out-param). The
/// fallthrough order is Normal → Cma → Claim → Steal; the mode is
/// remembered across a `rmqueue_bulk` batch (the sticky state — boot:
/// the pcp pass-through calls `__rmqueue` once per page at batch=1, so
/// rmqm stays Normal). RMQUEUE_CMA is dead in the slice (CONFIG_CMA
/// unset → `__rmqueue_cma_fallback` is the NULL stub :1964-1966; the
/// corpus sets no ALLOC_CMA).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RmqueueMode {
    /// Smallest-fit over the preferred mt list first.
    Normal,
    /// CMA fallback (dead in the slice — CONFIG_CMA unset).
    Cma,
    /// Whole-block claim from a fallback migratetype.
    Claim,
    /// Single-block steal from a fallback migratetype.
    Steal,
}

/// The `alloc_context` (page_alloc.h:79-100) — the allocation request
/// context. The fields the BOOT FAST PATH consumes: `migratetype`
/// (gfp_migratetype) + `highest_zoneidx` (gfp_zone). Boot reductions
/// (recorded): `zonelist` + `preferred_zoneref` + `nodemask` are
/// BRIDGE-PROVIDED (the M-B.10 zonelist order — the get_page_from_freelist
/// walk (piece 5d-iii) consumes the ordered, highest_zoneidx-filtered
/// zone list; single node → nodemask none); `spread_dirty_pages`
/// (:96, vmstat/balance — not modeled); `reclaim_compact_order` (:100,
/// the slowpath — D20). `alloc_flags` is a SEPARATE walk parameter
/// (get_page_from_freelist's signature) — prepare_alloc_pages leaves it
/// unchanged at boot (alloc_flags_cma = 0, CONFIG_CMA unset; cpusets
/// disabled-at-boot).
#[derive(Clone, Copy, Debug)]
pub struct AllocContext {
    /// The migratetype decoded from gfp (gfp_migratetype).
    pub migratetype: u8,
    /// The highest usable zone index decoded from gfp (gfp_zone).
    pub highest_zoneidx: usize,
}

// ---------------------------------------------------------------------------
// The model.
// ---------------------------------------------------------------------------

/// The allocation model: the per-(zone, order, mt) block lists (LIST
/// ORDER — index 0 = HEAD, the `get_page_from_free_area` end) + the
/// list lengths. The block pfns; the (zone, order, mt) are the index
/// (the migratetype is the LIST index, not a per-pfn map — the
/// pageblock mt map arrives with the claim pieces (3)/(4)).
///
/// The model's per-cpu pageset state (M-B.12b — the `struct
/// per_cpu_pages` mirror, mmzone.h:846-863 — the harness copy
/// precedent: oracle_main.c harness_pcp_init). The FREE-side pcp state
/// (the D19/D21 transcription — M-B.12a §3.11 resolution 2: "the model
/// transcribes the commit/drain structure faithfully ... with the
/// pass-through reduction recorded").
///
/// # The boot pageset (the D19 free-side generalization)
///
/// high_min = high_max = BOOT_PAGESET_HIGH (0) + batch =
/// BOOT_PAGESET_BATCH (1) (page_alloc.c:6080-6082) make:
/// - `nr_pcp_high` (:2816-2862): clamp(high, 0, 0) = 0 → the `!high`
///   early return 0 (the free_high / ZONE_RECLAIM_ACTIVE / high_min==
///   high_max branches all UNREACHABLE — recorded);
/// - the commit's drain gate `pcp->count < high` (count ≥ 1 > 0 =
///   high — never true);
/// - `nr_pcp_free` (:2791-2814): the "PCP disabled or boot pageset"
///   branch (`high < batch` → return 1) — or, under free_high,
///   `min(count, batch << 5)` — but the drain loop's `pcp->count == 0`
///   break bounds the net effect to ONE page per record EITHER WAY
///   (M-B.12a resolution 3 — the free_high/PCPF state is state-only).
///
/// → every commit drains EXACTLY the just-committed page immediately:
/// the pcp lists never hold more than one entry (PCP_LIST_CAP = 1 —
/// the structural bound) and are EMPTY between records (the alloc
/// side's D19 pass-through assumption — pcp_refill_pop's "boot-fresh:
/// the pcp list is EMPTY" — stays valid across W records).
///
/// # Recorded type conventions (the frozen widths differ — unobservable)
///
/// - `count`/`high`/`high_min`/`high_max`/`batch`: the frozen `int`;
///   the model's `usize` (the slice's values are ≥ 0 — the drain's
///   NEGATIVE intermediate lives in the bulk-drain local, i64 — the
///   frozen `int count` semantics: `count -= nr_pages` can go negative
///   (:1524 — 1 - (1 << order) ≤ 0 exits the loop)).
/// - `free_count`: the frozen `short` (i16); the model's `usize` (the
///   threshold `batch << PCP_BATCH_SCALE_MAX` = 32 bounds the
///   accumulation — no overflow reachable).
/// - `expire` (the NUMA field — mmzone.h:854): UNMODELED (the slice is
///   single-node fake-NUMA — no remote pagesets exist to drain;
///   CONFIG_NUMA=y in the reference config but the boot facts pin the
///   single-node topology — the recorded boot-fact class).
/// - `lock`: single-threaded host model — unmodeled (the trylock always
///   succeeds — the pcp_spin_trylock/unlock precedent).
#[derive(Clone, Copy, Debug)]
pub struct PcpState {
    /// `count` — the number of pages on the lists (the frozen int —
    /// the model convention above). The commit adds `1 << order`; the
    /// drain subtracts `nr_pages` per drained page.
    pub count: usize,
    /// `high` — the high watermark (the emptying threshold; nr_pcp_high
    /// writes it back — the clamp).
    pub high: usize,
    /// `high_min` (the boot pageset: 0).
    pub high_min: usize,
    /// `high_max` (the boot pageset: 0).
    pub high_max: usize,
    /// `batch` — the chunk size (the boot pageset: 1).
    pub batch: usize,
    /// `flags` — the PCPF_* bits (u8 — mmzone.h:851).
    pub flags: u8,
    /// `alloc_factor` — the batch scaling factor (u8 — mmzone.h:852);
    /// `>>= 1` per free (:2887). The NET effect unobservable in the
    /// slice: nr_pcp_alloc's `high < base_batch` early return
    /// (:3314-3315 — the boot pageset) fires before the alloc_factor
    /// read (:3320-3323) — recorded (the D19 alloc-side pass-through
    /// unaffected). The field EVOLUTION observable via the M-B.12c P
    /// record (dumps alloc_factor — the structural fidelity).
    pub alloc_factor: u8,
    /// `free_count` — the consecutive free count (the frozen short —
    /// the model convention above); accumulates `1 << order` per free
    /// while below `batch << PCP_BATCH_SCALE_MAX` (:2909-2910); feeds
    /// the free_high condition (:2901-2904) — the NET effect state-
    /// only (resolution 3: the drain bounds make it identical). The
    /// EVOLUTION observable via the M-B.12c P record: the two-writer
    /// census — the free-side commit += (:2909-2910) + the alloc-side
    /// `>>= 1` (rmqueue_pcplist :3418 — MODELED in the M-B.12c update;
    /// the earlier "not modeled" reduction lifted).
    pub free_count: usize,
    /// `lists[pindex]` — the per-pcp-list block-head pfns (the pcp_list
    /// linkage — HEAD insert at the commit's list_add :2890; TAIL take
    /// at the drain's list_last_entry :1521). PCP_LIST_CAP = 1 (the
    /// structural bound — above).
    pub lists: [[u64; PCP_LIST_CAP]; NR_PCP_LISTS],
    /// The per-list lengths (the model representation — the kernel's
    /// list_head emptiness test analogue).
    pub lens: [usize; NR_PCP_LISTS],
}

impl PcpState {
    /// The boot pageset const-zero-init (the harness_pcp_init copy —
    /// memset 0 + INIT_LIST_HEAD per list + the boot high/batch).
    pub const fn new() -> Self {
        PcpState {
            count: 0,
            high: 0,
            high_min: BOOT_PAGESET_HIGH,
            high_max: BOOT_PAGESET_HIGH,
            batch: BOOT_PAGESET_BATCH,
            flags: 0,
            alloc_factor: 0,
            free_count: 0,
            lists: [[0u64; PCP_LIST_CAP]; NR_PCP_LISTS],
            lens: [0usize; NR_PCP_LISTS],
        }
    }

    /// The ALL-ZERO pcp (no boot pageset) — the `.bss`-foldable state
    /// (the M-B.12e compaction: a `static` whose const initializer is
    /// all-zero lands in `.bss` (NOLOAD, zeroed by the entry code's
    /// explicit clear — head_32.S:80-88 precedent), NOT `.data`. The
    /// boot pageset (batch=1) is then applied at RUNTIME via
    /// [`BuddyAllocModel::init_boot_pageset`] — faithful to the
    /// baseline, where the pageset is runtime state (per_cpu_pages_init
    /// :6332-6352), not a compile-time constant). `new()` differs ONLY
    /// in the pageset fields (high_min/high_max = BOOT_PAGESET_HIGH = 0,
    /// batch = BOOT_PAGESET_BATCH = 1); this reuses `new()`'s array
    /// init and zeroes the pageset (robust regardless of new()'s
    /// values).
    pub const fn new_zero() -> Self {
        let mut p = Self::new();
        p.high_min = 0;
        p.high_max = 0;
        p.batch = 0;
        p
    }

    /// `list_empty` (the pcp list at `pindex`).
    pub fn list_empty(&self, pindex: usize) -> bool {
        self.lens[pindex] == 0
    }
}

impl Default for PcpState {
    fn default() -> Self {
        Self::new()
    }
}

/// `CAP` — the per-list capacity (const generic — the M-B.11d-d D16
/// OPEN POINT resolution: the payload instantiates
/// `BuddyAllocModel<ALLOC_LIST_CAP>` (1024 — the boot-matrix bound);
/// the host tests instantiate 64 (the M-B.11c footprint — the 1.4 MB
/// CAP-1024 model overflows the 2 MiB libtest stack; capacity does
/// not affect behavior below the bound)).
pub struct BuddyAllocModel<const CAP: usize> {
    /// lists[zone][order][mt] — the block pfns, LIST ORDER (head first).
    lists: [[[[u64; CAP]; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
    /// lens[zone][order][mt] — the list length.
    lens: [[[usize; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
    /// `page_group_by_mobility_disabled` (the build_all_zonelists
    /// gate product — page_alloc.c:6196-6199; the free-path model's
    /// BuddyFreeResult carries it). should_try_claim_block reads it
    /// (:2273-2274); set_pageblock_migratetype's force reads it
    /// (:526-529); the bridge sets it from the free-path result.
    mobility_disabled: bool,
    /// The pageblock migratetype map (the SPARSEMEM section usemap —
    /// `__set_pfnblock_flags_mask` page_alloc.c:464-479 over the 3-bit
    /// PAGEBLOCK_MIGRATETYPE_MASK; indexed pfn >> PAGEBLOCK_ORDER).
    /// The bridge seeds it from the free-path model's map (the memmap
    /// walk product); the claim paths write it (change_pageblock_range
    /// :918-927 / set_pageblock_migratetype :524-546). `pageblock_mt_
    /// count` = the highest written index + 1 (reads beyond → the
    /// initial 0 = UNMOVABLE — the BuddyFreeModel precedent).
    pageblock_mt: [u8; PAGEBLOCK_MAP_CAP],
    pageblock_mt_count: usize,
    /// The per-pageblock LRU counter (the page-state table —
    /// M-B.11d-b; design §3.10 M-B.11d refinement point 3). Indexed
    /// `pfn >> PAGEBLOCK_ORDER` — the pageblock_mt map pattern. It
    /// counts the pages marked PageLRU within each pageblock (the
    /// [`BuddyAllocModel::mark_page_lru`] /
    /// [`BuddyAllocModel::unmark_page_lru`] API maintains it; the
    /// LRU-page-not-free invariant makes the count exact for
    /// `prep_move_freepages_block`'s num_movable — :2048-2049).
    /// `pageblock_lru_count` = the highest written index + 1 (reads
    /// beyond → 0 — the pageblock_mt_count precedent). u16: the
    /// legitimate maximum is pageblock_nr = 512 distinct pages per
    /// pageblock (the mark API fail-louds at the boundary —
    /// [`AllocError::LruCounterOverflow`]).
    pageblock_lru: [u16; PAGEBLOCK_MAP_CAP],
    pageblock_lru_count: usize,
    /// The zone pfn ranges for the zone-straddle guard
    /// (`zone_spans_pfn` mmzone.h:1227-1230 — `zone_start <= pfn <
    /// zone_end_pfn`, :1222-1225 = zone_start + spanned). The bridge
    /// sets them from the boot-verified geometry (the free-path
    /// `ZoneSpans` product); the all-zero default = the baseline's
    /// empty zone (spanned = 0 → zone_start_pfn = 0, mm_init.c
    /// :1303-1305 — the guard fails for EVERY pfn, fail-loud rather
    /// than silently passing).
    zone_start: [u64; MAX_NR_ZONES],
    zone_spanned: [u64; MAX_NR_ZONES],
    /// The per-cpu pageset state (M-B.12b — the free-side pcp: the
    /// commit/drain transcription; the boot pageset — see [`PcpState`]).
    /// The alloc side's D19 pass-through (pcp_refill_pop's transient
    /// buffer) stays stateless — the pcp lists are EMPTY between W
    /// records (the drain-1-per-commit bound), so the alloc side's
    /// "boot-fresh: the pcp list is EMPTY" assumption holds across the
    /// runtime era (the shared-pageset consistency — M-B.12a §3.11).
    pcp: PcpState,
}

impl<const CAP: usize> Default for BuddyAllocModel<CAP> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const CAP: usize> BuddyAllocModel<CAP> {
    /// Const zero-init (the static/Box pattern — the BuddyFreeModel
    /// precedent).
    pub const fn new() -> Self {
        BuddyAllocModel {
            lists: [[[[0u64; CAP]; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
            lens: [[[0usize; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
            mobility_disabled: false,
            pageblock_mt: [0u8; PAGEBLOCK_MAP_CAP],
            pageblock_mt_count: 0,
            pageblock_lru: [0u16; PAGEBLOCK_MAP_CAP],
            pageblock_lru_count: 0,
            zone_start: [0u64; MAX_NR_ZONES],
            zone_spanned: [0u64; MAX_NR_ZONES],
            pcp: PcpState::new(),
        }
    }

    /// The ALL-ZERO model (the `.bss`-foldable static — the M-B.12e
    /// compaction). Differs from [`new`] ONLY in the pcp pageset
    /// (`PcpState::new_zero` — batch=0 instead of the boot pageset's
    /// batch=1): a `static` initialized with this lands in `.bss`
    /// (NOLOAD, zeroed by the entry code's explicit clear), NOT
    /// `.data` — the ~1.4 MiB model stays out of the loaded image
    /// (the M-B.11d-d "const-zero fold" restored; the M-B.12d footprint
    /// finding RESOLVED). The payload's `MB11_ALLOC_MODEL` uses this +
    /// calls [`init_boot_pageset`] at prep (the pageset is runtime
    /// state — faithful to per_cpu_pages_init :6332-6352). The
    /// oracle/mirror/host tests keep `new()` (the pageset baked in —
    /// unchanged). Reuses `new()`'s array init (no duplication).
    pub const fn new_zero() -> Self {
        let mut m = Self::new();
        m.pcp = PcpState::new_zero();
        m
    }

    /// Apply the boot pageset at RUNTIME (the D19 pageset —
    /// page_alloc.c:6080-6082: high_min=high_max=BOOT_PAGESET_HIGH(0),
    /// batch=BOOT_PAGESET_BATCH(1)). The runtime equivalent of
    /// `PcpState::new()`'s pageset — for a `new_zero()` (`.bss`) model
    /// whose pcp starts all-zero. **MUST be called before ANY pcp
    /// read**: `nr_pcp_free`'s boot-pageset branch (`if (high < batch)
    /// return 1` — :2801-2802) requires batch=1 for the drain-1 bound
    /// (the M-B.12a §3.11 resolution 2 / the D19 generalization); with
    /// batch=0 the branch is FALSE (0 < 0) → the drain bounds change
    /// (min_nr_free=0 → a different net effect). The payload calls it
    /// in `mb11_buddy_free_path`'s prep (before the `mb12` exercise
    /// reads the pcp). The oracle/mirror use `new()` (the pageset
    /// baked in) — this is the payload-side runtime path only.
    pub fn init_boot_pageset(&mut self) {
        self.pcp.high_min = BOOT_PAGESET_HIGH;
        self.pcp.high_max = BOOT_PAGESET_HIGH;
        self.pcp.batch = BOOT_PAGESET_BATCH;
    }

    /// Set the `page_group_by_mobility_disabled` flag (the bridge sets
    /// it from the free-path BuddyFreeResult — page_alloc.c:6196-6199).
    pub fn set_mobility_disabled(&mut self, disabled: bool) {
        self.mobility_disabled = disabled;
    }

    // --- Piece (3a): the pageblock migratetype map (the claim paths
    // write it; the bridge seeds it from the free-path model's map).

    /// `get_pfnblock_migratetype` (page_alloc.c:441-454 — the 3-bit
    /// PAGEBLOCK_MIGRATETYPE_MASK read over the usemap model); a pfn
    /// beyond the written range reads the initial 0 (UNMOVABLE — the
    /// BuddyFreeModel precedent).
    pub fn get_pfnblock_migratetype(&self, pfn: u64) -> u8 {
        let idx = (pfn >> PAGEBLOCK_ORDER) as usize;
        if idx >= self.pageblock_mt_count {
            0
        } else {
            self.pageblock_mt[idx] & 0b111
        }
    }

    /// `set_pageblock_migratetype` (page_alloc.c:524-546) — the
    /// mobility force (mobility_disabled && mt < MIGRATE_PCPTYPES →
    /// UNMOVABLE, :526-529) + the masked write (`__set_pfnblock_flags_
    /// mask` :464-479 — the 3-bit PAGEBLOCK_MIGRATETYPE_MASK).
    pub fn set_pageblock_migratetype(
        &mut self,
        pfn: u64,
        mt: u8,
    ) -> Result<(), AllocError> {
        let mut mt = mt;
        if self.mobility_disabled && (mt as usize) < MIGRATE_PCPTYPES as usize {
            mt = MIGRATE_UNMOVABLE;
        }
        let idx = (pfn >> PAGEBLOCK_ORDER) as usize;
        if idx >= PAGEBLOCK_MAP_CAP {
            return Err(AllocError::ListOverflow);
        }
        self.pageblock_mt[idx] = mt & 0b111;
        if idx + 1 > self.pageblock_mt_count {
            self.pageblock_mt_count = idx + 1;
        }
        Ok(())
    }

    /// `change_pageblock_range` (page_alloc.c:918-927) — set
    /// `mt` over the `1 << (order - pageblock_order)` pageblocks
    /// starting at `pfn` (each via set_pageblock_migratetype — the
    /// mobility force applies per pageblock).
    pub fn change_pageblock_range(
        &mut self,
        pfn: u64,
        order: u32,
        mt: u8,
    ) -> Result<(), AllocError> {
        let nr_pageblocks = 1u64 << (order - PAGEBLOCK_ORDER);
        let mut p = pfn;
        for _ in 0..nr_pageblocks {
            self.set_pageblock_migratetype(p, mt)?;
            p += PAGEBLOCK_NR_PAGES;
        }
        Ok(())
    }

    /// Seed the pageblock mt at `pfn` (the bridge copies the free-path
    /// model's map — `BuddyFreeModel::pageblock_mt_at` — without the
    /// force, matching the memmap-walk write timing where the mobility
    /// flag is still 0). Returns the post-write mt.
    pub fn seed_pageblock_mt(&mut self, pfn: u64, mt: u8) -> Result<(), AllocError> {
        let idx = (pfn >> PAGEBLOCK_ORDER) as usize;
        if idx >= PAGEBLOCK_MAP_CAP {
            return Err(AllocError::ListOverflow);
        }
        self.pageblock_mt[idx] = mt & 0b111;
        if idx + 1 > self.pageblock_mt_count {
            self.pageblock_mt_count = idx + 1;
        }
        Ok(())
    }

    /// The list length at (zone, order, mt).
    pub fn len(&self, zone: usize, order: usize, mt: usize) -> usize {
        self.lens[zone][order][mt]
    }

    /// The list at (zone, order, mt) — LIST ORDER (head first).
    pub fn list(&self, zone: usize, order: usize, mt: usize) -> &[u64] {
        &self.lists[zone][order][mt][..self.lens[zone][order][mt]]
    }

    /// Append `pfn` to the TAIL of list (zone, order, mt) — the
    /// population path mirroring the boot free insert (`__add_to_free_
    /// list` tail=TRUE, page_alloc.c:818-819: list order =
    /// chronological). The expand/claim paths use the HEAD (below).
    pub fn push_tail(
        &mut self,
        zone: usize,
        order: usize,
        mt: usize,
        pfn: u64,
    ) -> Result<(), AllocError> {
        let n = self.lens[zone][order][mt];
        if n >= CAP {
            return Err(AllocError::ListOverflow);
        }
        self.lists[zone][order][mt][n] = pfn;
        self.lens[zone][order][mt] = n + 1;
        Ok(())
    }

    /// Remove the pfn from list (zone, order, mt) — the value search +
    /// left shift (the LIST ORDER preserved; the del_head sibling). The
    /// M-B.11d-d payload bridge's ListSink replay side: the boot free
    /// path's coalescing emits `deleted` events for the blocks the
    /// merge removes from their order lists (the frozen chain's
    /// __del_page_from_free_list side — free.rs's sink.deleted emit
    /// :854 — the __free_one_page merge loop); the bridge replays the
    /// event stream into the model's lists (the mirror's ListLog
    /// pattern — the payload-side transcription). Fail-loud when the
    /// pfn is not in its list ([`AllocError::NotListed`] — the replay
    /// discipline; the mirror's ListLog.deleted panic analogue).
    pub fn del_pfn(
        &mut self,
        zone: usize,
        order: usize,
        mt: usize,
        pfn: u64,
    ) -> Result<(), AllocError> {
        let n = self.lens[zone][order][mt];
        let mut pos = usize::MAX;
        for i in 0..n {
            if self.lists[zone][order][mt][i] == pfn {
                pos = i;
                break;
            }
        }
        if pos == usize::MAX {
            return Err(AllocError::NotListed);
        }
        for i in pos..n - 1 {
            self.lists[zone][order][mt][i] = self.lists[zone][order][mt][i + 1];
        }
        self.lens[zone][order][mt] = n - 1;
        Ok(())
    }

    /// `get_page_from_free_area` (page_alloc.c:886-891) — the list HEAD
    /// (list_first_entry_or_null); None if empty. The removal is the
    /// caller's (`page_del_and_expand` → __del_page_from_free_list).
    fn head(&self, zone: usize, order: usize, mt: usize) -> Option<u64> {
        if self.lens[zone][order][mt] == 0 {
            None
        } else {
            Some(self.lists[zone][order][mt][0])
        }
    }

    /// Remove the HEAD of list (zone, order, mt) — the
    /// `__del_page_from_free_list` (page_alloc.c:857-877 — list_del)
    /// side of the head block `page_del_and_expand` allocates. The
    /// array shift preserves the LIST ORDER of the remainder.
    fn del_head(&mut self, zone: usize, order: usize, mt: usize) -> Result<u64, AllocError> {
        let n = self.lens[zone][order][mt];
        if n == 0 {
            return Err(AllocError::EmptyList);
        }
        let pfn = self.lists[zone][order][mt][0];
        for i in 1..n {
            self.lists[zone][order][mt][i - 1] = self.lists[zone][order][mt][i];
        }
        self.lens[zone][order][mt] = n - 1;
        Ok(pfn)
    }

    /// Add `pfn` to the HEAD of list (zone, order, mt) — the
    /// `__add_to_free_list` tail=FALSE (page_alloc.c:819-821 → list_add
    /// :820) side of `expand` (the upper halves) + the claim's
    /// `__move_freepages_block`/`move_to_free_list`. The array shift
    /// preserves the LIST ORDER.
    fn add_head(
        &mut self,
        zone: usize,
        order: usize,
        mt: usize,
        pfn: u64,
    ) -> Result<(), AllocError> {
        let n = self.lens[zone][order][mt];
        if n >= CAP {
            return Err(AllocError::ListOverflow);
        }
        for i in (0..n).rev() {
            self.lists[zone][order][mt][i + 1] = self.lists[zone][order][mt][i];
        }
        self.lists[zone][order][mt][0] = pfn;
        self.lens[zone][order][mt] = n + 1;
        Ok(())
    }

    /// `expand` (page_alloc.c:1734-1760) — split the block at `page`
    /// (order `high`) down to `low`: the upper halves (orders
    /// high-1 .. low) go to the HEADS of their lists; the returned
    /// count is the pages added (nr_added). The allocated page is the
    /// LOW half (at `page`, order `low`). `set_buddy_order` is the
    /// oracle-side per-page effect (the mirror's lists carry the order
    /// implicitly — recorded).
    fn expand(
        &mut self,
        zone: usize,
        page: u64,
        low: usize,
        high: usize,
        mt: usize,
    ) -> Result<usize, AllocError> {
        let mut nr_added = 0usize;
        let mut size = 1usize << high;
        let mut h = high;
        while h > low {
            h -= 1;
            size >>= 1;
            // &page[size] = the page at pfn `page + size` (the upper
            // half), order `h`.
            self.add_head(zone, h, mt, page + size as u64)?;
            nr_added += size;
        }
        Ok(nr_added)
    }

    /// `page_del_and_expand` (page_alloc.c:1762-1771) — del the head
    /// block + expand it down to `low`; the account_freepages net
    /// (-(nr_pages - nr_added)) is vmstat (the oracle-internal
    /// NR_FREE_PAGES check — not modeled in the mirror, recorded).
    fn page_del_and_expand(
        &mut self,
        zone: usize,
        order: usize,
        current_order: usize,
        mt: usize,
    ) -> Result<u64, AllocError> {
        let page = self.del_head(zone, current_order, mt)?;
        // nr_pages = 1 << current_order; expand adds the upper halves.
        let _nr_added = self.expand(zone, page, order, current_order, mt)?;
        // account_freepages(zone, -(nr_pages - nr_added), mt) — vmstat.
        Ok(page)
    }

    /// `__rmqueue_smallest` (page_alloc.c:1921-1944) — the smallest-fit
    /// scan: from `order` up to NR_PAGE_ORDERS, the first non-empty
    /// list's HEAD block is allocated (page_del_and_expand splits it
    /// down to `order`, the upper halves to the list heads); None if
    /// no list >= order has a block.
    pub fn rmqueue_smallest(
        &mut self,
        zone: usize,
        order: u32,
        mt: u8,
    ) -> Result<Option<u64>, AllocError> {
        let order = order as usize;
        let mt = mt as usize;
        for current_order in order..NR_PAGE_ORDERS {
            if self.head(zone, current_order, mt).is_none() {
                continue;
            }
            let page = self.page_del_and_expand(zone, order, current_order, mt)?;
            return Ok(Some(page));
        }
        Ok(None)
    }

    // --- Piece (2): the fallbacks / steal branches. ---

    /// `nr_free` — the order-level block count (struct free_area.nr_free,
    /// mmzone.h:195-198 — balanced by __add_to_free_list ++ /
    /// __del_page_from_free_list --; Σ over the mt lists).
    fn nr_free(&self, zone: usize, order: usize) -> usize {
        let mut sum = 0usize;
        for mt in 0..MIGRATE_TYPES {
            sum += self.lens[zone][order][mt];
        }
        sum
    }

    /// `free_area_empty` (page_alloc.h:301-304 — list_empty for the mt).
    fn free_area_empty(&self, zone: usize, order: usize, mt: usize) -> bool {
        self.lens[zone][order][mt] == 0
    }

    /// `should_try_claim_block` (page_alloc.c:2244-2284) — the claim
    /// heuristic: order >= pageblock_order (9) OR order >=
    /// pageblock_order/2 (4) OR start_mt RECLAIMABLE/UNMOVABLE OR
    /// mobility_disabled → true (claim the whole block); else false.
    fn should_try_claim_block(&self, order: usize, start_mt: usize) -> bool {
        if order >= PAGEBLOCK_ORDER as usize {
            return true;
        }
        if order >= (PAGEBLOCK_ORDER / 2) as usize {
            return true;
        }
        if start_mt == MIGRATE_RECLAIMABLE as usize
            || start_mt == MIGRATE_UNMOVABLE as usize
        {
            return true;
        }
        if self.mobility_disabled {
            return true;
        }
        false
    }

    /// `find_suitable_fallback` (page_alloc.c:2292-2315) — the
    /// (result, fallback_mt) pair. claimable && !should_try_claim_block
    /// → NoClaim; the order empty (nr_free == 0) → Empty; else the
    /// first fallback mt (FALLBACKS[start_mt][0..PCPTYPES-1]) with a
    /// non-empty list → Found (the mt); else Empty.
    fn find_suitable_fallback(
        &self,
        zone: usize,
        order: usize,
        start_mt: usize,
        claimable: bool,
    ) -> (FallbackResult, Option<usize>) {
        debug_assert!(start_mt < MIGRATE_PCPTYPES as usize);
        if claimable && !self.should_try_claim_block(order, start_mt) {
            return (FallbackResult::NoClaim, None);
        }
        if self.nr_free(zone, order) == 0 {
            return (FallbackResult::Empty, None);
        }
        // FALLBACKS[start_mt] has exactly MIGRATE_PCPTYPES-1 entries
        // (the baseline's `for (i = 0; i < MIGRATE_PCPTYPES - 1; i++)`).
        for fallback_u8 in FALLBACKS[start_mt] {
            let fallback_mt = fallback_u8 as usize;
            if !self.free_area_empty(zone, order, fallback_mt) {
                return (FallbackResult::Found, Some(fallback_mt));
            }
        }
        (FallbackResult::Empty, None)
    }

    /// `__rmqueue_steal` (page_alloc.c:2454-2479) — steal a single
    /// block from a fallback migratetype: scan current_order = order UP
    /// (the SMALLEST fallback block); find_suitable_fallback
    /// (claimable=false → never NoClaim); Empty → continue; Found →
    /// get the fallback_mt HEAD + page_del_and_expand(order,
    /// current_order, fallback_mt) — the block leaves the fallback mt,
    /// the split halves go to the fallback_mt lists. None if no
    /// fallback block.
    pub fn rmqueue_steal(
        &mut self,
        zone: usize,
        order: u32,
        start_mt: u8,
    ) -> Result<Option<u64>, AllocError> {
        let order = order as usize;
        let start_mt = start_mt as usize;
        for current_order in order..NR_PAGE_ORDERS {
            let (result, fallback_mt) =
                self.find_suitable_fallback(zone, current_order, start_mt, false);
            if result == FallbackResult::Empty {
                continue;
            }
            // claimable=false → result is Found (never NoClaim).
            let fallback_mt =
                fallback_mt.expect("Found implies a fallback migratetype");
            let page =
                self.page_del_and_expand(zone, order, current_order, fallback_mt)?;
            return Ok(Some(page));
        }
        Ok(None)
    }

    // --- Piece (3b): the block-move machinery (the claim's partial
    // branch moves the pageblock's free blocks between mt lists).

    /// Remove `pfn` from list (zone, order, mt) — position-agnostic
    /// (the `list_del` side of `move_to_free_list` /
    /// `__del_page_from_free_list`); the array shift preserves LIST
    /// ORDER. The block was collected from the list → present (the
    /// assert is the internal-invariant fail-loud).
    fn remove_pfn(&mut self, zone: usize, order: usize, mt: usize, pfn: u64) {
        let n = self.lens[zone][order][mt];
        let mut pos = n;
        for i in 0..n {
            if self.lists[zone][order][mt][i] == pfn {
                pos = i;
                break;
            }
        }
        assert!(pos < n, "remove_pfn: {pfn:#x} not in its list");
        for i in pos..n - 1 {
            self.lists[zone][order][mt][i] = self.lists[zone][order][mt][i + 1];
        }
        self.lens[zone][order][mt] = n - 1;
    }

    /// `move_to_free_list` (page_alloc.c:833-855) — `list_move_tail`:
    /// the block leaves the old_mt list (position-agnostic list_del)
    /// and goes to the TAIL of the new_mt list (SAME order). The
    /// account_freepages net (vmstat NR_FREE_PAGES per mt) + the
    /// NR_FREE_PAGES_BLOCKS adjust are not modeled (recorded).
    fn move_to_free_list(
        &mut self,
        zone: usize,
        order: usize,
        pfn: u64,
        old_mt: usize,
        new_mt: usize,
    ) -> Result<(), AllocError> {
        self.remove_pfn(zone, order, old_mt, pfn);
        self.push_tail(zone, order, new_mt, pfn)
    }

    /// Collect the free-block HEADS in [start, end) — the baseline's
    /// `PageBuddy(pfn)` pfn-ascending walk equivalent (the block lists
    /// store the head pfns; a block head in the range ⟺ PageBuddy at
    /// the walk). `mt`: Some(m) scans list m only; None scans all mt
    /// lists (the prep_move free_pages count). Returns the (pfn, order)
    /// pairs SORTED by pfn (the walk order — the new_mt TAIL appends
    /// follow it). The buffer is PAGEBLOCK_NR (a one-pageblock range
    /// holds <= 512 blocks — each >= 1 page); the caller passes a
    /// one-pageblock range.
    fn collect_blocks_in_range(
        &self,
        zone: usize,
        start: u64,
        end: u64,
        mt: Option<usize>,
    ) -> ([(u64, usize); PAGEBLOCK_NR], usize) {
        let mut buf: [(u64, usize); PAGEBLOCK_NR] = [(0, 0); PAGEBLOCK_NR];
        let mut n = 0usize;
        for m in 0..MIGRATE_TYPES {
            if let Some(want) = mt {
                if m != want {
                    continue;
                }
            }
            for order in 0..NR_PAGE_ORDERS {
                for &pfn in self.list(zone, order, m) {
                    if pfn >= start && pfn < end {
                        // buf[n] panics if n >= PAGEBLOCK_NR — the
                        // one-pageblock bound makes that impossible
                        // (the fail-loud is the bounds check).
                        buf[n] = (pfn, order);
                        n += 1;
                    }
                }
            }
        }
        // Insertion sort by pfn (no_std — the baseline's pfn-ascending
        // walk order).
        let mut i = 1usize;
        while i < n {
            let key = buf[i];
            let mut j = i;
            while j > 0 && buf[j - 1].0 > key.0 {
                buf[j] = buf[j - 1];
                j -= 1;
            }
            buf[j] = key;
            i += 1;
        }
        (buf, n)
    }

    /// `__move_freepages_block` (page_alloc.c:1974-2005) — move ALL
    /// the free blocks of the pageblock [start_pfn, start_pfn +
    /// pageblock_nr_pages) from old_mt to new_mt (SAME order, to the
    /// TAIL — move_to_free_list list_move_tail); returns pages_moved
    /// (Σ 1 << order). The pfn-ascending walk = the collect's pfn
    /// sort. (The `move_freepages_block` WRAPPER :2057-2070 —
    /// prep_move + __move + set_pageblock_migratetype — serves
    /// reserve_highatomic, the slowpath HIGHATOMIC reserve: D20
    /// out-of-slice, not modeled.)
    pub fn move_freepages_block(
        &mut self,
        zone: usize,
        start_pfn: u64,
        old_mt: usize,
        new_mt: usize,
    ) -> Result<usize, AllocError> {
        let end_pfn = start_pfn + PAGEBLOCK_NR_PAGES;
        let (blocks, n) =
            self.collect_blocks_in_range(zone, start_pfn, end_pfn, Some(old_mt));
        let mut pages_moved = 0usize;
        for &(pfn, order) in &blocks[..n] {
            self.move_to_free_list(zone, order, pfn, old_mt, new_mt)?;
            pages_moved += 1 << order;
        }
        Ok(pages_moved)
    }

    // --- Piece (3c): the zone-straddle guard + the page-state count
    // (prep_move_freepages_block page_alloc.c:2007-2055).

    /// Set the zone pfn range (the bridge copies the boot-verified
    /// geometry — the free-path `ZoneSpans` product). `zone_spans_pfn`
    /// (mmzone.h:1227-1230) reads it.
    pub fn set_zone_range(
        &mut self,
        zone: usize,
        start: u64,
        spanned: u64,
    ) -> Result<(), AllocError> {
        if zone >= MAX_NR_ZONES {
            return Err(AllocError::ZoneOutOfRange);
        }
        self.zone_start[zone] = start;
        self.zone_spanned[zone] = spanned;
        Ok(())
    }

    /// `zone_spans_pfn` (mmzone.h:1227-1230 — `zone_start <= pfn <
    /// zone_end_pfn`; zone_end_pfn :1222-1225 = zone_start + spanned).
    fn zone_spans_pfn(&self, zone: usize, pfn: u64) -> bool {
        debug_assert!(zone < MAX_NR_ZONES);
        let end = self.zone_start[zone] + self.zone_spanned[zone];
        self.zone_start[zone] <= pfn && pfn < end
    }

    // --- M-B.11d-b: the page-state table (the per-pageblock LRU
    // counter — design §3.10 M-B.11d refinement point 3; prep_move's
    // num_movable read side is [`BuddyAllocModel::
    // prep_move_freepages_block`] below).

    /// The LRU-page-not-free invariant scan: is `pfn` covered by any
    /// free (buddy) block in ANY (zone, order, mt) list? A block head
    /// `h` of order `k` covers `[h, h + (1 << k))` — the pfn is free
    /// when it lies inside (head or interior; the subtraction form
    /// avoids the add overflow). The baseline's state machine never
    /// has a PageLRU page inside a buddy block (the lru-add path
    /// VM_BUG_ON_FOLIO(folio_test_lru) — mm/folio.c:498; the free
    /// paths take PG_lru pages only after isolation clears it), so a
    /// mark landing here — or an unmark of a page that entered the
    /// buddy while still marked — is a state inconsistency →
    /// fail-loud. O(total list entries) — corpus-scale.
    fn pfn_in_free_block(&self, pfn: u64) -> bool {
        for zone in 0..MAX_NR_ZONES {
            for order in 0..NR_PAGE_ORDERS {
                for mt in 0..MIGRATE_TYPES {
                    let n = self.lens[zone][order][mt];
                    for &head in &self.lists[zone][order][mt][..n] {
                        if head <= pfn && pfn - head < (1u64 << order) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// Public buddy-membership read over the scan above (the
    /// PageBuddy analogue): `true` when `pfn` is covered by any free
    /// block — direct head or coalesced interior. The F.1 initrd-
    /// release functional gate asserts EVERY freed page becomes
    /// discoverable here (AGENTS.md 2026-12-19: functional
    /// verification inspects actual state, not just emitted bytes).
    pub fn pfn_in_buddy(&self, pfn: u64) -> bool {
        self.pfn_in_free_block(pfn)
    }

    /// `mark_page_lru` — the consumer-driven PageLRU transition (the
    /// page-state table's write side; design §3.10 M-B.11d refinement
    /// point 3). The baseline setter: `folio_add_lru` → `lru_add` →
    /// SetPageLRU (mm/folio.c:494-517 — VM_BUG_ON_FOLIO(folio_test_lru)
    /// at :498: a duplicate add fails loud). The model's table is a
    /// per-PAGEBLOCK counter (not per-pfn — prep_move's walk counts
    /// within ONE pageblock, :2034-2051), enforcing:
    ///
    /// - the LRU-page-not-free invariant: the pfn must not be covered
    ///   by any free block ([`BuddyAllocModel::pfn_in_free_block`] —
    ///   [`AllocError::LruOnFreePage`]);
    /// - the pageblock capacity: pageblock_nr = 512 distinct pages is
    ///   the legitimate maximum (u16 holds it); a counter AT 512 plus
    ///   a further mark is a duplicate by pigeonhole →
    ///   [`AllocError::LruCounterOverflow`].
    ///
    /// A duplicate mark BELOW the pageblock maximum is not detectable
    /// counter-only (the baseline's VM_BUG_ON would fire) — corpus
    /// discipline + the oracle differential backstop (the harness's
    /// PageLRU is a per-pfn flag; an overcount diverges prep_move's
    /// num_movable → the dump mismatches).
    pub fn mark_page_lru(&mut self, pfn: u64) -> Result<(), AllocError> {
        if self.pfn_in_free_block(pfn) {
            return Err(AllocError::LruOnFreePage);
        }
        let idx = (pfn >> PAGEBLOCK_ORDER) as usize;
        if idx >= PAGEBLOCK_MAP_CAP {
            return Err(AllocError::ListOverflow);
        }
        if self.pageblock_lru[idx] >= PAGEBLOCK_NR_PAGES as u16 {
            return Err(AllocError::LruCounterOverflow);
        }
        self.pageblock_lru[idx] += 1;
        if idx + 1 > self.pageblock_lru_count {
            self.pageblock_lru_count = idx + 1;
        }
        Ok(())
    }

    /// `unmark_page_lru` — the consumer-driven PageLRU transition's
    /// clear side (the baseline clears PG_lru BEFORE the page re-
    /// enters the buddy — the isolation / free paths; the model's
    /// runtime free path is a later unit). Two fail-loud guards:
    ///
    /// - the LRU-page-not-free invariant, unmark side: the pfn must
    ///   not be covered by a free block (a page that entered the
    ///   buddy while still marked violates the clear-before-free
    ///   ordering — [`AllocError::LruOnFreePage`]);
    /// - the pageblock counter is zero (or the index beyond the
    ///   written range — such a pfn was never markable, mark
    ///   fail-louds at the capacity first) → the page was never
    ///   marked, as far as the counter can tell
    ///   ([`AllocError::LruNotMarked`]). A duplicate unmark within a
    ///   NONZERO pageblock is not detectable counter-only — corpus
    ///   discipline + the differential backstop (as mark).
    pub fn unmark_page_lru(&mut self, pfn: u64) -> Result<(), AllocError> {
        if self.pfn_in_free_block(pfn) {
            return Err(AllocError::LruOnFreePage);
        }
        let idx = (pfn >> PAGEBLOCK_ORDER) as usize;
        if idx >= PAGEBLOCK_MAP_CAP
            || idx >= self.pageblock_lru_count
            || self.pageblock_lru[idx] == 0
        {
            return Err(AllocError::LruNotMarked);
        }
        self.pageblock_lru[idx] -= 1;
        Ok(())
    }

    /// `prep_move_freepages_block` (page_alloc.c:2007-2055) — the
    /// partial-claim pre-check. Returns `None` when the zone-straddle
    /// guard fails (the pageblock crosses a zone boundary, :2021-2027 —
    /// the caller holds only this zone's lock); otherwise
    /// `Some((start_pfn, num_free, num_movable))`.
    ///
    /// `num_free` = Σ (1 << buddy_order) over the PageBuddy block heads
    /// in [start, end) — the baseline's pfn-walk `pfn += nr` skip is
    /// equivalent to collecting ALL block heads in the range (free
    /// blocks are disjoint: a head inside another block's range would
    /// overlap it — impossible). `collect_blocks_in_range(mt = None)`
    /// scans every mt list (the walk is mt-agnostic).
    ///
    /// `num_movable` = the count of pages that are neither PageBuddy
    /// nor inside a free block AND (PageLRU || page_has_movable_ops)
    /// (:2044-2049). `page_has_movable_ops` is ALWAYS FALSE in the
    /// slice (PageMovableOps && (PageOffline || PageZsmalloc) —
    /// page-flags.h:1122-1126; ZSMALLOC/MEMORY_HOTPLUG unset + the
    /// SetPageMovableOps setters are zsmalloc/balloon only — design
    /// §3.10 M-B.11d refinement point 2) → the count reduces to the
    /// PageLRU pages = the per-pageblock LRU counter (M-B.11d-b's
    /// page-state table — [`BuddyAllocModel::mark_page_lru`]). The
    /// baseline's PageBuddy skip (:2036-2041) never visits an
    /// interior page of a free block, and the LRU-page-not-free
    /// invariant (enforced at mark time) keeps every marked page
    /// outside every free block → the counter is exact. Boot-fresh
    /// (no consumer has run) → every counter is 0 → movable 0 (the
    /// M-B.11c-c corpus discipline's boot-time correctness).
    pub fn prep_move_freepages_block(
        &self,
        zone: usize,
        pfn: u64,
    ) -> Option<(u64, usize, usize)> {
        // pageblock_start_pfn (pageblock-flags.h:78 — ALIGN_DOWN) /
        // pageblock_end_pfn (:79 — ALIGN(pfn + 1) == start + 512 for
        // every pfn).
        let start = pfn & !(PAGEBLOCK_NR_PAGES - 1);
        let end = start + PAGEBLOCK_NR_PAGES;

        // The zone-straddle guard (:2021-2027) — the caller only has
        // the lock for @zone; do not touch ranges that straddle into
        // other zones.
        if !self.zone_spans_pfn(zone, start) {
            return None;
        }
        if !self.zone_spans_pfn(zone, end - 1) {
            return None;
        }

        // num_free: Σ (1 << order) over the block heads in the range
        // (all mts — the walk is mt-agnostic).
        let (blocks, n) = self.collect_blocks_in_range(zone, start, end, None);
        let mut num_free = 0usize;
        for &(_, order) in &blocks[..n] {
            num_free += 1usize << order;
        }

        // num_movable (:2048-2049): the PageLRU count for THIS
        // pageblock = the per-pageblock LRU counter (M-B.11d-b —
        // page_has_movable_ops is always false in the slice; the
        // doc above records the equivalence). `start` is
        // pageblock-aligned → start >> PAGEBLOCK_ORDER == pfn >>
        // PAGEBLOCK_ORDER; reads beyond the written range → 0 (the
        // pageblock_mt_count precedent).
        let idx = (start >> PAGEBLOCK_ORDER) as usize;
        let num_movable = if idx >= self.pageblock_lru_count {
            0
        } else {
            self.pageblock_lru[idx] as usize
        };
        Some((start, num_free, num_movable))
    }

    // --- Piece (4): the claim dispatch (try_to_claim_block
    // page_alloc.c:2324-2389 + __rmqueue_claim :2399-2448). Lands
    // WHOLE (no stub).

    /// `try_to_claim_block` (page_alloc.c:2324-2389) — the actual
    /// block-claiming behaviour. `pfn` is the block head (the
    /// `get_page_from_free_area` peek — :886-891 list_first_entry_or_null
    /// — the caller [`BuddyAllocModel::rmqueue_claim`] peeks it).
    /// Returns the claimed page's pfn, or None (the baseline's NULL)
    /// when the claim fails (PARTIAL zone straddle / threshold not
    /// met).
    ///
    /// FULL branch (current_order >= pageblock_order 9, :2334-2341):
    /// `del_page_from_free_list(page, zone, current_order, block_type)`
    /// (:2336 — the head block leaves the block_type list) +
    /// `change_pageblock_range(page, current_order, start_type)`
    /// (:2337 — :918-927, 1 << (current_order - 9) pageblocks) +
    /// `expand(zone, page, order, current_order, start_type)` (:2338 —
    /// the upper halves go to the **start_type** lists). NOTE: the del
    /// uses **block_type** but the expand uses **start_type** —
    /// DIFFERENT mts, so `page_del_and_expand` (same mt for both) does
    /// NOT apply here. `account_freepages(nr_added, start_type)` =
    /// vmstat (not modeled).
    ///
    /// PARTIAL branch (current_order < 9, :2350-2388):
    /// `prep_move_freepages_block` (:2352 — zone straddle → None) +
    /// `alike_pages` (:2358-2371 — MOVABLE start: movable_pages; a
    /// U/R start falling back to a MOVABLE block: pageblock_nr -
    /// (free + movable); else 0) + the threshold (:2376-2377 —
    /// `free + alike >= 1 << (pageblock_order - 1) = 256` OR
    /// `page_group_by_mobility_disabled`) → `__move_freepages_block`
    /// (:2383 — block_type → start_type, the return value DISCARDED) +
    /// `set_pageblock_migratetype(start_pfn, start_type)` (:2384 — the
    /// mobility force applies) + `__rmqueue_smallest(order, start_type)`
    /// (:2385).
    ///
    /// The `alike_pages` subtraction is **signed** (i64): an order-10
    /// block whose head sits at a pageblock start (pageblock_order 9
    /// < MAX_PAGE_ORDER 10) contributes 1024 to `free_pages` while the
    /// pageblock is only 512 pages, so `pageblock_nr - (free +
    /// movable)` goes NEGATIVE — the baseline's `int alike_pages`
    /// (:2367, `pageblock_nr_pages` is `1UL << pageblock_order`,
    /// pageblock-flags.h:75) wraps the same way. usize would underflow
    /// and diverge.
    ///
    /// The `boost_watermark` / `ALLOC_KSWAPD` branch (:2348-2349) is a
    /// DEAD boot-time reduction in the slice: `boost_watermark`
    /// (:2195-2237) reads `zone->_watermark[WMARK_HIGH]`, which is 0
    /// boot-fresh (init_per_zone_wmark_min is postcore_initcall; the
    /// pgdat is double-zeroed) → `max_boost = mult_frac(0, ...) = 0` →
    /// the `if (!max_boost) return false` gate → boost_watermark false
    /// → the `set_bit(ZONE_BOOSTED_WATERMARK)` + kswapd wakeup never
    /// fire. It is side-effect-only (a zone flag + reclaim pressure —
    /// no buddy-state or returned-page effect), so the baseline's
    /// `alloc_flags` parameter (which feeds ONLY this branch) is
    /// omitted here — recorded reduction.
    pub fn try_to_claim_block(
        &mut self,
        zone: usize,
        pfn: u64,
        current_order: usize,
        order: usize,
        start_type: usize,
        block_type: usize,
    ) -> Result<Option<u64>, AllocError> {
        // FULL branch — take ownership for orders >= pageblock_order.
        if current_order >= PAGEBLOCK_ORDER as usize {
            // del_page_from_free_list(page, zone, current_order,
            // block_type) (:2336) — `page` is the HEAD (the caller's
            // get_page_from_free_area peek); del_head is the list_del
            // side (nr_free is computed from the lens — the --
            // balances; account_freepages(-(1<<order)) = vmstat).
            let removed = self.del_head(zone, current_order, block_type)?;
            debug_assert_eq!(
                removed, pfn,
                "the claimed page must be the (current_order, block_type) head"
            );
            // change_pageblock_range(page, current_order, start_type)
            // (:2337 — :918-927).
            self.change_pageblock_range(pfn, current_order as u32, start_type as u8)?;
            // expand(zone, page, order, current_order, start_type)
            // (:2338) — the upper halves → start_type (NOT block_type:
            // the del and expand mts differ). nr_added = vmstat.
            let _nr_added = self.expand(zone, pfn, order, current_order, start_type)?;
            return Ok(Some(pfn));
        }

        // PARTIAL branch — the boost_watermark/ALLOC_KSWAPD branch
        // (:2348) is dead in the slice (recorded above). prep_move
        // (:2352 — zone straddle → NULL):
        let (start_pfn, free_pages, movable_pages) =
            match self.prep_move_freepages_block(zone, pfn) {
                Some(v) => v,
                None => return Ok(None),
            };

        // alike_pages (:2358-2371) — signed (the order-10 pageblock
        // crossing makes pageblock_nr - (free + movable) negative).
        let alike_pages: i64 = if start_type == MIGRATE_MOVABLE as usize {
            movable_pages as i64
        } else if block_type == MIGRATE_MOVABLE as usize {
            (PAGEBLOCK_NR_PAGES as i64) - (free_pages as i64 + movable_pages as i64)
        } else {
            0
        };

        // The threshold (:2376-2377) — claim the whole block if at
        // least half the pages are free or compatible, OR mobility is
        // disabled.
        let threshold = 1i64 << ((PAGEBLOCK_ORDER as usize) - 1); // 1 << 8 = 256
        if (free_pages as i64) + alike_pages >= threshold || self.mobility_disabled {
            // __move_freepages_block(zone, start_pfn, block_type,
            // start_type) (:2383 — the return value pages_moved is
            // DISCARDED; account_freepages is inside move_to_free_list
            // = vmstat).
            self.move_freepages_block(zone, start_pfn, block_type, start_type)?;
            // set_pageblock_migratetype(pfn_to_page(start_pfn),
            // start_type) (:2384 — the mobility force applies).
            self.set_pageblock_migratetype(start_pfn, start_type as u8)?;
            // __rmqueue_smallest(zone, order, start_type) (:2385).
            return self.rmqueue_smallest(zone, order as u32, start_type as u8);
        }

        Ok(None)
    }

    /// `__rmqueue_claim` (page_alloc.c:2399-2448) — allocate from a
    /// fallback migratetype by CLAIMING the entire block (converting
    /// it to `start_migratetype`). Scan `current_order` =
    /// MAX_PAGE_ORDER (10) DOWN to `min_order`; `find_suitable_fallback`
    /// (claimable=**true**); FALLBACK_EMPTY → continue; FALLBACK_NOCLAIM
    /// → break; else peek the fallback_mt head (`get_page_from_free_area`
    /// — NO del) + `try_to_claim_block`; a claimed page → return it
    /// (`trace_mm_page_alloc_extfrag` = side effect, not modeled); a
    /// failed claim (NULL) → CONTINUE the scan (decrement).
    ///
    /// `min_order` (:2413-2415): `order` normally; if
    /// `order < pageblock_order && alloc_flags & ALLOC_NOFRAGMENT` →
    /// `pageblock_order` (9) — do not steal from freelists belonging
    /// to other pageblocks (orders < pageblock_order). ALLOC_NOFRAGMENT
    /// = 0x100 (page_alloc.h:44-48 — the CONFIG_ZONE_DMA32=y branch;
    /// the reference config pins it).
    pub fn rmqueue_claim(
        &mut self,
        zone: usize,
        order: usize,
        start_migratetype: usize,
        alloc_flags: u32,
    ) -> Result<Option<u64>, AllocError> {
        let mut min_order = order;
        if order < (PAGEBLOCK_ORDER as usize) && (alloc_flags & ALLOC_NOFRAGMENT) != 0 {
            min_order = PAGEBLOCK_ORDER as usize;
        }

        // for (current_order = MAX_PAGE_ORDER; current_order >=
        // min_order; --current_order) (:2422) — the baseline uses
        // signed int (--current_order reaches -1, then the >= condition
        // fails); min_order >= 0, so the body runs for current_order in
        // [min_order, MAX_PAGE_ORDER]. The usize guard below (break at
        // 0 after the body) is equivalent.
        let mut current_order = MAX_PAGE_ORDER as usize;
        while current_order >= min_order {
            let (result, fallback_mt) =
                self.find_suitable_fallback(zone, current_order, start_migratetype, true);

            match result {
                FallbackResult::Empty => {
                    // continue — scan the next (smaller) order.
                }
                FallbackResult::NoClaim => break,
                FallbackResult::Found => {
                    let fallback_mt =
                        fallback_mt.expect("Found implies a fallback migratetype");
                    // get_page_from_free_area(area, fallback_mt)
                    // (:2432 — list_first_entry_or_null, NO del;
                    // try_to_claim_block does the del/move). Found
                    // implies a non-empty fallback list.
                    let page = self
                        .head(zone, current_order, fallback_mt)
                        .expect("Found implies a non-empty fallback list");
                    let claimed = self.try_to_claim_block(
                        zone,
                        page,
                        current_order,
                        order,
                        start_migratetype,
                        fallback_mt,
                    )?;
                    if let Some(page) = claimed {
                        // trace_mm_page_alloc_extfrag — side effect,
                        // not modeled.
                        return Ok(Some(page));
                    }
                    // NULL → the baseline's loop CONTINUES (decrement).
                }
            }

            // Decrement — guard the usize underflow (the baseline's
            // signed --current_order goes to -1, then the >= min_order
            // condition fails; min_order >= 0, so current_order == 0 is
            // the last iteration).
            if current_order == 0 {
                break;
            }
            current_order -= 1;
        }

        Ok(None)
    }

    /// `__rmqueue` (page_alloc.c:2492-2555) — the buddy dispatch. Takes
    /// the sticky `mode` (the baseline's `*mode` out-param — `rmqueue_
    /// bulk` remembers it across a batch; boot: `rmqueue_buddy` /
    /// `rmqueue_bulk` start at Normal and at batch=1 there is no
    /// sticky state) and returns `(page, updated mode)`. The baseline's
    /// `switch (*mode)` falls through NORMAL → CMA → CLAIM → STEAL:
    ///
    /// - The `IS_ENABLED(CONFIG_CMA)` balance block before the switch
    ///   (:2497-2510) is COMPILE-EXCLUDED (CONFIG_CMA unset — the
    ///   reference config) → the model omits it.
    /// - `case RMQUEUE_CMA` (:2527-2533): CONFIG_CMA unset →
    ///   `__rmqueue_cma_fallback` is the NULL stub (:1964-1966); the
    ///   corpus sets no ALLOC_CMA → the body is a NO-OP → Cma falls
    ///   through to Claim (the model omits the body).
    /// - NORMAL (:2517-2521): `__rmqueue_smallest(order, migratetype)`;
    ///   hit → return (page, mode unchanged = Normal).
    /// - CLAIM (:2534-2540): `__rmqueue_claim(order, migratetype,
    ///   alloc_flags)`; hit → `*mode = RMQUEUE_NORMAL` ("Replenished
    ///   preferred freelist, back to normal mode") → (page, Normal).
    /// - STEAL (:2541-2549): gated on `!ALLOC_NOFRAGMENT`;
    ///   `__rmqueue_steal(order, migratetype)`; hit → `*mode =
    ///   RMQUEUE_STEAL` → (page, Steal).
    /// - All miss → (None, mode unchanged).
    ///
    /// The fallthrough start: `switch (*mode)` begins at `mode`'s case.
    /// Normal runs smallest first then falls through; Cma/Claim start
    /// at Claim (the CMA body is a no-op); Steal starts at Steal. So:
    /// smallest runs ONLY for Normal; claim runs for Normal/Cma/Claim
    /// (NOT Steal — direct entry skips it); steal ALWAYS runs (gated on
    /// !NOFRAGMENT) — reached by fallthrough or direct Steal entry.
    pub fn rmqueue_dispatch(
        &mut self,
        zone: usize,
        order: u32,
        migratetype: u8,
        alloc_flags: u32,
        mode: RmqueueMode,
    ) -> Result<(Option<u64>, RmqueueMode), AllocError> {
        // case RMQUEUE_NORMAL — smallest-fit over the preferred mt list.
        if mode == RmqueueMode::Normal {
            let page = self.rmqueue_smallest(zone, order, migratetype)?;
            if page.is_some() {
                return Ok((page, RmqueueMode::Normal)); // *mode unchanged.
            }
            // fallthrough → Cma (no-op) → Claim.
        }
        // case RMQUEUE_CLAIM — the CMA body is a no-op (CONFIG_CMA
        // unset), so Cma falls through here too. Runs for Normal
        // (fallthrough) / Cma / Claim — NOT Steal (direct entry skips
        // it).
        if mode == RmqueueMode::Normal
            || mode == RmqueueMode::Cma
            || mode == RmqueueMode::Claim
        {
            let page = self.rmqueue_claim(
                zone,
                order as usize,
                migratetype as usize,
                alloc_flags,
            )?;
            if page.is_some() {
                // "Replenished preferred freelist, back to normal mode."
                return Ok((page, RmqueueMode::Normal));
            }
            // fallthrough → Steal.
        }
        // case RMQUEUE_STEAL — gated on !ALLOC_NOFRAGMENT. Always
        // reached (fallthrough from Normal/Cma/Claim or direct Steal).
        if (alloc_flags & ALLOC_NOFRAGMENT) == 0 {
            let page = self.rmqueue_steal(zone, order, migratetype)?;
            if page.is_some() {
                return Ok((page, RmqueueMode::Steal));
            }
        }
        Ok((None, mode)) // *mode unchanged on failure.
    }

    // --- Piece (5b): the buddy allocation workers (nr_pcp_alloc D19 +
    // rmqueue_buddy + rmqueue_bulk). The zone->lock is implicit in the
    // single-threaded host model (recorded).

    /// `nr_pcp_alloc` (page_alloc.c:3303-3350) — the pcp refill batch
    /// size. **D19 boot-time reduction**: the boot pageset
    /// (`per_cpu_pages_init` :6332-6354) has high_min = high_max =
    /// BOOT_PAGESET_HIGH = 0 and batch = BOOT_PAGESET_BATCH = 1
    /// (:6080-6081) → `high = clamp(0, 0, 0) = 0 < base_batch (1)` →
    /// the `if (high < base_batch) return 1` gate (:3314-3315 — "boot
    /// pagesets should never store free pages") → **RETURN 1**. The
    /// batch logic beyond (the alloc_factor doubling, ZONE_BELOW_HIGH,
    /// the order scaling) is DEAD at boot (high < base_batch
    /// short-circuits). The model does NOT track per-cpu pageset state
    /// (the true per-cpu pagesets come with the SMP/slab units — D19);
    /// `zone`/`order` are unused in the reduction.
    pub fn nr_pcp_alloc(&self, _zone: usize, _order: usize) -> usize {
        1
    }

    /// `rmqueue_buddy` (page_alloc.c:3247-3301) — the direct buddy
    /// allocation worker (the order > PAGE_ALLOC_COSTLY_ORDER path +
    /// the pcp-miss fallback). Boot-time reductions (all recorded):
    /// - `zone->lock` (spin_lock_irqsave :3261): the single-threaded
    ///   host model — implicit no-op. The ALLOC_NOLOCK trylock branch
    ///   (:3257-3259): boot sets no ALLOC_NOLOCK (and single-threaded →
    ///   no contention → the trylock would always succeed).
    /// - The ALLOC_HIGHATOMIC branch (:3263-3264): boot gfp never sets
    ///   ALLOC_HIGHATOMIC (D20 — recorded unmodeled).
    /// - `__rmqueue` (:3268) with a LOCAL `rmqm = RMQUEUE_NORMAL`
    ///   (per-call; the sticky mode does not cross rmqueue_buddy calls)
    ///   → [`BuddyAllocModel::rmqueue_dispatch`].
    /// - The OOM/atomic HIGHATOMIC retry (:3276-3279): boot GFP_KERNEL
    ///   sets neither ALLOC_OOM nor the full ALLOC_MASK_ATOMIC
    ///   (ALLOC_NON_BLOCK|ALLOC_MIN_RESERVE) → the condition is false →
    ///   cold (D20 — recorded unmodeled).
    /// - `if (!page) return NULL` (:3281-3284).
    /// - The `do { ... } while (check_new_pages(page, order))`
    ///   (:3255-3287): boot-fresh — MEMORY_HOTPLUG + PAGE_REPORTING
    ///   unset → `is_check_pages_enabled()` false → check_new_pages
    ///   false → SINGLE iteration (D20 — page reporting recorded).
    /// - `reserve_highatomic_pageblock` (:3293-3295): HIGHATOMIC +
    ///   WMARK_MIN — boot sets no HIGHATOMIC → skip (D20).
    /// - `__count_zid_vm_events(PGALLOC)` + `zone_statistics`
    ///   (:3297-3298): vmstat (not modeled).
    ///   `preferred_zone` (the baseline's first param) serves only
    ///   zone_statistics (vmstat) → dropped.
    pub fn rmqueue_buddy(
        &mut self,
        zone: usize,
        order: u32,
        alloc_flags: u32,
        migratetype: u8,
    ) -> Result<Option<u64>, AllocError> {
        // __rmqueue with the local mode = RMQUEUE_NORMAL.
        let (page, _mode) = self.rmqueue_dispatch(
            zone,
            order,
            migratetype,
            alloc_flags,
            RmqueueMode::Normal,
        )?;
        // if (!page) → NULL (the OOM/atomic HIGHATOMIC retry is cold —
        // D20 recorded; the do-while check_new_pages is a single
        // iteration — recorded; reserve_highatomic_pageblock skipped —
        // D20 recorded).
        Ok(page)
    }

    /// `rmqueue_bulk` (page_alloc.c:2562-2597) — allocate up to
    /// `count` pages from the buddy allocator under a SINGLE zone->lock
    /// hold, appending each to the pcp `list` (`list_add_tail` — the
    /// physical-page-order comment :2582-2592). The sticky mode
    /// (`rmqm`) persists across the batch (the baseline's `*mode`
    /// out-param to `__rmqueue`). Returns the number allocated.
    ///
    /// Boot-time reductions: `count` = 1 (the pcp pass-through —
    /// [`BuddyAllocModel::nr_pcp_alloc`] D19) → a single `__rmqueue`
    /// call, `rmqm` stays Normal. `zone->lock` (:2574): the
    /// single-threaded host model — implicit no-op; the ALLOC_NOLOCK
    /// trylock (:2570-2572): boot sets no ALLOC_NOLOCK.
    ///
    /// `out` is the pcp list's fixed-capacity representation (the
    /// baseline's `struct list_head *list`): rmqueue_bulk appends each
    /// page in physical order (list_add_tail). The pass-through caller
    /// (`__rmqueue_pcplist`, piece 5c) starts from an EMPTY list
    /// (batch=1 → `out[0]`); the pcp-list state management is 5c's.
    pub fn rmqueue_bulk(
        &mut self,
        zone: usize,
        order: u32,
        count: usize,
        migratetype: u8,
        alloc_flags: u32,
        out: &mut [u64],
    ) -> Result<usize, AllocError> {
        let mut rmqm = RmqueueMode::Normal; // local sticky mode.
        let mut n = 0usize;
        for slot in out.iter_mut().take(count) {
            let (page, m) =
                self.rmqueue_dispatch(zone, order, migratetype, alloc_flags, rmqm)?;
            rmqm = m; // sticky across the batch.
            match page {
                Some(p) => {
                    *slot = p; // list_add_tail (physical page order).
                    n += 1;
                }
                None => break, // __rmqueue returned NULL → stop.
            }
        }
        Ok(n)
    }

    // --- Piece (5c): the pcp pass-through cluster + the rmqueue entry
    // (D19 — the boot pageset is a pass-through; the true per-cpu
    // pagesets come with the SMP/slab units).

    /// `pcp_allowed_order` (page_alloc.c:679-688): `order <=
    /// PAGE_ALLOC_COSTLY_ORDER` (3) → true; the THP branch
    /// (`is_pmd_order`) is DEAD (CONFIG_TRANSPARENT_HUGEPAGE unset —
    /// the reference config) → else false.
    pub fn pcp_allowed_order(&self, order: u32) -> bool {
        order <= PAGE_ALLOC_COSTLY_ORDER
    }

    /// `__rmqueue_pcplist` (page_alloc.c:3355-3397) — the pcp refill +
    /// pop. Boot-fresh: the pcp list is EMPTY → refill via
    /// `nr_pcp_alloc` (D19 batch=1) + `rmqueue_bulk`, then pop the
    /// head. Reductions (recorded): the ALLOC_HIGHATOMIC → NULL branch
    /// (:3377-3378, a pcp miss routing to rmqueue_buddy) — boot gfp
    /// never sets ALLOC_HIGHATOMIC (D20 unmodeled); the `do { ... }
    /// while (check_new_pages(page, order))` (:3361-3394) — boot-fresh
    /// (MEMORY_HOTPLUG + PAGE_REPORTING unset → is_check_pages_enabled
    /// false) → SINGLE iteration; the `pcp->count` bookkeeping (+=
    /// alloced << order on refill :3383, -= 1 << order on pop :3390)
    /// NETS 0 per call (transient) — not modeled.
    fn pcp_refill_pop(
        &mut self,
        zone: usize,
        order: u32,
        migratetype: u8,
        alloc_flags: u32,
    ) -> Result<Option<u64>, AllocError> {
        let batch = self.nr_pcp_alloc(zone, order as usize); // D19 → 1.
        // The transient pcp list — sized for the boot pass-through
        // (batch=1 per D19); a future unit with real per-cpu pagesets
        // grows it (the order_to_pindex-indexed NR_PCP_LISTS array is
        // deferred — D19).
        let mut buf = [0u64; 1];
        let alloced =
            self.rmqueue_bulk(zone, order, batch, migratetype, alloc_flags, &mut buf)?;
        if alloced == 0 {
            // list still empty → NULL (a pcp miss → rmqueue_buddy).
            return Ok(None);
        }
        // list_first_entry + list_del (:3388-3390) — pop the head (the
        // single refilled page).
        Ok(Some(buf[0]))
    }

    /// `rmqueue_pcplist` (page_alloc.c:3400-3429) — the pcp wrapper.
    /// Reductions (recorded): `pcp_spin_trylock` (:3410 — the
    /// single-threaded host model, the lock is a no-op; a failed
    /// trylock → NULL cannot happen without contention); the
    /// `order_to_pindex` list selection (:3419 — order_to_pindex
    /// :655-665 = MIGRATE_PCPTYPES * order + migratetype = 3*order+mt,
    /// the THP branch dead; the per-cpu list ARRAY is deferred — D19,
    /// the pass-through uses the transient buffer); `__count_zid_vm_
    /// events(PGALLOC)` + `zone_statistics` (:3424-3425 — vmstat, not
    /// modeled). `preferred_zone` (vmstat-only) dropped.
    ///
    /// M-B.12c UPDATE: `pcp->free_count >>= 1` (:3418 — the alloc-
    /// side batch-free reduction) is MODELED (the earlier "vmstat-
    /// ish, not modeled" reduction LIFTED — the M-B.12c P record
    /// dumps free_count; the evolution = the free-side commit += +
    /// this >>= 1 — the two-writer census). See the body comment.
    pub fn rmqueue_pcplist(
        &mut self,
        zone: usize,
        order: u32,
        migratetype: u8,
        alloc_flags: u32,
    ) -> Result<Option<u64>, AllocError> {
        // :3418 — pcp->free_count >>= 1 ("On allocation, reduce the
        // number of pages that are batch freed"). MODELED (the M-B.12c
        // update — the P record dumps free_count: the evolution
        // includes the alloc-side halving — the free-side commit +=
        // (free_frozen_page_commit) + this >>= 1 are the ONLY two
        // writers (the grep census :2909-2910/:3418); the earlier
        // "vmstat-ish, not modeled" reduction is LIFTED — the P
        // record observes it). The frozen ordering: after the
        // trylock, before the list selection — the model: at entry
        // (the trylock is the single-threaded no-op — recorded).
        self.pcp.free_count >>= 1;
        self.pcp_refill_pop(zone, order, migratetype, alloc_flags)
    }

    /// `rmqueue` (page_alloc.c:3442-3469) — the allocation entry for
    /// one zone. `pcp_allowed_order(order)` (:3449 — order <=
    /// PAGE_ALLOC_COSTLY_ORDER 3, THP dead) → `rmqueue_pcplist` (the
    /// D19 pass-through); a pcp miss (or order > costly) →
    /// `rmqueue_buddy`. Reductions (recorded): `preferred_zone` +
    /// `gfp_flags` dropped (vmstat-only / unused in the body); the
    /// `out:` ALLOC_KSWAPD ZONE_BOOSTED_WATERMARK boost check
    /// (:3460-3465) — boot GFP_KERNEL sets no ALLOC_KSWAPD AND
    /// ZONE_BOOSTED_WATERMARK is never set (the boost path is dead —
    /// piece 4's recorded reduction) → skip; `VM_BUG_ON_PAGE(page &&
    /// bad_range(zone, page))` (:3467) — a debug check, not modeled.
    ///
    /// NOTE (the slice): `rmqueue_pcplist` (→ rmqueue_bulk →
    /// `__rmqueue`) and `rmqueue_buddy` (→ `__rmqueue`) both reduce to
    /// a SINGLE `rmqueue_dispatch(mode Normal)` at boot (the D19
    /// batch=1 pass-through; the OOM/atomic HIGHATOMIC retry is cold —
    /// D20), so the pcp/buddy split is NOT observable in the boot
    /// outcome — the dispatch structure is modelled faithfully for the
    /// future units where the cold paths live.
    pub fn rmqueue(
        &mut self,
        zone: usize,
        order: u32,
        alloc_flags: u32,
        migratetype: u8,
    ) -> Result<Option<u64>, AllocError> {
        let mut page = None;
        if self.pcp_allowed_order(order) {
            page = self.rmqueue_pcplist(zone, order, migratetype, alloc_flags)?;
            // if (likely(page)) goto out.
        }
        if page.is_none() {
            // pcp miss (or order > costly) → rmqueue_buddy.
            page = self.rmqueue_buddy(zone, order, alloc_flags, migratetype)?;
        }
        // out: the ALLOC_KSWAPD boost check + VM_BUG_ON_PAGE(bad_range)
        // are dead / debug (recorded above).
        Ok(page)
    }

    // --- Piece (5d-i): the gfp decode (the prepare_alloc_pages ac
    // construction's gfp → migratetype / highest_zoneidx).

    /// `gfp_migratetype` (page_alloc.h:310-324) — decode the
    /// migratetype from the gfp mobility bits. `page_group_by_mobility_
    /// disabled` → MIGRATE_UNMOVABLE (:319-320 — the model's
    /// `mobility_disabled` field, the bridge sets it from the free-path
    /// result); else `(gfp & GFP_MOVABLE_MASK) >> GFP_MOVABLE_SHIFT`
    /// (:323): no bits → UNMOVABLE (0); __GFP_MOVABLE (0x8) → MOVABLE
    /// (1); __GFP_RECLAIMABLE (0x10) → RECLAIMABLE (2); both (0x18) →
    /// 3 (the VM_WARN_ON :312 invalid combination — the corpus
    /// produces none).
    pub fn gfp_migratetype(&self, gfp: u32) -> u8 {
        if self.mobility_disabled {
            return MIGRATE_UNMOVABLE;
        }
        ((gfp & GFP_MOVABLE_MASK) >> GFP_MOVABLE_SHIFT) as u8
    }

    /// `gfp_zone` (gfp.h:134-143) — decode the highest zone index from
    /// the gfp zone bits via the GFP_ZONE_TABLE (:106-115). The table
    /// maps the 8 valid zone-bit combinations (GFP_ZONEMASK 0xF); the
    /// OPT_ZONE_* resolve per the reference config: OPT_ZONE_DMA =
    /// ZONE_DMA (CONFIG_ZONE_DMA=y), OPT_ZONE_HIGHMEM = ZONE_NORMAL
    /// (CONFIG_HIGHMEM unset — x86_64), OPT_ZONE_DMA32 = ZONE_DMA32
    /// (CONFIG_ZONE_DMA32=y). The invalid combinations (GFP_ZONE_BAD
    /// :123-131 — bits 3, 5, 6, 7, 11, 13, 14, 15) trip the baseline's
    /// VM_BUG_ON (:141, debug); the corpus produces none → the model
    /// FAILS LOUD (panic) on an invalid combination.
    ///
    /// The model's zone encoding (ZONE_DMA=0, ZONE_DMA32=1,
    /// ZONE_NORMAL=2, ZONE_MOVABLE=3 — free.rs; the baseline's
    /// ZONE_MOVABLE is unconditional mmzone.h:969, ZONE_DEVICE unset →
    /// __MAX_NR_ZONES=4) matches.
    pub fn gfp_zone(&self, gfp: u32) -> usize {
        let bit = (gfp & GFP_ZONEMASK) as usize;
        match bit {
            0 => ZONE_NORMAL,   // no zone flags.
            1 => ZONE_DMA,      // __GFP_DMA → OPT_ZONE_DMA = ZONE_DMA.
            2 => ZONE_NORMAL,   // __GFP_HIGHMEM → OPT_ZONE_HIGHMEM = ZONE_NORMAL.
            4 => ZONE_DMA32,    // __GFP_DMA32 → OPT_ZONE_DMA32 = ZONE_DMA32.
            8 => ZONE_NORMAL,   // __GFP_MOVABLE.
            9 => ZONE_DMA,      // __GFP_MOVABLE|__GFP_DMA → OPT_ZONE_DMA.
            10 => ZONE_MOVABLE, // __GFP_MOVABLE|__GFP_HIGHMEM → ZONE_MOVABLE.
            12 => ZONE_DMA32,   // __GFP_MOVABLE|__GFP_DMA32 → OPT_ZONE_DMA32.
            // GFP_ZONE_BAD (bits 3,5,6,7,11,13,14,15) — the baseline's
            // VM_BUG_ON (:141); the corpus produces none → fail-loud.
            _ => panic!("gfp_zone: invalid zone-bit combination (GFP_ZONE_BAD)"),
        }
    }

    /// `prepare_alloc_pages` (page_alloc.c:5161-5207) — construct the
    /// [`AllocContext`] (the boot fast-path fields), decoding gfp via
    /// gfp_migratetype/gfp_zone (piece 5d-i). Reductions (recorded;
    /// the design §3.10 config facts :1353-1366):
    /// - `ac->zonelist = node_zonelist(preferred_nid, gfp)` (:5167) —
    ///   single node → node 0's zonelist; BRIDGE-PROVIDED (the M-B.10
    ///   zonelist order), not held here.
    /// - `ac->nodemask` (:5168) — single node → none.
    /// - the `cpusets_enabled()` block (:5171-5181) — cpusets key
    ///   disabled at boot (CPUSETS_V1 unset — design :1355) → skip.
    /// - `might_alloc(gfp_mask)` (:5183) — a debug might-sleep check.
    /// - `should_fail_alloc_page` (:5189-5191) — fault injection
    ///   (FAIL_PAGE_ALLOC/FAILSLAB) unset at boot → false → skip.
    /// - `*alloc_flags |= alloc_flags_cma(gfp_mask)` (:5193) —
    ///   CONFIG_CMA unset → alloc_flags_cma returns 0 → unchanged.
    /// - `ac->spread_dirty_pages = (gfp & __GFP_WRITE)` (:5196) —
    ///   vmstat/balance, not modeled.
    /// - `ac->preferred_zoneref = first_zones_zonelist(zonelist,
    ///   highest_zoneidx, nodemask)` (:5203-5204) — the first zone at
    ///   or below highest_zoneidx (the zonelist-iterator start point);
    ///   BRIDGE-PROVIDED with the ordered zonelist (the piece 5d-iii
    ///   walk consumes it).
    pub fn prepare_alloc_context(&self, gfp: u32) -> AllocContext {
        AllocContext {
            migratetype: self.gfp_migratetype(gfp),
            highest_zoneidx: self.gfp_zone(gfp),
        }
    }

    /// `get_page_from_freelist` (page_alloc.c:3829-4015) — the
    /// zonelist walk (the allocation entry over the zones). The
    /// BOOT-TIME REDUCTION (design §3.10 :1484-1499 + D20) collapses
    /// the 186-line walk to: iterate the BRIDGE-PROVIDED zonelist (the
    /// M-B.10 node-0 zone order, `zonelist`), skip zones ABOVE
    /// `ac.highest_zoneidx` (the for_next_zone_zonelist_nodemask
    /// filter :3856), `rmqueue` each zone (try_this_zone :3977-3980),
    /// and return the FIRST non-NULL. Reductions (recorded):
    /// - watermarks 0 at boot → zone_watermark_fast (:3936-3939) ALWAYS
    ///   passes (free >= mark 0) → try_this_zone directly; the fallback
    ///   watermark / node_reclaim / deferred_pages / ALLOC_NO_WATERMARKS
    ///   paths (:3944-3974) are NEVER reached.
    /// - cpusets disabled-at-boot (:3861-3864 skip — CPUSETS_V1 unset);
    ///   single node → the no_fallback remote-node retry (:3894-3906,
    ///   requires nr_online_nodes > 1) + skip_kswapd_nodes (:3917-3920,
    ///   :4000-4003) never fire; cond_accept_memory (:3923, :3985 —
    ///   UNACCEPTED_MEMORY unset); the post-loop no_fallback retry
    ///   (:4009-4012) — the boot corpus sets no ALLOC_NOFRAGMENT
    ///   (design :1503).
    /// - `preferred_zone = zonelist_zone(preferred_zoneref); if (!
    ///   preferred_zone) return NULL` (:3845-3847) — the bridge
    ///   provides preferred_zoneref; an empty/exhausted zonelist falls
    ///   through the loop to None (equivalent).
    /// - `prep_new_page` (:3981) — page init (the consumer era,
    ///   M-B.11d); not modeled. `zone_statistics`/vmstat not modeled.
    ///
    /// `zonelist` is the bridge-provided ordered zone list (the
    /// baseline's ac->zonelist is bridge-provided for the host model —
    /// piece 5d-ii's recorded split); `order`/`alloc_flags` are the
    /// walk parameters (get_page_from_freelist's signature).
    pub fn get_page_from_freelist(
        &mut self,
        zonelist: &[usize],
        order: u32,
        alloc_flags: u32,
        ac: &AllocContext,
    ) -> Result<Option<u64>, AllocError> {
        for &zone in zonelist {
            // The for_next_zone_zonelist_nodemask filter (:3856): only
            // zones at or below highest_zoneidx are visited.
            if zone > ac.highest_zoneidx {
                continue;
            }
            // try_this_zone (:3977-3980): rmqueue(zone, order,
            // alloc_flags, migratetype). The watermark check passed
            // (watermarks 0). prep_new_page (:3981) — consumer era.
            if let Some(page) = self.rmqueue(zone, order, alloc_flags, ac.migratetype)? {
                return Ok(Some(page));
            }
            // else: cond_accept_memory / deferred_pages (:3984-3992) —
            // recorded (UNACCEPTED_MEMORY unset; deferred_pages — boot).
        }
        // The post-loop retries (skip_kswapd_nodes :4000-4003 single
        // node; no_fallback :4009-4012 no-NOFRAGMENT corpus) are dead →
        // return NULL.
        Ok(None)
    }

    // -------------------------------------------------------------------------
    // M-B.12b — the runtime free path (the W entry + the chain
    // transcription; design §3.11 — the D19 free-side generalization).
    // -------------------------------------------------------------------------

    /// The pcp state accessor (the M-B.12b pins — the pass-through
    /// structural checks: count == 0 + all lists empty after each W).
    pub fn pcp(&self) -> &PcpState {
        &self.pcp
    }

    /// The zone of `pfn` — the `page_zone` analogue (the memmap's
    /// zone_idx, set at boot from the zone spans). The model: the zone
    /// span scan over the bridge-set ranges ([`BuddyAllocModel::
    /// set_zone_range`] — the boot-verified geometry); the unpopulated
    /// zones (spanned = 0) contribute nothing (the free model's zone_of
    /// precedent — free.rs :589-604). Fail-loud outside every span
    /// ([`AllocError::ZoneOutOfRange`]). Public since F.1: the
    /// payload's initrd-release reusability probe targets the zone
    /// the freed extent entered (AGENTS.md 2026-12-19 functional
    /// verification).
    pub fn zone_of(&self, pfn: u64) -> Result<usize, AllocError> {
        for i in 0..MAX_NR_ZONES {
            if self.zone_spanned[i] == 0 {
                continue;
            }
            if self.zone_spans_pfn(i, pfn) {
                return Ok(i);
            }
        }
        Err(AllocError::ZoneOutOfRange)
    }

    /// `find_buddy_page_pfn` (page_alloc.h:201-214) + `page_is_buddy`
    /// (:143-163) — the buddy VALIDATION, as a model list scan. The
    /// kernel locates the buddy by page arithmetic (`page +
    /// (__buddy_pfn - pfn)` — :205) and validates: PageBuddy (on SOME
    /// free list) + buddy_order == order + same zone. The model's
    /// analogue: the list scan over (zone, order, ALL mt) — membership
    /// IS PageBuddy; the scan at `order` IS the buddy_order check; the
    /// per-zone scan IS the zone check (a buddy in another zone's list
    /// is not found — the page_zone_id comparison analogue). The FOUND
    /// list's mt = the buddy's ACTUAL list = the insertion-time mt —
    /// the `__del_page_from_free_list` list_del target (:1007 — the
    /// kernel's removal is position-agnostic via the page's own
    /// buddy_list linkage; the model's scan finds the list).
    ///
    /// The scan order (mt 0..MIGRATE_TYPES) is model-internal: the
    /// kernel's page arithmetic has no scan; the first-found
    /// determinism covers the (impossible-in-the-slice) double-listed
    /// pfn case.
    fn find_listed(&self, zone: usize, order: u32, pfn: u64) -> Option<usize> {
        for mt in 0..MIGRATE_TYPES {
            let n = self.lens[zone][order as usize][mt];
            for &head in &self.lists[zone][order as usize][mt][..n] {
                if head == pfn {
                    return Some(mt);
                }
            }
        }
        None
    }

    /// The runtime free entry — the W record's semantics (M-B.12a
    /// §3.11 resolution 1: `W <pfn> <order>` — free the block at
    /// `pfn` at the GIVEN order — `__free_pages(page, order)` :5655-5660
    /// frees at the passed order; the freeing-more-than-allocated leak
    /// note (:5644-5647) is corpus discipline; non-compound only — the
    /// compound-tail loop is dead, no compound pages in the slice).
    ///
    /// # The chain (frozen cites)
    ///
    /// `__free_pages` :5655 → `___free_pages` :5610-5636 (`put_page_
    /// testzero` — the single drop) → `__free_frozen_pages` :2976-3022
    /// (the `pcp_allowed_order` gate :2983 — order > 3 direct / ≤ 3
    /// the pcp path; the mt read + clamp :2998-3007) → EITHER
    /// `__free_pages_ok` :1607-1614 (direct: prepare → `free_one_page`
    /// :1569-1605 → `split_large_buddy` :1537-1558) OR
    /// `free_frozen_page_commit` :2871-2971 (pcp: commit → drain-1 →
    /// `free_pcppages_bulk` :1486-1534 → `__free_one_page` :953-1041
    /// per drained page — the mt RE-READ at drain time :1523).
    ///
    /// # The reductions (all recorded — the M-B.12a §3.11 analysis)
    ///
    /// - The refcount: the W record IS the `put_page_testzero` drop
    ///   (no refcount state — the single-drop slice; the multi-ref
    ///   consumers — compound tails, page-cache refs — recorded
    ///   out-of-slice). The fail-loud check: the pfn must be ALLOCATED
    ///   — not covered by a free block ([`BuddyAllocModel::
    ///   pfn_in_free_block`] — the model's PageBuddy analogue;
    ///   [`AllocError::FreeOnFreePage`] — the double-free case).
    /// - The compound/head/tail surface (:5611-5635): dead (no
    ///   compound — THP unset; non-compound high-order PageHead false;
    ///   the `else if (!head)` tail loop never taken — the single drop
    ///   reaches `__free_frozen_pages`). The pgalloc_tag calls (:5614/
    ///   :5624-5626): the config-stub family — recorded.
    /// - The prepare slice reduction (the config pins verified —
    ///   M-B.12a §3.11 point 3): see [`BuddyAllocModel::prepare_free`].
    /// - The mt clamp (:2999-3007): ISOLATE → direct free_one_page
    ///   (dead — no offlining/hotplug — D20); ≥ PCPTYPES → MOVABLE
    ///   (dead in slice — the pageblock map holds 0-2: the seed writes
    ///   MOVABLE; the claim paths write the FALLBACKS 0-2). The
    ///   slice's map never holds ≥ 3 → the clamp never fires (the
    ///   dead-branch convention — recorded, not transcribed).
    /// - The FPI_NOLOCK llist (:3009-3012) + the `free_one_page`
    ///   trylock-fallback (:3020): dead (single-threaded; FPI_NONE —
    ///   the trylock always succeeds). Recorded.
    /// - The pcp pass-through (the D19 free-side generalization —
    ///   M-B.12a §3.11 resolution 2): the boot pageset makes every
    ///   commit drain EXACTLY the just-committed page immediately —
    ///   the commit/drain structure is transcribed faithfully
    ///   ([`BuddyAllocModel::free_frozen_page_commit`] /
    ///   [`BuddyAllocModel::free_pcppages_bulk`]) with the reduction
    ///   recorded; the persistent-state trigger recorded (pageset
    ///   tuning — no procfs/sysctl in the slice).
    /// - The vmstat (PGFREE/PGALLOC/NR_FREE_PAGES/NR_FREE_PAGES_BLOCKS/
    ///   NR_FREE_CMA_PAGES/nr_free_highatomic): unmodeled (the
    ///   mirror/harness precedent — recorded).
    /// - The tracepoints (trace_mm_page_free/trace_mm_page_pcpu_drain):
    ///   unmodeled (no trace infrastructure in the slice — recorded).
    ///
    /// # The `lru_marked` parameter (the prepare-clear wiring)
    ///
    /// The baseline's prepare clears PAGE_FLAGS_CHECK_AT_PREP (⊇ PG_lru
    /// — :1432) UNCONDITIONALLY (the harness's real per-pfn flag). The
    /// model's counter-only page-state table (M-B.11d-b) cannot
    /// self-condition per-pfn → the CALLER drives the unmark (the
    /// corpus driver tracks the per-pfn mark state; the payload
    /// exercise passes false — no marks). A clean corpus passes both
    /// (the mark/unmark balance — the harness flag clear vs the model
    /// counter decrement); the fail-loud backstops: [`AllocError::
    /// LruNotMarked`] (the caller claims a mark the counter lacks) +
    /// [`AllocError::LruOnFreePage`] (the page entered the buddy while
    /// marked — impossible here: the FreeOnFreePage check precedes).
    pub fn free_page(
        &mut self,
        pfn: u64,
        order: u32,
        lru_marked: bool,
    ) -> Result<(), AllocError> {
        // ___free_pages :5610 — the single-drop refcount entry.
        if self.pfn_in_free_block(pfn) {
            return Err(AllocError::FreeOnFreePage);
        }
        // __free_frozen_pages :2976 — the chain entry.
        let zone = self.zone_of(pfn)?;
        if self.pcp_allowed_order(order) {
            // The order ≤ 3 pcp path (:2983 gate false → the path below;
            // :2988 prepare BEFORE the commit — the ordering preserved).
            self.prepare_free(pfn, lru_marked)?;
            // :2999-3007 — the mt read (the clamp recorded dead — above).
            let mt = self.get_pfnblock_migratetype(pfn);
            // :3013-3018 — pcp_spin_trylock (succeeds — single-threaded)
            // → free_frozen_page_commit.
            self.free_frozen_page_commit(zone, pfn, order, mt)?;
        } else {
            // The order > 3 direct path (:2983-2986): __free_pages_ok
            // :1607-1614 — prepare (:1613) → free_one_page :1569-1605.
            // The free_one_page wrapper reductions (the free.rs
            // memblock_free_pages precedent — :755-762): the FPI_NONE
            // spin_lock_irqsave (:1573-1581 — single-threaded no-op);
            // the trylock_free_pages deferred llist (:1584-1598 — never
            // populated: the FPI_NOLOCK failure path only — dead, D20
            // deferred_pages family); the PGFREE vmstat (:1604 —
            // unmodeled) → split_large_buddy :1601.
            self.prepare_free(pfn, lru_marked)?;
            self.split_large_buddy(zone, pfn, order)?;
        }
        Ok(())
    }

    /// `__free_pages_prepare` (page_alloc.c:1331-1474) — the runtime
    /// free path's prepare, ALIVE surface only (the config pins
    /// verified — M-B.12a §3.11 point 3; the boot-fresh model of
    /// M-B.11b does NOT apply here — the runtime era has consumer-era
    /// page state).
    ///
    /// The alive surface (the transcription):
    /// - **PAGE_FLAGS_CHECK_AT_PREP clear** (:1432 — `page->flags.f &=
    ///   ~PAGE_FLAGS_CHECK_AT_PREP`; the mask covers PG_lru — page-
    ///   flags.h:1186-1187): the model's analogue = the CONDITIONAL
    ///   unmark (the `lru_marked` caller knowledge — the free_page doc).
    ///   The other flags (PG_dirty/PG_writeback/... — the mask spans
    ///   PAGEFLAGS_MASK): no consumer sets them in the slice (no page
    ///   cache/anon yet — M-B.13+) → recorded unmodeled.
    ///
    /// The recorded-reduction surface:
    /// - The page_type reset (:1419-1421 — `page->page_type =
    ///   UINT_MAX`): observationally a no-op in the pfn-list model
    ///   (M-B.12a §3.11 resolution 4 — the list membership IS the
    ///   PageBuddy state; the reset on an allocated page changes
    ///   nothing the model observes) — recorded implicit.
    /// - `private = 0` (:1433): implicit (the model's lists carry the
    ///   order via membership — no per-pfn private field; the
    ///   set_buddy_order-at-insert is the membership side).
    /// - `is_check_pages_enabled()` static key OFF (:1423-1428 —
    ///   free_page_is_bad dead; the D9 precedent — the boot-fresh
    ///   pages passed page_expected_state; the runtime corpus state is
    ///   hand-derived).
    /// - The config-stub family (memcg_kmem :1348 / mlocked-unlock
    ///   :1357-1364 / hwpoison :1365-1369 / anon-mthp :1415-1418 /
    ///   kasan+poison :1440-1470 / page_table_check :1435 /
    ///   reset_page_owner :1434 / pgalloc_tag :1436 /
    ///   debug_check_no_locks :1438-1443): dead per the reference
    ///   config pins (MEMCG/MEMORY_FAILURE/KASAN/PAGE_OWNER/
    ///   PAGE_TABLE_CHECK/DEBUG_VM unset; INIT_ON_FREE/PAGE_PFN_ALLOC
    ///   absent — M-B.12a §3.11 point 3).
    /// - The VM_BUG_ON_PAGE family (PageTail :1343 / compound-order
    ///   :1380): the harness no-op precedent (DEBUG_VM unset —
    ///   recorded); the corpus discipline never violates them.
    fn prepare_free(
        &mut self,
        pfn: u64,
        lru_marked: bool,
    ) -> Result<(), AllocError> {
        if lru_marked {
            self.unmark_page_lru(pfn)?;
        }
        Ok(())
    }

    /// `order_to_pindex` (page_alloc.c:655-665) — the pcp list index.
    /// The THP branch (:657-662 — is_pmd_order) is dead (THP unset):
    /// `(MIGRATE_PCPTYPES * order) + migratetype` = 3*order + mt
    /// (order ≤ 3, mt ≤ 2 → pindex ≤ 11 < NR_PCP_LISTS = 12).
    fn order_to_pindex(&self, mt: u8, order: u32) -> usize {
        let _ = self; // the frozen reads no model state (pure function).
        (MIGRATE_PCPTYPES as usize) * (order as usize) + (mt as usize)
    }

    /// `pindex_to_order` (page_alloc.c:667-677) — the inverse. The THP
    /// branch (:671-674) dead: `pindex / MIGRATE_PCPTYPES`.
    fn pindex_to_order(&self, pindex: usize) -> usize {
        let _ = self; // the frozen reads no model state (pure function).
        pindex / (MIGRATE_PCPTYPES as usize)
    }

    /// `free_frozen_page_commit` (page_alloc.c:2871-2971) — the pcp
    /// commit + the drain gate (the D19 free-side pass-through
    /// transcription — the structure faithful, the reduction recorded).
    ///
    /// The boot pageset reduction (the PcpState doc — M-B.12a §3.11
    /// resolutions 2/3): nr_pcp_high → 0 (the `!high` early return);
    /// the drain gate `count < high` never true; nr_pcp_free → 1 (the
    /// "PCP disabled or boot pageset" branch) or, under free_high,
    /// `min(count, batch << 5)` — the drain loop's `pcp->count == 0`
    /// break bounds the net effect to ONE page EITHER WAY.
    fn free_frozen_page_commit(
        &mut self,
        zone: usize,
        pfn: u64,
        order: u32,
        mt: u8,
    ) -> Result<(), AllocError> {
        // :2887 — alloc_factor >>= 1 (the free-side batch reduction;
        // unobservable — nr_pcp_alloc's boot-pageset early return
        // precedes its read — recorded).
        self.pcp.alloc_factor >>= 1;
        // :2888 — __count_vm_events(PGFREE, 1 << order): vmstat,
        // unmodeled (recorded).
        // :2889-2891 — the commit.
        let pindex = self.order_to_pindex(mt, order);
        // list_add (HEAD — :2890):
        let n = self.pcp.lens[pindex];
        if n >= PCP_LIST_CAP {
            return Err(AllocError::ListOverflow);
        }
        for i in (0..n).rev() {
            self.pcp.lists[pindex][i + 1] = self.pcp.lists[pindex][i];
        }
        self.pcp.lists[pindex][0] = pfn;
        self.pcp.lens[pindex] = n + 1;
        // pcp->count += 1 << order (:2891):
        self.pcp.count += 1usize << order;

        // :2893-2910 — the batch read + the free_high costly-order
        // tracking (state-only — resolution 3: the drain bounds make
        // the net effect identical).
        let batch = self.pcp.batch;
        let mut free_high = false;
        if order != 0 && order <= PAGE_ALLOC_COSTLY_ORDER {
            free_high = self.pcp.free_count >= (batch + self.pcp.high_min / 2)
                && (self.pcp.flags & PCPF_PREV_FREE_HIGH_ORDER != 0)
                && ((self.pcp.flags & PCPF_FREE_HIGH_BATCH == 0)
                    || self.pcp.count >= batch);
            self.pcp.flags |= PCPF_PREV_FREE_HIGH_ORDER;
        } else if self.pcp.flags & PCPF_PREV_FREE_HIGH_ORDER != 0 {
            self.pcp.flags &= !PCPF_PREV_FREE_HIGH_ORDER;
        }
        // :2909-2910 — the free_count accumulation (the threshold
        // batch << PCP_BATCH_SCALE_MAX = 32).
        if self.pcp.free_count < (batch << PCP_BATCH_SCALE_MAX) {
            self.pcp.free_count += 1usize << order;
        }
        // :2912-2918 — the FPI_NOLOCK early return: dead (single-
        // threaded; FPI_NONE — recorded).
        // :2920-2922 — the drain gate.
        let high = self.nr_pcp_high(batch, free_high);
        if self.pcp.count < high {
            return Ok(());
        }
        // :2924-2951 — the drain loop.
        let mut to_free = self.nr_pcp_free(batch, high, free_high);
        while to_free > 0 && self.pcp.count > 0 {
            let to_free_batched = to_free.min(batch);
            self.free_pcppages_bulk(zone, to_free_batched as i64, pindex)?;
            to_free -= to_free_batched;
            if to_free == 0 || self.pcp.count == 0 {
                break;
            }
            // :2933-2949 — pcp_spin_unlock + trylock (succeeds —
            // single-threaded) + the CPU-migration check (dead —
            // single-threaded) + the ret=false paths (trylock failure
            // / migration — dead; recorded). The loop's next iteration
            // finds the pcp EMPTY (the drain-1 bound — pcp->count == 0
            // broke above) in the slice; the structure is transcribed.
        }
        Ok(())
    }

    /// `free_pcppages_bulk` (page_alloc.c:1486-1534) — the pcp drain
    /// (the round-robin list scan + the per-page `__free_one_page`).
    ///
    /// The drain calls `__free_one_page` DIRECTLY (:1530 — NOT
    /// free_one_page/split_large_buddy): order ≤ 3 < pageblock_order
    /// anyway; the mt is RE-READ at drain time (:1523 — get_pfnblock_
    /// migratetype; equal to the commit-time mt in the slice —
    /// single-threaded, no intervening change). The `count` parameter
    /// is the frozen `int` (the NEGATIVE intermediate `count -=
    /// nr_pages` — :1524 — is real: 1 - (1 << order) ≤ 0 exits the
    /// loop — the model's i64 mirrors it; the model convention
    /// recorded).
    ///
    /// The round-robin scan (:1509-1513): `pindex - 1` start + the
    /// pre-increment wrap — the first probe IS the requested pindex
    /// (the just-committed list — non-empty under the pass-through →
    /// found immediately). The infinite-loop guard: count > 0 ⟹
    /// pcp->count > 0 ⟹ some list non-empty ⟹ found (the frozen
    /// comment :1494-1497 — the same structure).
    fn free_pcppages_bulk(
        &mut self,
        zone: usize,
        count: i64,
        pindex: usize,
    ) -> Result<(), AllocError> {
        // :1497 — count = min(pcp->count, count).
        let mut count = (self.pcp.count as i64).min(count);
        // :1500 — pindex = pindex - 1 (the frozen int — the i64
        // mirrors the -1 start; the pre-increment wrap below).
        let mut pindex = pindex as i64 - 1;

        while count > 0 {
            // The round-robin list search (:1509-1513).
            let pi;
            loop {
                pindex += 1;
                if pindex > NR_PCP_LISTS as i64 - 1 {
                    pindex = 0;
                }
                let candidate = pindex as usize;
                if !self.pcp.list_empty(candidate) {
                    pi = candidate;
                    break;
                }
            }
            // :1515-1516 — the order from the FOUND list's pindex.
            let order = self.pindex_to_order(pi) as u32;
            let nr_pages = 1usize << order;
            // The inner do-while (:1517-1532).
            loop {
                // list_last_entry (TAIL — :1521) + list_del (:1526):
                let ln = self.pcp.lens[pi];
                debug_assert!(ln > 0, "the round-robin found a non-empty list");
                let page_pfn = self.pcp.lists[pi][ln - 1];
                self.pcp.lens[pi] = ln - 1;
                // :1523 — the mt RE-READ at drain time.
                let mt = self.get_pfnblock_migratetype(page_pfn);
                // :1527-1528 — count -= nr_pages; pcp->count -=
                // nr_pages. The pcp->count invariant: the drained
                // list holds ≥ 1 entry of nr_pages pages; pcp->count
                // spans ALL lists ≥ this list's entries ≥ nr_pages →
                // no underflow (the structural bound — recorded).
                count -= nr_pages as i64;
                self.pcp.count -= nr_pages;
                // :1530 — __free_one_page (the merge core — the alloc-
                // side transcription below; FPI_NONE). The tracepoint
                // (:1531 — unmodeled, recorded).
                self.free_one_page(zone, page_pfn, order, mt)?;
                if count <= 0 || self.pcp.list_empty(pi) {
                    break;
                }
            }
        }
        Ok(())
    }

    /// `nr_pcp_high` (page_alloc.c:2816-2862) — the high watermark
    /// computation (the clamp write-back + the branches).
    ///
    /// The boot pageset reduction: high_min = high_max = 0 → clamp = 0
    /// → the `!high` early return 0 (:3361-3362) — the ONLY reachable
    /// path. The frozen tail (the free_high branch :3364-3367; the
    /// ZONE_RECLAIM_ACTIVE branch :3369-3377 — reclaim unmodeled, D20;
    /// the high_min == high_max return :3379-3380; the ZONE_BELOW_HIGH
    /// / count >= high tail :3382+) is UNREACHABLE — recorded (the
    /// dead-branch convention). The fallback shape = the high_min ==
    /// high_max return (the boot pageset's identity — documented for
    /// the impossible case).
    fn nr_pcp_high(&mut self, batch: usize, free_high: bool) -> usize {
        let _ = (batch, free_high); // the reachable path reads neither.
        // :3357-3359 — high = pcp->high = clamp(pcp->high, high_min,
        // high_max) (the write-back).
        let high = self
            .pcp
            .high
            .clamp(self.pcp.high_min, self.pcp.high_max);
        self.pcp.high = high;
        // :3361-3362 — the boot pageset's path.
        if high == 0 {
            return 0;
        }
        // UNREACHABLE under the boot pageset (clamp([0,0]) = 0 → the
        // early return above) — the recorded tail (above).
        high
    }

    /// `nr_pcp_free` (page_alloc.c:2791-2814) — the drain target count.
    ///
    /// The boot pageset reduction: free_high → `min(count, batch << 5)`
    /// (:3390-3391 — reachable under consecutive high-order frees);
    /// else the "PCP disabled or boot pageset" branch (`high < batch` —
    /// 0 < 1 → return 1 — :3393-3394, the slice's common path). The
    /// frozen tail (min_nr_free/max_nr_free + the free_count clamp
    /// :3396-3405) is UNREACHABLE (high = 0 < batch = 1 — the branch
    /// above returns) — recorded; the fallback shape = min_nr_free
    /// (documented for the impossible case).
    fn nr_pcp_free(&mut self, batch: usize, high: usize, free_high: bool) -> usize {
        // :3390-3391.
        if free_high {
            return self.pcp.count.min(batch << PCP_BATCH_SCALE_MAX);
        }
        // :3393-3394.
        if high < batch {
            return 1;
        }
        // UNREACHABLE under the boot pageset (above) — the recorded
        // tail (above).
        batch
    }

    /// `split_large_buddy` (page_alloc.c:1537-1558) — the pageblock-
    /// order cap + the per-piece mt read + `__free_one_page` (the
    /// alloc-side merge core). The VM_WARN_ON_ONCE family (:1543-1545
    /// — alignment/PageBuddy): debug (DEBUG_VM unset — recorded); the
    /// caller discipline guarantees it (the FreeOnFreePage check —
    /// PageBuddy; the alignment — corpus discipline).
    fn split_large_buddy(
        &mut self,
        zone: usize,
        mut pfn: u64,
        order: u32,
    ) -> Result<(), AllocError> {
        // :1541 — the end BEFORE the cap (the frozen order).
        let end = pfn + (1u64 << order);
        // :1547-1548 — the pageblock-order cap.
        let mut order = order;
        if order > PAGEBLOCK_ORDER {
            order = PAGEBLOCK_ORDER;
        }
        // :1550-1557 — the decomposition (the do-while).
        loop {
            let mt = self.get_pfnblock_migratetype(pfn);
            self.free_one_page(zone, pfn, order, mt)?;
            pfn += 1u64 << order;
            if pfn == end {
                break;
            }
        }
        Ok(())
    }

    /// `__free_one_page` (page_alloc.c:953-1041) — the merge core
    /// against the model's OWNED lists (the D21 runtime owner — the
    /// alloc-side transcription; free.rs's free_one_page is the
    /// free-model representation — the boot path; the same frozen
    /// function, the two representations — the model convention: the
    /// `__` prefix dropped, per the rmqueue_smallest precedent).
    ///
    /// # The merge loop (:975-1024)
    ///
    /// - `account_freepages` (:973 — the NR_FREE_PAGES /
    ///   NR_FREE_CMA_PAGES / nr_free_highatomic vmstat): unmodeled
    ///   (recorded).
    /// - The VM_BUG_ON family (:967-971): debug-only (recorded).
    /// - `compaction_capture` (:979 — task_capc NULL — the boot/
    ///   single-threaded task has no capture control): false (the
    ///   M-B.11b precedent — recorded).
    /// - `find_buddy_page_pfn` (:983 — the output buddy_pfn written
    ///   UNCONDITIONALLY — page_alloc.h:206-207 — BEFORE the
    ///   validation; the model: the assignment precedes the find_listed
    ///   check) + page_is_buddy (:143-163 — PageBuddy/order/zone — the
    ///   model's list scan — [`BuddyAllocModel::find_listed`]).
    /// - The pageblock-order guard (:987-1000): buddy_mt = the CURRENT
    ///   pageblock mt (get_pfnblock_migratetype — NOT the list mt —
    ///   they can differ: the block was inserted at its insertion-time
    ///   mt; the pageblock mt may have moved via steal/
    ///   change_pageblock_range); the mergeability gate (migratetype_
    ///   is_mergeable — mmzone.h:175-178).
    /// - `page_is_guard` (:1005 — DEBUG_PAGEALLOC unset → false; the
    ///   clear_page_guard branch dead — recorded).
    /// - `__del_page_from_free_list` (:1007 — the list_del from the
    ///   buddy's ACTUAL list = the scan-found mt; the VM_WARN_ONCE
    ///   mt-mismatch (:864-866 — debug, unmodeled); page_reported
    ///   (:869-871 — PAGE_REPORTING unset, dead); NR_FREE_PAGES_BLOCKS
    ///   (:875-876 — vmstat, unmodeled)).
    /// - `change_pageblock_range` (:1011-1018 — the buddy type match,
    ///   buddy_mt != migratetype — "an expand() down the line puts the
    ///   sub-blocks on the right freelists").
    /// - The combined block (:1021-1023): `combined_pfn = buddy_pfn &
    ///   pfn`; order++.
    ///
    /// # done_merging (:1026-1037)
    ///
    /// - `set_buddy_order` (:1027): implicit (the list membership IS
    ///   the order — recorded).
    /// - **to_tail** (:1029-1034 — the M-B.12b OBSERVABLE surface):
    ///   FPI_TO_TAIL unset (FPI_NONE — the boot path passed FPI_TO_TAIL
    ///   at :1665 — the free model's push_tail was exact THERE);
    ///   is_shuffle_order — CONFIG_SHUFFLE_PAGE_ALLOC unset → false;
    ///   `buddy_merge_likely` (:902-917 — the model transcription
    ///   below). NOTE: the HEAD-vs-TAIL insertion is observable list
    ///   order — the rmqueue_smallest head selection reads it (the
    ///   M-B.11c-b list-order contract).
    /// - `__add_to_free_list` (:1037 — tail ? list_add_tail : list_add
    ///   — :818-821; the VM_WARN_ONCE mt-mismatch (:812-814 — debug,
    ///   unmodeled); NR_FREE_PAGES_BLOCKS (:827-828 — vmstat,
    ///   unmodeled)): push_tail / add_head.
    /// - `page_reporting_notify_free` (:1040 — PAGE_REPORTING unset,
    ///   dead — recorded).
    fn free_one_page(
        &mut self,
        zone: usize,
        pfn: u64,
        order: u32,
        mt: u8,
    ) -> Result<(), AllocError> {
        let mut pfn = pfn;
        let mut order = order;
        let mut buddy_pfn = 0u64; // :958 init (the loop-never-run case).
        while order < MAX_PAGE_ORDER {
            // compaction_capture — false (recorded above).
            // find_buddy_page_pfn — the output written unconditionally.
            buddy_pfn = pfn ^ (1u64 << order);
            let found_mt = match self.find_listed(zone, order, buddy_pfn) {
                Some(m) => m,
                None => break, // !buddy → done_merging (:984-985).
            };
            // The loop-top buddy_mt init (:977) + the pageblock-order
            // guard (:987-1000).
            let mut buddy_mt = mt;
            if order >= PAGEBLOCK_ORDER {
                buddy_mt = self.get_pfnblock_migratetype(buddy_pfn);
                if mt != buddy_mt
                    && !(migratetype_is_mergeable(mt)
                        && migratetype_is_mergeable(buddy_mt))
                {
                    break; // done_merging (:998-999).
                }
            }
            // page_is_guard — false (recorded above).
            // __del_page_from_free_list — the ACTUAL list (found_mt):
            self.del_pfn(zone, order as usize, found_mt, buddy_pfn)?;
            if buddy_mt != mt {
                // change_pageblock_range (:1011-1018).
                self.change_pageblock_range(buddy_pfn, order, mt)?;
            }
            // The combined block (:1021-1023): combined_pfn =
            // buddy_pfn & pfn; page = page + (combined_pfn - pfn);
            // pfn = combined_pfn; order++.
            let combined_pfn = buddy_pfn & pfn;
            pfn = combined_pfn;
            order += 1;
        }
        // done_merging (:1026-1037) — the to_tail decision + the insert.
        let to_tail = self.buddy_merge_likely(zone, pfn, buddy_pfn, order);
        if to_tail {
            self.push_tail(zone, order as usize, mt as usize, pfn)?;
        } else {
            self.add_head(zone, order as usize, mt as usize, pfn)?;
        }
        Ok(())
    }

    /// `buddy_merge_likely` (page_alloc.c:902-917) — the to_tail
    /// decision: "if this is less than the 2nd largest possible page,
    /// check if the buddy of the next-higher order is free. If it is,
    /// it's possible that pages are being freed that will coalesce
    /// soon. In case, that is happening, add the free page to the tail
    /// of the list so it's less likely to be used soon and more likely
    /// to be merged as a 2-level higher order page".
    ///
    /// The model: `order >= MAX_PAGE_ORDER - 1` → false; else
    /// `higher_pfn = buddy_pfn & pfn`; the check buddy at order+1 =
    /// `higher_pfn ^ (1 << (order + 1))` — the find_buddy_page_pfn
    /// analogue = the list scan ([`BuddyAllocModel::find_listed`] —
    /// the order check rides the list index; the zone check rides the
    /// per-zone scan; higher_pfn is in the merge chain's zone — the
    /// combined blocks are same-zone by the merge loop's scan).
    fn buddy_merge_likely(
        &self,
        zone: usize,
        pfn: u64,
        buddy_pfn: u64,
        order: u32,
    ) -> bool {
        if order >= MAX_PAGE_ORDER - 1 {
            return false;
        }
        let higher_pfn = buddy_pfn & pfn;
        let check_pfn = higher_pfn ^ (1u64 << (order + 1));
        self.find_listed(zone, order + 1, check_pfn).is_some()
    }
}

/// `migratetype_is_mergeable` (mmzone.h:175-178 — mt < MIGRATE_PCPTYPES).
fn migratetype_is_mergeable(mt: u8) -> bool {
    mt < MIGRATE_PCPTYPES
}
