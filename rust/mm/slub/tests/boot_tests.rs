// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13b — the boot-cache creation geometry pins (design §3.12).
//!
//! Hand-derived from the frozen baseline (v7.3.9 `d88db0afbbce`):
//! `mm/slab_common.c` (`calculate_alignment` :128-150, `create_boot_cache`
//! :711-740), `include/linux/slab.h` (`ARCH_SLAB_MINALIGN` :633-634,
//! `ARCH_KMALLOC_MINALIGN` :610-627, `arch_slab_minalign` :643-646),
//! `arch/x86/include/asm/cache.h` (cache_line_size 64). The boot-cache
//! SIZE/FLAGS inputs are the reference-binary disassembly facts
//! (`docs/evidence/mb13b-boot-cache-geometry-20261217/`): kmem_cache_init
//! passes size 64 / flags 0x20010 for kmem_cache_node and
//! nr_node_ids*16 + 184 / 0x20010 for kmem_cache (200 for the
//! single-node boot).
//!
//! The `OrderConfig` is the reference boot config (as sizes_tests):
//! slub_min_order 0, slub_max_order 3, slub_min_objects 0, 4 CPUs.

use slub::boot::{
    create_boot_cache, arch_slab_minalign, calculate_alignment,
    ARCH_KMALLOC_MINALIGN, ARCH_SLAB_MINALIGN, EINVAL,
};
use slub::cache::{
    KmemCache, GFP_COMP, SLAB_HWCACHE_ALIGN, SLAB_KMALLOC, SLAB_NO_SHEAVES,
};
use slub::geometry::{KmemCacheOrderObjects, OrderConfig};

/// The reference boot `OrderConfig` (the golden SLUB line inputs).
fn ref_order_cfg() -> OrderConfig {
    OrderConfig {
        min_order: 0,
        max_order: 3,
        min_objects: 0,
        nr_present_cpus: 4,
        nr_cpu_ids: 4,
    }
}

/// A fresh zeroed `KmemCache` — the `kmem_cache_zalloc` starting point
/// (`create_boot_cache` operates on an already-allocated descriptor;
/// the baseline's boot structs are static `__initdata` = zero).
fn fresh_cache() -> KmemCache {
    KmemCache {
        flags: 0,
        object_size: 0,
        size: 0,
        inuse: 0,
        offset: 0,
        align: 0,
        oo: KmemCacheOrderObjects { x: 0 },
        min: KmemCacheOrderObjects { x: 0 },
        allocflags: 0,
        sheaf_capacity: 0,
        min_partial: 0,
        name: "",
        refcount: 0,
        ctor: None,
    }
}

// ===========================================================================
// The arch alignment constants + calculate_alignment (A1-A4).
// ===========================================================================

// --- A1: the arch constants (x86-64, the reference config). ---

#[test]
fn a1_arch_align_constants() {
    // include/linux/slab.h:633-634 — the generic default
    // __alignof__(unsigned long long) = 8; x86 defines no override.
    assert_eq!(ARCH_SLAB_MINALIGN, 8);
    // include/linux/slab.h:643-646 — arch_slab_minalign() returns it.
    assert_eq!(arch_slab_minalign(), 8);
    // include/linux/slab.h:610-627 — x86 defines neither
    // ARCH_HAS_DMA_MINALIGN nor ARCH_DMA_MINALIGN → the generic 8.
    assert_eq!(ARCH_KMALLOC_MINALIGN, 8);
    // include/uapi/asm-generic/errno-base.h — EINVAL = 22.
    assert_eq!(EINVAL, 22);
}

// --- A2: no HWCACHE_ALIGN — max(align, 8) then ALIGN(., 8). ---

#[test]
fn a2_alignment_no_hwcache() {
    // calculate_alignment(0, align, size): the HWCACHE branch is
    // skipped; align = max(align, arch_slab_minalign()=8); return
    // ALIGN(align, 8).
    assert_eq!(calculate_alignment(0, 8, 32), 8);
    assert_eq!(calculate_alignment(0, 4, 32), 8, "max(4, 8) = 8");
    assert_eq!(calculate_alignment(0, 16, 8), 16);
    assert_eq!(calculate_alignment(0, 12, 8), 16, "ALIGN(12, 8) = 16");
    assert_eq!(calculate_alignment(0, 0, 32), 8, "max(0, 8) = 8");
    // The size does not matter without HWCACHE_ALIGN.
    assert_eq!(calculate_alignment(0, 64, 1), 64);
}

// --- A3: HWCACHE_ALIGN — the ralign halving loop. ---

