// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13b — the SLUB init-chain geometry + the "SLUB:" banner
//! (design §3.12).
//!
//! The cache-line size (`cache_line_size` — the HWCACHE_ALIGN + the
//! banner's HWalign field), the slub order/objects tunables (the
//! reference-config defaults `calculate_order` + the banner read), and
//! the "SLUB:" banner (`kmem_cache_init`'s `pr_info` — THE first
//! observable, the payload differential target).
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`).

use core::fmt::Write;

// ---------------------------------------------------------------------------
// The cache line (arch/x86/include/asm/cache.h).
// ---------------------------------------------------------------------------

/// `L1_CACHE_SHIFT` (`arch/x86/include/asm/cache.h:8` —
/// `CONFIG_X86_L1_CACHE_SHIFT`). The reference defconfig pins
/// `CONFIG_X86_L1_CACHE_SHIFT=6` → 64-byte lines.
pub const L1_CACHE_SHIFT: u32 = 6;

/// `L1_CACHE_BYTES` (`arch/x86/include/asm/cache.h:9` — `1 <<
/// L1_CACHE_SHIFT` = 64).
pub const L1_CACHE_BYTES: u32 = 1 << L1_CACHE_SHIFT;

/// `cache_line_size()` (`include/linux/cache.h:104` — `L1_CACHE_BYTES`).
/// The hardware cache line size: the HWCACHE_ALIGN object alignment +
/// the banner's `HWalign=%d` field.
pub const fn cache_line_size() -> u32 {
    L1_CACHE_BYTES
}

// ---------------------------------------------------------------------------
// The slub tunables (the reference-config defaults).
// ---------------------------------------------------------------------------

/// `PAGE_ALLOC_COSTLY_ORDER` (`include/linux/mmzone.h:63` — 3). The
/// `slub_max_order` default (SLUB_TINY unset →
/// `IS_ENABLED(CONFIG_SLUB_TINY) ? 1 : PAGE_ALLOC_COSTLY_ORDER` = 3).
pub const PAGE_ALLOC_COSTLY_ORDER: u32 = 3;

/// `slub_min_order` (`mm/slub.c:7662` — `static unsigned int
/// slub_min_order;` = 0 default; the `slab_min_order=`/`slub_min_order=`
/// cmdline can raise it, but the reference boot passes none).
pub const SLUB_MIN_ORDER: u32 = 0;

/// `slub_max_order` (`mm/slub.c:7663-7664` — `IS_ENABLED(CONFIG_SLUB_TINY)
/// ? 1 : PAGE_ALLOC_COSTLY_ORDER`; SLUB_TINY unset → 3).
pub const SLUB_MAX_ORDER: u32 = PAGE_ALLOC_COSTLY_ORDER;

/// `slub_min_objects` (`mm/slub.c:7665` — `static unsigned int
/// slub_min_objects;` = 0 default; 0 → `calculate_order` computes it
/// from the CPU count).
pub const SLUB_MIN_OBJECTS: u32 = 0;

// ---------------------------------------------------------------------------
// The "SLUB:" banner.
// ---------------------------------------------------------------------------

/// The "SLUB:" banner (`mm/slub.c:8799-8802` — `kmem_cache_init`'s
/// `pr_info`):
///
/// ```text
/// pr_info("SLUB: HWalign=%d, Order=%u-%u, MinObjects=%u, CPUs=%u, Nodes=%u\n",
///         cache_line_size(), slub_min_order, slub_max_order,
///         slub_min_objects, nr_cpu_ids, nr_node_ids);
/// ```
///
/// THE first observable (the reference golden: `[ 0.079371] SLUB:
/// HWalign=64, Order=0-3, MinObjects=0, CPUs=4, Nodes=1`). The inputs:
/// `cache_line_size()` 64 (L1_CACHE_BYTES), `slub_min_order` 0,
/// `slub_max_order` 3, `slub_min_objects` 0, `nr_cpu_ids` 4 (the
/// harness smp=4), `nr_node_ids` 1 (single node).
///
/// Writes the message CONTENT to `w` (the printk time prefix + the log
/// level + the console's CR-before-LF are the payload/console layer's
/// job, M-B.13e — the baseline `pr_info` format's trailing `\n` is the
/// console's line terminator, not part of the message content here).
pub fn write_slub_banner<W: Write>(
    w: &mut W,
    hwalign: u32,
    min_order: u32,
    max_order: u32,
    min_objects: u32,
    cpus: u32,
    nodes: u32,
) -> core::fmt::Result {
    write!(
        w,
        "SLUB: HWalign={}, Order={}-{}, MinObjects={}, CPUs={}, Nodes={}",
        hwalign, min_order, max_order, min_objects, cpus, nodes
    )
}

/// The reference-boot banner inputs as a convenience tuple —
/// `(hwalign, min_order, max_order, min_objects)` for the reference
/// config (the `nr_cpu_ids`/`nr_node_ids` are the boot/harness inputs,
/// passed separately to [`write_slub_banner`]).
pub const fn slub_banner_tunables() -> (u32, u32, u32, u32) {
    (
        cache_line_size(),
        SLUB_MIN_ORDER,
        SLUB_MAX_ORDER,
        SLUB_MIN_OBJECTS,
    )
}
