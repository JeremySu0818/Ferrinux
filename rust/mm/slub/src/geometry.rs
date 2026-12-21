// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13b — the SLUB slab geometry core (design §3.12).
//!
//! The slab order-selection core: the object/slab geometry helpers,
//! the `kmem_cache_order_objects` pack, and the order search
//! (`calc_slab_order` / `calculate_order`). The geometry is the
//! FOUNDATION the cache init + the slab allocation build on (the
//! order selection feeds `allocate_slab` → `alloc_slab_page` →
//! buddy).
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`):
//! `mm/slub.c`, `mm/slab.h`, `include/linux/mmzone.h`,
//! `include/asm-generic/getorder.h`, `include/linux/bitops.h`.

// ---------------------------------------------------------------------------
// The page / slab constants.
// ---------------------------------------------------------------------------

/// `PAGE_SHIFT` — 12 (4 KiB pages; the x86_64 baseline
/// `arch/x86/include/asm/page_types.h` — `PAGE_SHIFT` 12).
pub const PAGE_SHIFT: u32 = 12;

/// `PAGE_SIZE` — 4096 (`1 << PAGE_SHIFT`).
pub const PAGE_SIZE: u32 = 1 << PAGE_SHIFT;

/// `MAX_PAGE_ORDER` — 10 (`include/linux/mmzone.h:31` — the
/// non-`CONFIG_ARCH_FORCE_MAX_ORDER` path; the reference defconfig
/// does not set `CONFIG_ARCH_FORCE_MAX_ORDER`). The buddy crate's
/// `MAX_PAGE_ORDER` (free.rs:55) is the same value.
pub const MAX_PAGE_ORDER: u32 = 10;

/// `MAX_OBJS_PER_PAGE` — 32767 (`mm/slub.c:311` — "since slab.objects
/// is u15").
pub const MAX_OBJS_PER_PAGE: u32 = 32767;

/// `OO_SHIFT` — 16 (`mm/slub.c:309`). The `kmem_cache_order_objects`
/// pack: the order in the high bits, the object count in the low 16.
pub const OO_SHIFT: u32 = 16;

/// `OO_MASK` — `(1 << OO_SHIFT) - 1` = 0xFFFF (`mm/slub.c:310`).
pub const OO_MASK: u32 = (1 << OO_SHIFT) - 1;

/// `ENOSYS` — 38 (`include/uapi/asm-generic/errno-base.h`); the
/// `calculate_order` failure sentinel (`-ENOSYS`).
pub const ENOSYS: i32 = 38;

// ---------------------------------------------------------------------------
// The bit helpers.
// ---------------------------------------------------------------------------

/// `fls` — find last set (bit position, 1-based; 0 for x == 0).
/// `include/linux/bitops.h` — `fls(unsigned int x)`: the position of
/// the most-significant set bit. `fls(0) = 0`, `fls(1) = 1`,
/// `fls(4) = 3`, `fls(5) = 3`, `fls(nr_cpu_ids)` in
/// `calculate_order`.
pub const fn fls(x: u32) -> u32 {
    if x == 0 {
        0
    } else {
        32 - x.leading_zeros()
    }
}

/// `fls64` — the 64-bit `fls` (`include/linux/bitops.h` —
/// `fls64(unsigned long x)`); used by `get_order`'s non-constant path.
pub const fn fls64(x: u64) -> u32 {
    if x == 0 {
        0
    } else {
        64 - x.leading_zeros()
    }
}

/// `get_order(size)` (`include/asm-generic/getorder.h` — the
/// non-constant path, the one `calculate_order`/`allocate_slab` hit
/// at runtime): `size--; size >>= PAGE_SHIFT; return fls64(size)`.
///
/// `get_order(0)` is UNDEFINED (the baseline's `calculate_order`
/// comment: "min_objects can't be 0 because get_order(0) is
/// undefined") — the `size - 1` would wrap. This mirror takes the
/// `u64` size and computes `(size - 1) >> PAGE_SHIFT` then `fls64`;
/// a `size == 0` caller is a baseline-undefined case (the geometry
/// inputs guarantee size >= 1). Returns the order such that
/// `PAGE_SIZE << order >= size` (e.g. get_order(4096) = 0,
/// get_order(4097) = 1, get_order(8192) = 1, get_order(8193) = 2).
pub const fn get_order(size: u64) -> i32 {
    // The baseline's non-constant path: size--; size >>= PAGE_SHIFT;
    // fls64(size). The wrapping_sub mirrors the C `size--` on
    // unsigned long (the size >= 1 invariant makes it well-defined).
    let s = size.wrapping_sub(1) >> PAGE_SHIFT;
    fls64(s) as i32
}

/// `order_objects(order, size)` (`mm/slub.c:607`):
/// `((unsigned int)PAGE_SIZE << order) / size` — the object count
/// that fits in a `2^order`-page slab.
pub const fn order_objects(order: u32, size: u32) -> u32 {
    (PAGE_SIZE << order) / size
}

// ---------------------------------------------------------------------------
// The kmem_cache_order_objects pack.
// ---------------------------------------------------------------------------

/// `struct kmem_cache_order_objects` (`mm/slab.h` — the order/object
/// pack): `x = (order << OO_SHIFT) + order_objects(order, size)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KmemCacheOrderObjects {
    /// The packed value (`mm/slub.c:612-620` — `oo_make`).
    pub x: u32,
}