#[test]
fn a3_alignment_hwcache_ralign_loop() {
    // ralign = cache_line_size() = 64; while (size <= ralign / 2)
    // ralign /= 2; align = max(align, ralign).
    // size 64: 64 <= 32? no -> ralign stays 64.
    assert_eq!(calculate_alignment(SLAB_HWCACHE_ALIGN, 8, 64), 64);
    // size 100: 100 <= 32? no -> 64.
    assert_eq!(calculate_alignment(SLAB_HWCACHE_ALIGN, 8, 100), 64);
    // size 32: 32 <= 32 -> 32; 32 <= 16? no -> ralign 32.
    assert_eq!(calculate_alignment(SLAB_HWCACHE_ALIGN, 8, 32), 32);
    // size 16: 16 <= 32 -> 32; 16 <= 16 -> 16; 16 <= 8? no -> 16.
    assert_eq!(calculate_alignment(SLAB_HWCACHE_ALIGN, 8, 16), 16);
    // size 8: 8<=32->32; 8<=16->16; 8<=8->8; 8<=4? no -> ralign 8.
    assert_eq!(calculate_alignment(SLAB_HWCACHE_ALIGN, 8, 8), 8);
    // size 4: 4<=32->32; 4<=16->16; 4<=8->8; 4<=4->4; 4<=2? no ->
    // ralign 4; max(8, 4) = 8 (the arch minalign floor).
    assert_eq!(calculate_alignment(SLAB_HWCACHE_ALIGN, 8, 4), 8);
}

// --- A4: the hardware cache alignment cannot override a larger
// explicit alignment ("If that is greater then use it"). ---

#[test]
fn a4_alignment_hwcache_cannot_override() {
    // size 100: ralign 64 (100 > 32); max(128, 64) = 128.
    assert_eq!(calculate_alignment(SLAB_HWCACHE_ALIGN, 128, 100), 128);
    // align 64, size 32: ralign 32; max(64, 32) = 64.
    assert_eq!(calculate_alignment(SLAB_HWCACHE_ALIGN, 64, 32), 64);
}

// --- A5: the SLAB_KMALLOC align floor (create_boot_cache :722-725 —
// max(ARCH_KMALLOC_MINALIGN, 1 << (ffs(size)-1)) = the largest
// power-of-two divisor), end-to-end through create_boot_cache. ---

#[test]
fn a5_boot_cache_kmalloc_align_floor() {
    let cfg = ref_order_cfg();
    // size 96 (tz 5): max(8, 32) = 32; no HWCACHE -> max(32, 8) = 32.
    let mut c = fresh_cache();
    create_boot_cache(&mut c, "kmalloc-96", 96, SLAB_KMALLOC, &cfg);
    assert_eq!(c.align, 32);
    // size 24 (tz 3): max(8, 8) = 8.
    let mut c = fresh_cache();
    create_boot_cache(&mut c, "k24", 24, SLAB_KMALLOC, &cfg);
    assert_eq!(c.align, 8);
    // size 64 (tz 6): max(8, 64) = 64 (power-of-two size -> itself).
    let mut c = fresh_cache();
    create_boot_cache(&mut c, "k64", 64, SLAB_KMALLOC, &cfg);
    assert_eq!(c.align, 64);
    // size 100 (tz 2): max(8, 4) = 8.
    let mut c = fresh_cache();
    create_boot_cache(&mut c, "k100", 100, SLAB_KMALLOC, &cfg);
    assert_eq!(c.align, 8);
    // WITH HWCACHE_ALIGN — the floor feeds calculate_alignment:
    // size 96: floor 32; ralign: 96 <= 32? no -> 64; max(32, 64) = 64.
    let mut c = fresh_cache();
    create_boot_cache(
        &mut c,
        "kh96",
        96,
        SLAB_KMALLOC | SLAB_HWCACHE_ALIGN,
        &cfg,
    );
    assert_eq!(c.align, 64);
    // size 24: floor 8; ralign: 24 <= 32 -> 32; 24 <= 16? NO (24 > 16)
    // -> stop at 32; max(8, 32) = 32.
    let mut c = fresh_cache();
    create_boot_cache(
        &mut c,
        "kh24",
        24,
        SLAB_KMALLOC | SLAB_HWCACHE_ALIGN,
        &cfg,
    );
    assert_eq!(c.align, 32);
    // size 32: floor 32; ralign: 32<=32->32; 32<=16? no -> 32;
    // max(32, 32) = 32.
    let mut c = fresh_cache();
    create_boot_cache(
        &mut c,
        "kh32",
        32,
        SLAB_KMALLOC | SLAB_HWCACHE_ALIGN,
        &cfg,
    );
    assert_eq!(c.align, 32);
}

// ===========================================================================
// create_boot_cache — the two reference boot caches (B1-B2) + the
// failure panic (B3). The inputs are the reference-binary disassembly
// facts (evidence dir).
// ===========================================================================

// --- B1: the kmem_cache_node boot cache (size 64, flags 0x20010). ---

