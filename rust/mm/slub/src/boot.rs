// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13b — the boot-cache creation geometry (design §3.12).
//!
//! `calculate_alignment` (the object-alignment computation — the
//! HWCACHE_ALIGN cache-line logic + the arch minimums), the arch align
//! constants, and `create_boot_cache` (the bootstrap-cache creation —
//! the align floor + the `do_kmem_cache_create` geometry path). The
//! boot-cache SIZE/FLAGS inputs (the reference-binary disassembly
//! facts) are pinned in the tests +
//! `docs/evidence/mb13b-boot-cache-geometry-20261217/`.
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`).

use crate::cache::{
    align_up, calculate_sizes, KmemCache, KmemCacheArgs, SlabFlags, SIZEOF_VOID_P,
    SLAB_HWCACHE_ALIGN, SLAB_KMALLOC,
};
use crate::geometry::OrderConfig;
use crate::init::cache_line_size;

// ---------------------------------------------------------------------------
// The arch alignment constants (include/linux/slab.h).
// ---------------------------------------------------------------------------

/// `ARCH_SLAB_MINALIGN` (`include/linux/slab.h:633-634` — the generic
/// default `__alignof__(unsigned long long)` = 8). x86 defines no
/// override (verified: no `ARCH_SLAB_MINALIGN` in arch/x86 — the arch
/// header path is unused).
pub const ARCH_SLAB_MINALIGN: u32 = 8;

/// `arch_slab_minalign()` (`include/linux/slab.h:643-646` — returns
/// `ARCH_SLAB_MINALIGN`; x86 takes the non-`ARCH_SLAB_MINALIGN`-function
/// path — no runtime arch override).
pub const fn arch_slab_minalign() -> u32 {
    ARCH_SLAB_MINALIGN
}

/// `ARCH_KMALLOC_MINALIGN` (`include/linux/slab.h:610-627` — x86
/// defines neither `ARCH_HAS_DMA_MINALIGN` nor `ARCH_DMA_MINALIGN`
/// (verified) → the generic `__alignof__(unsigned long long)` = 8).
/// The `create_boot_cache` align floor + the kmalloc-caches guarantee.
pub const ARCH_KMALLOC_MINALIGN: u32 = 8;

/// `EINVAL` (`include/uapi/asm-generic/errno-base.h` — 22): the
/// `do_kmem_cache_create` initial error (`mm/slub.c:8817`), reported by
/// `create_boot_cache`'s panic when `calculate_sizes` fails.
pub const EINVAL: i32 = 22;

// ---------------------------------------------------------------------------
// calculate_alignment (mm/slab_common.c:128-150).
// ---------------------------------------------------------------------------

/// `calculate_alignment(flags, align, size)`
/// (`mm/slab_common.c:128-150`) — the effective object alignment.
///
/// ```c
/// if (flags & SLAB_HWCACHE_ALIGN) {
///         unsigned int ralign;
///
///         ralign = cache_line_size();
///         while (size <= ralign / 2)
///                 ralign /= 2;
///         align = max(align, ralign);
/// }
///
/// align = max(align, arch_slab_minalign());
///
/// return ALIGN(align, sizeof(void *));
/// ```
///
/// The hardware cache alignment cannot override a larger specified
/// alignment (the comment's "If that is greater then use it"); the
/// ralign loop halves the cache line while the object is at most half
/// of it (the alignment cannot exceed what the object can make use
/// of). The result is floored at `arch_slab_minalign()` (8) and rounded
/// up to the word size (8).
///
/// NOTE: the baseline's `while (size <= ralign / 2)` loop does not
/// terminate for `size == 0` (ralign reaches 0 and `size <= 0` stays
/// true) — mirrored faithfully; the callers guarantee `size >= 8` (the
/// kmalloc bucket sizes >= KMALLOC_MIN_SIZE 8; the boot-cache struct
/// sizes 64/200), so the case is unreachable.
pub fn calculate_alignment(flags: SlabFlags, align: u32, size: u32) -> u32 {
    let mut align = align;
    if flags & SLAB_HWCACHE_ALIGN != 0 {
        let mut ralign = cache_line_size();
        while size <= ralign / 2 {
            ralign /= 2;
        }
        align = align.max(ralign);
    }
    align = align.max(arch_slab_minalign());
    align_up(align, SIZEOF_VOID_P)
}

// ---------------------------------------------------------------------------
// create_boot_cache (mm/slab_common.c:711-740).
// ---------------------------------------------------------------------------