impl KmemCacheOrderObjects {
    /// `oo_make(order, size)` (`mm/slub.c:612`).
    pub const fn oo_make(order: u32, size: u32) -> Self {
        Self {
            x: (order << OO_SHIFT) + order_objects(order, size),
        }
    }

    /// `oo_order(x)` (`mm/slub.c:622`) — `x.x >> OO_SHIFT`.
    pub const fn oo_order(&self) -> u32 {
        self.x >> OO_SHIFT
    }

    /// `oo_objects(x)` (`mm/slub.c:627`) — `x.x & OO_MASK`.
    pub const fn oo_objects(&self) -> u32 {
        self.x & OO_MASK
    }
}

// ---------------------------------------------------------------------------
// The order search.
// ---------------------------------------------------------------------------

/// `calc_slab_order(size, min_order, max_order, fract_leftover)`
/// (`mm/slub.c:7692`): the SMALLEST `order` in `[min_order,
/// max_order]` whose fractional waste `rem = slab_size % size`
/// satisfies `rem <= slab_size / fract_leftover`. Returns `max_order`
/// plus one if no order in the range satisfies (the caller's
/// `order <= slub_max_order` check then fails → the fraction loop
/// retries with a larger `fract_leftover`).
///
/// The baseline casts `slab_size` to `unsigned int` (`(unsigned int)
/// PAGE_SIZE << order`) — for order <= MAX_PAGE_ORDER (10) the slab
/// size (4096 << 10 = 4 MiB) fits u32. `fract_leftover` is the
/// fraction denominator (16, 8, 4, 2 — the waste-acceptance loop).
pub const fn calc_slab_order(
    size: u32,
    min_order: u32,
    max_order: u32,
    fract_leftover: u32,
) -> u32 {
    let mut order = min_order;
    while order <= max_order {
        let slab_size = PAGE_SIZE << order;
        let rem = slab_size % size;
        if rem <= slab_size / fract_leftover {
            break;
        }
        order += 1;
    }
    order
}

/// The `calculate_order` config (the tunables + the CPU count — the
/// runtime state `calculate_order` reads).
///
/// - `min_order`: `slub_min_order` (`mm/slub.c:7662` — 0 default).
/// - `max_order`: `slub_max_order` (`mm/slub.c:7663` —
///   `PAGE_ALLOC_COSTLY_ORDER` 3; `SLUB_TINY` unset).
/// - `min_objects`: `slub_min_objects` (`mm/slub.c:7665` — 0 default;
///   0 → computed from the CPU count).
/// - `nr_present_cpus`: `num_present_cpus()` (`mm/slub.c:7730`).
/// - `nr_cpu_ids`: `nr_cpu_ids` (`mm/slub.c:7732` — the fallback when
///   `nr_present_cpus <= 1`).
#[derive(Clone, Copy, Debug)]
pub struct OrderConfig {
    /// `slub_min_order` (0 default).
    pub min_order: u32,
    /// `slub_max_order` (PAGE_ALLOC_COSTLY_ORDER 3).
    pub max_order: u32,
    /// `slub_min_objects` (0 → computed).
    pub min_objects: u32,
    /// `num_present_cpus()`.
    pub nr_present_cpus: u32,
    /// `nr_cpu_ids`.
    pub nr_cpu_ids: u32,
}

