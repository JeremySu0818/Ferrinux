// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13c.1 — the GFP bit constants (design §3.13).
//!
//! The `gfp_t` bit positions + the masks the slab allocation path
//! composes with (`allocate_slab`'s alloc_gfp, the `gfp_allowed_mask`
//! boot restriction). The bit positions are the REFERENCE-CONFIG
//! `enum` in `include/linux/gfp_types.h:26-59` — CONFIG_KASAN_HW_TAGS /
//! CONFIG_LOCKDEP unset → the enum is CONTIGUOUS (no `#ifdef` gaps
//! before `___GFP_LAST_BIT`).
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`).

// ---------------------------------------------------------------------------
// The GFP bit positions (include/linux/gfp_types.h — the reference
// config: KASAN_HW_TAGS/LOCKDEP unset → contiguous).
// ---------------------------------------------------------------------------

/// `___GFP_DMA_BIT` (0) — `__GFP_DMA` = 1 << 0 = 0x1.
pub const GFP_DMA: u32 = 1 << 0;
/// `___GFP_HIGHMEM_BIT` (1) — `__GFP_HIGHMEM` = 1 << 1 = 0x2.
pub const GFP_HIGHMEM: u32 = 1 << 1;
/// `___GFP_DMA32_BIT` (2) — `__GFP_DMA32` = 1 << 2 = 0x4.
pub const GFP_DMA32: u32 = 1 << 2;
/// `___GFP_MOVABLE_BIT` (3) — `__GFP_MOVABLE` = 1 << 3 = 0x8.
pub const GFP_MOVABLE: u32 = 1 << 3;
/// `___GFP_RECLAIMABLE_BIT` (4) — `__GFP_RECLAIMABLE` = 1 << 4 = 0x10.
pub const GFP_RECLAIMABLE: u32 = 1 << 4;
/// `___GFP_HIGH_BIT` (5) — `__GFP_HIGH` = 1 << 5 = 0x20.
pub const GFP_HIGH: u32 = 1 << 5;
/// `___GFP_IO_BIT` (6) — `__GFP_IO` = 1 << 6 = 0x40.
pub const GFP_IO: u32 = 1 << 6;
/// `___GFP_FS_BIT` (7) — `__GFP_FS` = 1 << 7 = 0x80.
pub const GFP_FS: u32 = 1 << 7;
/// `___GFP_ZERO_BIT` (8) — `__GFP_ZERO` = 1 << 8 = 0x100.
pub const GFP_ZERO: u32 = 1 << 8;
// `___GFP_UNUSED_BIT` (9) — 0x200 unused (gfp_types.h:35).
/// `___GFP_DIRECT_RECLAIM_BIT` (10) — `__GFP_DIRECT_RECLAIM` = 0x400.
pub const GFP_DIRECT_RECLAIM: u32 = 1 << 10;
/// `___GFP_KSWAPD_RECLAIM_BIT` (11) — `__GFP_KSWAPD_RECLAIM` = 0x800.
pub const GFP_KSWAPD_RECLAIM: u32 = 1 << 11;
/// `___GFP_WRITE_BIT` (12) — `__GFP_WRITE` = 0x1000.
pub const GFP_WRITE: u32 = 1 << 12;
/// `___GFP_NOWARN_BIT` (13) — `__GFP_NOWARN` = 0x2000.
pub const GFP_NOWARN: u32 = 1 << 13;
/// `___GFP_RETRY_MAYFAIL_BIT` (14) — `__GFP_RETRY_MAYFAIL` = 0x4000.
pub const GFP_RETRY_MAYFAIL: u32 = 1 << 14;
/// `___GFP_NOFAIL_BIT` (15) — `__GFP_NOFAIL` = 0x8000.
pub const GFP_NOFAIL: u32 = 1 << 15;
/// `___GFP_NORETRY_BIT` (16) — `__GFP_NORETRY` = 0x10000.
pub const GFP_NORETRY: u32 = 1 << 16;
/// `___GFP_MEMALLOC_BIT` (17) — `__GFP_MEMALLOC` = 0x20000.
pub const GFP_MEMALLOC: u32 = 1 << 17;
/// `___GFP_COMP_BIT` (18) — `__GFP_COMP` = 1 << 18 = 0x40000 (the
/// compound-page flag — the slab allocation is an order-N compound
/// page; cache.rs re-exports this as the allocflags base).
pub const GFP_COMP: u32 = 1 << 18;
/// `___GFP_NOMEMALLOC_BIT` (19) — `__GFP_NOMEMALLOC` = 0x80000.
pub const GFP_NOMEMALLOC: u32 = 1 << 19;
/// `___GFP_HARDWALL_BIT` (20) — `__GFP_HARDWALL` = 0x100000.
pub const GFP_HARDWALL: u32 = 1 << 20;
/// `___GFP_THISNODE_BIT` (21) — `__GFP_THISNODE` = 0x200000.
pub const GFP_THISNODE: u32 = 1 << 21;
/// `___GFP_ACCOUNT_BIT` (22) — `__GFP_ACCOUNT` = 0x400000 (MEMCG
/// unset for the reference config — never set on the slice's paths).
pub const GFP_ACCOUNT: u32 = 1 << 22;
/// `___GFP_ZEROTAGS_BIT` (23) — `__GFP_ZEROTAGS` = 0x800000.
pub const GFP_ZEROTAGS: u32 = 1 << 23;
// [CONFIG_KASAN_HW_TAGS: ___GFP_SKIP_ZERO/SKIP_KASAN — ABSENT (config
//  unset); CONFIG_LOCKDEP: ___GFP_NOLOCKDEP — ABSENT (config unset).]
/// `___GFP_LAST_BIT` (24) — the bit-count bound.
pub const GFP_LAST_BIT: u32 = 24;

// ---------------------------------------------------------------------------
// The composites + the masks.
// ---------------------------------------------------------------------------

/// `__GFP_RECLAIM` (`include/linux/gfp_types.h:253` —
/// `___GFP_DIRECT_RECLAIM | ___GFP_KSWAPD_RECLAIM` = 0xC00).
pub const GFP_RECLAIM: u32 = GFP_DIRECT_RECLAIM | GFP_KSWAPD_RECLAIM;

/// `__GFP_BITS_MASK` (`include/linux/gfp_types.h:294` —
/// `(1 << __GFP_BITS_SHIFT) - 1` = (1 << 24) - 1 = 0xFFFFFF).
pub const GFP_BITS_MASK: u32 = (1 << GFP_LAST_BIT) - 1;

/// `GFP_BOOT_MASK` (`mm/internal.h:153` — `__GFP_BITS_MASK &
/// ~(__GFP_RECLAIM | __GFP_IO | __GFP_FS)` = 0xFFF33F): the
/// early-boot restriction on `gfp_allowed_mask`.
pub const GFP_BOOT_MASK: u32 = GFP_BITS_MASK & !(GFP_RECLAIM | GFP_IO | GFP_FS);

/// The `gfp_allowed_mask` value DURING THE SLICE'S SLUB-INIT WINDOW.
/// The variable (`mm/page_alloc.c:210` —
/// `gfp_t gfp_allowed_mask __read_mostly = GFP_BOOT_MASK;`) starts at
/// GFP_BOOT_MASK and is only opened to `__GFP_BITS_MASK` at
/// `kernel_init_freeable` (`init/main.c:1662`) — AFTER the whole slab
/// init (mm_core_init main.c:1062 → mm_init → kmem_cache_init
/// mm_init.c:2670) + the consumer-cache creation. So
/// `flags &= gfp_allowed_mask` (allocate_slab / new_slab /
/// slab_pre_alloc_hook) masks the RECLAIM/IO/FS bits out of the
/// caller gfp during the slice's window. RECORDED: a slice extension
/// past kernel_init_freeable revisits this (the runtime-allocation
/// era).
pub const GFP_ALLOWED_MASK_BOOT: u32 = GFP_BOOT_MASK;