/// `create_boot_cache(s, name, size, flags, order_cfg)`
/// (`mm/slab_common.c:711-740`) — create a cache during boot, when no
/// slab services are available yet. Operates on the already-allocated
/// cache descriptor `s` (the baseline's callers pass the static
/// `__initdata` boot structs — kmem_cache_init — or a
/// `kmem_cache_zalloc`'ed descriptor — create_kmalloc_cache).
///
/// The baseline flow (cited):
///
/// 1. `align = ARCH_KMALLOC_MINALIGN` (8); if `SLAB_KMALLOC`:
///    `align = max(align, 1U << (ffs(size) - 1))` (:716-725 — the
///    kmalloc guarantee: at least the largest power-of-two divisor of
///    the size; for power-of-two sizes, the size itself).
/// 2. `kmem_args.align = calculate_alignment(flags, align, size)`
///    (:726). The `#ifdef CONFIG_HARDENED_USERCOPY` useroffset/usersize
///    (:728-731): CONFIG_HARDENED_USERCOPY unset for the reference
///    config → inert (the mirror drops the parameters).
/// 3. `do_kmem_cache_create(s, name, size, &kmem_args, flags)` (:733) —
///    the GEOMETRY path only (slub.c:8815-8864): `s->name`,
///    `s->size = s->object_size = size`, `s->flags`
///    (= `kmem_cache_flags(flags, name)` — the identity for the
///    reference config: slub_debug 0 + no slub_debug_string,
///    slub.c:1982-2050), `s->align = args->align`,
///    `s->ctor = args->ctor` (None — create_boot_cache leaves it),
///    then `calculate_sizes`. The remaining parts (`disable_higher_order_debug`
///    — 0 without a slub_debug= cmdline; `system_has_freelist_aba`;
///    `min_partial`; `alloc_percpu(cpu_sheaves)`; the node init; sysfs)
///    are M-B.13c / out of slice.
/// 4. on failure: `panic("Creation of kmalloc slab %s size=%u failed.
///    Reason %d\n", name, size, err)` (:734-736) — err = -EINVAL (the
///    `do_kmem_cache_create` initial value on the `calculate_sizes`
///    failure path; the -ENOMEM/sheaf paths are M-B.13c).
/// 5. `s->refcount = -1` (:738 — "Exempt from merging for now"):
///    refcount is OUT OF SLICE (the cache-descriptor decision).
///
/// `order_cfg` threads the slub tunables the baseline's
/// `calculate_order` reads from the globals (the mirror's
/// [`calculate_sizes`] convention).
pub fn create_boot_cache(
    s: &mut KmemCache,
    name: &'static str,
    size: u32,
    flags: SlabFlags,
    order_cfg: &OrderConfig,
) {
    // 1. the align floor (slab_common.c:716-725).
    let mut align = ARCH_KMALLOC_MINALIGN;
    if flags & SLAB_KMALLOC != 0 && size != 0 {
        // ffs(size) - 1 = trailing_zeros(size). The baseline's callers
        // guarantee size != 0 (C ffs(0) = 0 would make
        // `1U << (0 - 1)` undefined — unreachable: the boot-cache struct
        // sizes and the kmalloc bucket sizes are nonzero).
        align = align.max(1u32 << size.trailing_zeros());
    }

    // 2. the effective alignment (slab_common.c:726).
    let mut args = KmemCacheArgs::new();
    args.align = calculate_alignment(flags, align, size);

    // 3. do_kmem_cache_create — the geometry path (slub.c:8815-8835).
    s.name = name;
    s.size = size;
    s.object_size = size;
    // kmem_cache_flags(flags, name) (slub.c:1982-2050) is the IDENTITY
    // for the reference config: slub_debug = 0 (slub.c:1016-1020 —
    // DEBUG_DEFAULT_FLAGS only under CONFIG_SLUB_DEBUG_ON, unset; no
    // slub_debug= cmdline) + slub_debug_string = NULL → the parse loop
    // is skipped → `flags | 0`.
    s.flags = flags;
    // s->ctor = args->ctor (slub.c:8829): create_boot_cache leaves ctor
    // None; KmemCache has no ctor field (out of slice).
    s.align = args.align;

    if calculate_sizes(&args, s, order_cfg) == 0 {
        // 4. the failure panic (slab_common.c:734-736): err = -EINVAL
        //    (the do_kmem_cache_create initial value, slub.c:8817).
        panic!(
            "Creation of kmalloc slab {} size={} failed. Reason {}\n",
            name, size, -EINVAL
        );
    }

    // 5. s->refcount = -1 (slab_common.c:739 — "Exempt from merging for
    //    now"). M-B.13f.2: the merge/lifetime counter. The bootstrap
    //    copy propagates it to kmem_cache/kmem_cache_node (both keep -1
    //    — unmergeable); create_kmalloc_cache overrides to 1 (the kmalloc
    //    path sets it explicitly after the geometry).
    s.refcount = -1;
}