#[test]
fn b1_boot_cache_kmem_cache_node() {
    let cfg = ref_order_cfg();
    // kmem_cache_init (slub.c:8768-8771): size 64 =
    // sizeof(struct kmem_cache_node) (the disassembly immediate 0x40 +
    // the source cross-check: qspinlock 4 + pad 4 + nr_partial 8 +
    // partial 16 + [SLUB_DEBUG: nr_slabs 8 + total_objects 8 + full
    // 16] = 64); flags 0x20010 = HWCACHE_ALIGN | NO_SHEAVES
    // (NO_OBJ_EXT = __SLAB_FLAG_UNUSED — CONFIG_SLAB_OBJ_EXT unset).
    let mut c = fresh_cache();
    create_boot_cache(
        &mut c,
        "kmem_cache_node",
        64,
        SLAB_HWCACHE_ALIGN | SLAB_NO_SHEAVES,
        &cfg,
    );
    // align: no KMALLOC floor (8); HWCACHE ralign: 64 <= 32? no -> 64;
    // max(8, 64) = 64.
    assert_eq!(c.align, 64);
    // geometry: size = ALIGN(64, 8) = 64; aligned to align 64 -> 64.
    assert_eq!(c.object_size, 64);
    assert_eq!(c.size, 64);
    assert_eq!(c.inuse, 64);
    // freeptr near the middle: ALIGN_DOWN(64/2, 8) = 32.
    assert_eq!(c.offset, 32);
    // order 0: min_objects = 4*(fls(4)+1) = 16; min_order =
    // get_order(16*64=1024) = 0; fraction-16 waste 4096 % 64 = 0 <=
    // 4096/16 = 256 -> order 0.
    assert_eq!(c.oo.oo_order(), 0);
    assert_eq!(c.oo.oo_objects(), 64, "4096 / 64");
    assert_eq!(c.min.oo_order(), 0);
    assert_eq!(c.min.oo_objects(), 64);
    // SLAB_NO_SHEAVES -> sheaf 0; no DMA/DMA32/RECLAIM bits -> GFP_COMP.
    assert_eq!(c.sheaf_capacity, 0);
    assert_eq!(c.allocflags, GFP_COMP);
    assert_eq!(c.name, "kmem_cache_node");
    assert_eq!(c.flags, 0x20010, "the disassembly flags immediate");
}

// --- B2: the kmem_cache boot cache (size 200 = 1*16 + 184, flags
// 0x20010). ---

#[test]
fn b2_boot_cache_kmem_cache() {
    let cfg = ref_order_cfg();
    // kmem_cache_init (slub.c:8778-8781): size = offsetof(struct
    // kmem_cache, per_node) + nr_node_ids * sizeof(struct
    // kmem_cache_per_node_ptrs) = 184 + 1*16 = 200 (the disassembly:
    // add $0xb8 + shl $0x4 of nr_node_ids; per_node_ptrs = two
    // pointers barn+node, mm/slab.h:232-235 = 16). Flags 0x20010.
    let mut c = fresh_cache();
    create_boot_cache(
        &mut c,
        "kmem_cache",
        200,
        SLAB_HWCACHE_ALIGN | SLAB_NO_SHEAVES,
        &cfg,
    );
    // align: HWCACHE ralign: 200 <= 32? no -> 64; max(8, 64) = 64.
    assert_eq!(c.align, 64);
    // geometry: size = ALIGN(200, 8) = 200; aligned to 64 ->
    // ALIGN(200, 64) = 256.
    assert_eq!(c.object_size, 200);
    assert_eq!(c.size, 256);
    assert_eq!(c.inuse, 200);
    // freeptr: ALIGN_DOWN(200/2, 8) = ALIGN_DOWN(100, 8) = 96.
    assert_eq!(c.offset, 96);
    // order 0: min_order = get_order(16*256=4096) = 0; fraction-16
    // waste 4096 % 256 = 0 <= 256 -> order 0; 4096/256 = 16 objects.
    assert_eq!(c.oo.oo_order(), 0);
    assert_eq!(c.oo.oo_objects(), 16);
    assert_eq!(c.min.oo_order(), 0);
    assert_eq!(c.min.oo_objects(), 16);
    assert_eq!(c.sheaf_capacity, 0, "SLAB_NO_SHEAVES");
    assert_eq!(c.allocflags, GFP_COMP);
    assert_eq!(c.name, "kmem_cache");
}

// --- B3: the order-failure panic (slab_common.c:734-736) — a 5 MiB
// object: calculate_order -> get_order(5 MiB) = 11 > MAX_PAGE_ORDER
// (10) -> -ENOSYS -> calculate_sizes 0 -> do_kmem_cache_create
// -EINVAL -> panic. ---

#[test]
fn b3_boot_cache_order_failure_panics() {
    let cfg = ref_order_cfg();
    let result = std::panic::catch_unwind(|| {
        let mut c = fresh_cache();
        create_boot_cache(&mut c, "huge", 5242880, 0, &cfg);
    });
    assert!(result.is_err(), "the order failure must panic");
    let payload = result.unwrap_err();
    let msg = if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else {
        panic!("unexpected panic payload");
    };
    // The baseline message (slab_common.c:735-736):
    // "Creation of kmalloc slab %s size=%u failed. Reason %d\n" with
    // err = -EINVAL = -22.
    assert_eq!(
        msg,
        "Creation of kmalloc slab huge size=5242880 failed. Reason -22\n"
    );
}