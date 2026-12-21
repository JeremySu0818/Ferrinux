// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13c.1 — the GFP bit-constant pins (design §3.13). Hand-derived
//! from the frozen baseline (v7.3.9 `d88db0afbbce`): the `enum` in
//! `include/linux/gfp_types.h:26-59` (the reference config —
//! CONFIG_KASAN_HW_TAGS/CONFIG_LOCKDEP unset → the enum is CONTIGUOUS)
//! + the composites/masks (`gfp_types.h:253/294`, `mm/internal.h:153`,
//!   `mm/page_alloc.c:210`, `init/main.c:1662`).

use slub::gfp;

// --- G1: the bit positions (the reference-config contiguous enum). ---

#[test]
fn g1_gfp_bit_positions() {
    // gfp_types.h:26-59 — ___GFP_*_BIT positions 0..23 (the KASAN_
    // HW_TAGS SKIP_ZERO/SKIP_KASAN + the LOCKDEP NOLOCKDEP members
    // ABSENT — configs unset → contiguous).
    assert_eq!(gfp::GFP_DMA, 0x1); // bit 0
    assert_eq!(gfp::GFP_HIGHMEM, 0x2); // bit 1
    assert_eq!(gfp::GFP_DMA32, 0x4); // bit 2
    assert_eq!(gfp::GFP_MOVABLE, 0x8); // bit 3
    assert_eq!(gfp::GFP_RECLAIMABLE, 0x10); // bit 4
    assert_eq!(gfp::GFP_HIGH, 0x20); // bit 5
    assert_eq!(gfp::GFP_IO, 0x40); // bit 6
    assert_eq!(gfp::GFP_FS, 0x80); // bit 7
    assert_eq!(gfp::GFP_ZERO, 0x100); // bit 8
                                      // bit 9 — ___GFP_UNUSED (0x200 unused).
    assert_eq!(gfp::GFP_DIRECT_RECLAIM, 0x400); // bit 10
    assert_eq!(gfp::GFP_KSWAPD_RECLAIM, 0x800); // bit 11
    assert_eq!(gfp::GFP_WRITE, 0x1000); // bit 12
    assert_eq!(gfp::GFP_NOWARN, 0x2000); // bit 13
    assert_eq!(gfp::GFP_RETRY_MAYFAIL, 0x4000); // bit 14
    assert_eq!(gfp::GFP_NOFAIL, 0x8000); // bit 15
    assert_eq!(gfp::GFP_NORETRY, 0x10000); // bit 16
    assert_eq!(gfp::GFP_MEMALLOC, 0x20000); // bit 17
    assert_eq!(gfp::GFP_COMP, 0x40000); // bit 18
    assert_eq!(gfp::GFP_NOMEMALLOC, 0x80000); // bit 19
    assert_eq!(gfp::GFP_HARDWALL, 0x100000); // bit 20
    assert_eq!(gfp::GFP_THISNODE, 0x200000); // bit 21
    assert_eq!(gfp::GFP_ACCOUNT, 0x400000); // bit 22
    assert_eq!(gfp::GFP_ZEROTAGS, 0x800000); // bit 23
    assert_eq!(gfp::GFP_LAST_BIT, 24);
}

// --- G2: the composites + the masks + the boot-window mask. ---

#[test]
fn g2_gfp_composites() {
    // gfp_types.h:253 — __GFP_RECLAIM = DIRECT | KSWAPD = 0x400|0x800.
    assert_eq!(gfp::GFP_RECLAIM, 0xC00);
    // gfp_types.h:294 — __GFP_BITS_MASK = (1 << 24) - 1.
    assert_eq!(gfp::GFP_BITS_MASK, 0xFFFFFF);
    // mm/internal.h:153 — GFP_BOOT_MASK = BITS_MASK & ~(RECLAIM|IO|FS)
    // = 0xFFFFFF & ~0xCC0 = 0xFFF33F.
    assert_eq!(gfp::GFP_BOOT_MASK, 0xFFF33F);
    // The RECLAIM/IO/FS bits are exactly the ones cleared.
    assert_eq!(gfp::GFP_BOOT_MASK & gfp::GFP_RECLAIM, 0);
    assert_eq!(gfp::GFP_BOOT_MASK & gfp::GFP_IO, 0);
    assert_eq!(gfp::GFP_BOOT_MASK & gfp::GFP_FS, 0);
    // The non-masked bits survive.
    assert_eq!(gfp::GFP_BOOT_MASK & gfp::GFP_COMP, gfp::GFP_COMP);
    assert_eq!(gfp::GFP_BOOT_MASK & gfp::GFP_NOWARN, gfp::GFP_NOWARN);
    assert_eq!(gfp::GFP_BOOT_MASK & gfp::GFP_HIGH, gfp::GFP_HIGH);
    // page_alloc.c:210 — gfp_allowed_mask INIT = GFP_BOOT_MASK; the
    // slice's init window (mm_core_init → mm_init → kmem_cache_init,
    // main.c:1062/2670 — BEFORE kernel_init_freeable main.c:1662 opens
    // it to __GFP_BITS_MASK).
    assert_eq!(gfp::GFP_ALLOWED_MASK_BOOT, gfp::GFP_BOOT_MASK);
    // The cache re-exports (the single source — gfp.rs).
    assert_eq!(slub::cache::GFP_COMP, gfp::GFP_COMP);
    assert_eq!(slub::cache::GFP_DMA, gfp::GFP_DMA);
    assert_eq!(slub::cache::GFP_DMA32, gfp::GFP_DMA32);
    assert_eq!(slub::cache::GFP_RECLAIMABLE, gfp::GFP_RECLAIMABLE);
}