/// `calculate_order(size)` (`mm/slub.c:7712`) — the slab order
/// selection. Returns the order (>= 0) or `-ENOSYS` (-38) if the
/// size cannot be placed within `MAX_PAGE_ORDER`.
///
/// The baseline flow (cited):
/// 1. `min_objects = slub_min_objects`; if 0: `nr_cpus =
///    num_present_cpus(); if (nr_cpus <= 1) nr_cpus = nr_cpu_ids;
///    min_objects = 4 * (fls(nr_cpus) + 1)` (:7719-7734).
/// 2. `max_objects = max(order_objects(slub_max_order, size), 1)`
///    (:7736); `min_objects = min(min_objects, max_objects)` (:7737).
/// 3. `min_order = max(slub_min_order, get_order(min_objects * size))`
///    (:7739-7740).
/// 4. `if (order_objects(min_order, size) > MAX_OBJS_PER_PAGE) return
///    get_order(size * MAX_OBJS_PER_PAGE) - 1` (:7741-7742).
/// 5. the waste-acceptance loop: `for (fraction = 16; fraction > 1;
///    fraction /= 2) { order = calc_slab_order(size, min_order,
///    slub_max_order, fraction); if (order <= slub_max_order) return
///    order; }` (:7759-7764).
/// 6. fallback: `order = get_order(size); if (order <= MAX_PAGE_ORDER)
///    return order; return -ENOSYS` (:7769-7772).
///
/// TYPE FAITHFULNESS: the baseline uses `unsigned int` (u32) for
/// size/order/objects/min_objects and `unsigned long` (u64) for
/// `get_order`'s argument. The `min_objects * size` / `size *
/// MAX_OBJS_PER_PAGE` products are u32 (the baseline's `unsigned
/// int` arithmetic) — for the object sizes the caches use (the
/// geometry inputs, <= a few KiB) the products fit u32; the
/// `get_order(...)` call widens to u64. The wrapping semantics match
/// the C unsigned arithmetic for the in-range inputs.
pub fn calculate_order(size: u32, cfg: &OrderConfig) -> i32 {
    // 1. min_objects (slub_min_objects or the CPU-derived default).
    let mut min_objects = cfg.min_objects;
    if min_objects == 0 {
        let mut nr_cpus = cfg.nr_present_cpus;
        if nr_cpus <= 1 {
            nr_cpus = cfg.nr_cpu_ids;
        }
        min_objects = 4 * (fls(nr_cpus) + 1);
    }
    // 2. max_objects + the min clamp.
    let max_objects = order_objects(cfg.max_order, size).max(1);
    min_objects = min_objects.min(max_objects);
    // 3. min_order = max(slub_min_order, get_order(min_objects * size)).
    //    The product is u32 (the baseline's unsigned int arithmetic);
    //    get_order widens to u64. The baseline's max_t(unsigned int,
    //    ...) casts get_order's int result to unsigned int (get_order
    //    >= 0 for size >= 1 — the geometry invariant).
    let min_order = cfg
        .min_order
        .max(get_order((min_objects * size) as u64) as u32);
    // 4. the MAX_OBJS_PER_PAGE guard.
    if order_objects(min_order, size) > MAX_OBJS_PER_PAGE {
        return get_order((size as u64) * MAX_OBJS_PER_PAGE as u64) - 1;
    }
    // 5. the waste-acceptance loop (fraction 16, 8, 4, 2).
    let mut fraction = 16u32;
    while fraction > 1 {
        let order = calc_slab_order(size, min_order, cfg.max_order, fraction);
        if order <= cfg.max_order {
            return order as i32;
        }
        fraction /= 2;
    }
    // 6. the fallback.
    let order = get_order(size as u64);
    if (order as u32) <= MAX_PAGE_ORDER {
        return order;
    }
    -ENOSYS
}
