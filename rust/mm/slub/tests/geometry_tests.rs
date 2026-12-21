// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13b — the SLUB slab geometry pins (design §3.12).
//!
//! Hand-derivations FIRST (the M-B.9c/B4-B8/M-B.11c precedent): each
//! expected value is derived from the frozen baseline (`mm/slub.c`,
//! `include/asm-generic/getorder.h`, `include/linux/bitops.h`) and
//! pinned. The derivations are inline (the audit trail).

use slub::geometry::{
    calc_slab_order, calculate_order, fls, fls64, get_order, order_objects, KmemCacheOrderObjects,
    OrderConfig, ENOSYS, MAX_OBJS_PER_PAGE, MAX_PAGE_ORDER, OO_MASK, OO_SHIFT, PAGE_SHIFT,
    PAGE_SIZE,
};

/// The boot config for the `calculate_order` pins: slub_min_order 0,
/// slub_max_order 3 (PAGE_ALLOC_COSTLY_ORDER, SLUB_TINY unset),
/// slub_min_objects 0 (→ the CPU-derived default), num_present_cpus
/// 4 + nr_cpu_ids 4 (the harness smp=4). The min_objects default:
/// `4 * (fls(4) + 1) = 4 * (3 + 1) = 16`.
fn boot_cfg() -> OrderConfig {
    OrderConfig {
        min_order: 0,
        max_order: 3,
        min_objects: 0,
        nr_present_cpus: 4,
        nr_cpu_ids: 4,
    }
}

// --- G1: fls / fls64 (the bit-position helpers). ---

#[test]
fn g1_fls() {
    // fls(x) = the position of the most-significant set bit (1-based);
    // fls(0) = 0. include/linux/bitops.h.
    assert_eq!(fls(0), 0, "fls(0) = 0");
    assert_eq!(fls(1), 1, "fls(1) = 1 (bit 0)");
    assert_eq!(fls(2), 2, "fls(2) = 2 (bit 1)");
    assert_eq!(fls(3), 2, "fls(3) = 2 (0b11, MSB bit 1)");
    assert_eq!(fls(4), 3, "fls(4) = 3 (0b100, MSB bit 2)");
    assert_eq!(fls(5), 3, "fls(5) = 3 (0b101)");
    assert_eq!(fls(7), 3, "fls(7) = 3 (0b111)");
    assert_eq!(fls(8), 4, "fls(8) = 4 (0b1000)");
    assert_eq!(fls(16), 5, "fls(16) = 5 (0b10000)");
    // The min_objects default uses fls(nr_cpu_ids=4) = 3 → 4*(3+1)=16.
    assert_eq!(4 * (fls(4) + 1), 16, "the min_objects default = 16");
}

#[test]
fn g2_fls64() {
    assert_eq!(fls64(0), 0);
    assert_eq!(fls64(1), 1);
    assert_eq!(fls64(255), 8, "fls64(255) = 8 (0b11111111)");
    assert_eq!(fls64(256), 9, "fls64(256) = 9 (0b100000000)");
    assert_eq!(fls64(7), 3, "fls64(7) = 3");
}

// --- G3: get_order (include/asm-generic/getorder.h — the non-constant
// path: size--; size >>= PAGE_SHIFT; fls64(size)). ---

#[test]
fn g3_get_order() {
    // get_order(size) = fls64((size - 1) >> 12).
    assert_eq!(get_order(1), 0, "get_order(1): (0)>>12=0, fls64(0)=0");
    assert_eq!(
        get_order(PAGE_SIZE as u64),
        0,
        "get_order(4096): (4095)>>12=0, fls64(0)=0 (1 page)"
    );
    assert_eq!(
        get_order(4097),
        1,
        "get_order(4097): (4096)>>12=1, fls64(1)=1"
    );
    assert_eq!(
        get_order(8192),
        1,
        "get_order(8192): (8191)>>12=1, fls64(1)=1 (2 pages)"
    );
    assert_eq!(
        get_order(8193),
        2,
        "get_order(8193): (8192)>>12=2, fls64(2)=2"
    );
    assert_eq!(
        get_order(32768),
        3,
        "get_order(32768): (32767)>>12=7, fls64(7)=3 (8 pages)"
    );
}

// --- G4: order_objects (mm/slub.c:607 — (PAGE_SIZE << order) / size). ---

#[test]
fn g4_order_objects() {
    assert_eq!(order_objects(0, 16), 256, "4096/16 = 256");
    assert_eq!(order_objects(0, 4096), 1, "4096/4096 = 1");
    assert_eq!(order_objects(3, 4096), 8, "(4096<<3)/4096 = 32768/4096 = 8");
    assert_eq!(order_objects(3, 5000), 6, "32768/5000 = 6");
    assert_eq!(order_objects(3, 5000000), 0, "32768/5000000 = 0");
}

// --- G5: the kmem_cache_order_objects pack (mm/slub.c:612-630). ---

#[test]
fn g5_oo_pack() {
    // oo_make(3, 4096): x = (3 << 16) + order_objects(3, 4096)
    //                   = 196608 + 8 = 196616.
    let oo = KmemCacheOrderObjects::oo_make(3, 4096);
    assert_eq!(oo.x, (3 << OO_SHIFT) + 8, "x = 196616");
    assert_eq!(oo.oo_order(), 3, "oo_order = x >> 16");
    assert_eq!(oo.oo_objects(), 8, "oo_objects = x & 0xFFFF");
    // The pack round-trips for the IN-CONTRACT (order, size) combos:
    // order_objects MUST fit the 16-bit object field (<= OO_MASK).
    // The baseline guarantees this via MAX_OBJS_PER_PAGE (32767 —
    // "slab.objects is u15") + calculate_order's step-4 guard
    // (order_objects(min_order, size) > MAX_OBJS_PER_PAGE → the
    // special path), so oo_make is only ever called with
    // order_objects <= 32767 < 65536. size=4096 → order_objects =
    // 2^order (<= 1024 for order <= 10) — in-contract for the full
    // order range.
    for order in 0..=MAX_PAGE_ORDER {
        let oo = KmemCacheOrderObjects::oo_make(order, 4096);
        assert_eq!(oo.oo_order(), order, "order {order} round-trips");
        assert_eq!(oo.oo_objects(), order_objects(order, 4096));
        assert!(
            order_objects(order, 4096) <= MAX_OBJS_PER_PAGE,
            "order {order}: in-contract (<= MAX_OBJS_PER_PAGE)"
        );
    }
    assert_eq!(OO_MASK, 0xFFFF);
    assert_eq!(OO_SHIFT, 16);
    // The contract boundary: order_objects at the MAX_OBJS_PER_PAGE
    // cap still fits the 16-bit field (32767 <= 65535). size=128 at
    // order=3: order_objects = 32768/128 = 256; the cap case is
    // order_objects == 32767 (e.g. size=1 at order 0 → 4096; the
    // guard keeps it <= 32767).
    let oo_cap = KmemCacheOrderObjects::oo_make(0, 1);
    assert_eq!(oo_cap.oo_objects(), 4096, "order_objects(0,1)=4096 fits");
}

// --- G6: calc_slab_order (mm/slub.c:7692 — the smallest order whose
// waste rem = slab_size % size satisfies rem <= slab_size /
// fract_leftover; returns max_order+1 if none). ---

#[test]
fn g6_calc_slab_order() {
    // size=16, [0,3], fraction=16: order=0 → slab 4096, rem 4096%16=0
    // <= 4096/16=256 → break. Returns 0.
    assert_eq!(calc_slab_order(16, 0, 3, 16), 0);
    // size=5000, [3,3], fraction=16: order=3 → slab 32768, rem
    // 32768%5000=2768 <= 32768/16=2048? NO → order=4 > max=3, loop
    // ends. Returns 4 (= max_order+1, the no-satisfy signal).
    assert_eq!(calc_slab_order(5000, 3, 3, 16), 4);
    // size=5000, [3,3], fraction=8: order=3 → rem 2768 <= 32768/8=4096?
    // YES → break. Returns 3.
    assert_eq!(calc_slab_order(5000, 3, 3, 8), 3);
    // size=256, [0,3], fraction=16: order=0 → rem 4096%256=0 <= 256 → 0.
    assert_eq!(calc_slab_order(256, 0, 3, 16), 0);
}

// --- G7: calculate_order (mm/slub.c:7712 — the full order selection)
// with the boot config (min_order 0, max_order 3, min_objects 0 →
// 16 from nr_cpus 4, nr_present 4, nr_cpu_ids 4). ---

#[test]
fn g7_calculate_order_boot_config() {
    let cfg = boot_cfg();
    // size=16: max_objects = max(32768/16,1)=2048; min_objects=min(16,
    // 2048)=16; min_order = max(0, get_order(16*16=256))=get_order(256)
    // =fls64(255>>12=0)=0; order_objects(0,16)=256 <= 32767; fraction
    // =16: calc_slab_order(16,0,3,16)=0 <= 3 → return 0.
    assert_eq!(calculate_order(16, &cfg), 0, "size 16 → order 0");
    // size=64: min_objects=16; min_order=get_order(16*64=1024)=
    // fls64(1023>>12=0)=0; calc_slab_order(64,0,3,16)=0 → 0.
    assert_eq!(calculate_order(64, &cfg), 0, "size 64 → order 0");
    // size=256: min_objects=16; min_order=get_order(16*256=4096)=
    // fls64(4095>>12=0)=0; calc_slab_order(256,0,3,16)=0 → 0.
    assert_eq!(calculate_order(256, &cfg), 0, "size 256 → order 0");
    // size=4096: max_objects=max(32768/4096,1)=8; min_objects=min(16,
    // 8)=8; min_order=max(0,get_order(8*4096=32768))=get_order(32768)
    // =fls64(32767>>12=7)=3; order_objects(3,4096)=8 <= 32767;
    // calc_slab_order(4096,3,3,16): order=3 slab 32768 rem 0 <= 2048 →
    // 3 <= 3 → return 3.
    assert_eq!(calculate_order(4096, &cfg), 3, "size 4096 → order 3");
    // size=5000: max_objects=max(32768/5000,1)=6; min_objects=min(16,
    // 6)=6; min_order=max(0,get_order(6*5000=30000))=get_order(30000)
    // =fls64(29999>>12=7)=3; order_objects(3,5000)=6 <= 32767;
    // fraction=16: calc_slab_order(5000,3,3,16)=4 > 3 (rem 2768 > 2048);
    // fraction=8: calc_slab_order(5000,3,3,8)=3 (rem 2768 <= 4096) <= 3
    // → return 3.
    assert_eq!(calculate_order(5000, &cfg), 3, "size 5000 → order 3");
}

// --- G8: the nr_cpus <= 1 fallback (min_objects from nr_cpu_ids). ---

#[test]
fn g8_nr_cpus_fallback() {
    // num_present_cpus() <= 1 → nr_cpus = nr_cpu_ids. With
    // nr_present=1, nr_cpu_ids=4: min_objects = 4*(fls(4)+1) = 16
    // (the same as the nr_present=4 path — the fallback to nr_cpu_ids).
    let cfg = OrderConfig {
        min_order: 0,
        max_order: 3,
        min_objects: 0,
        nr_present_cpus: 1,
        nr_cpu_ids: 4,
    };
    // size=16 → the same order 0 as the nr_present=4 path (min_objects
    // 16 either way).
    assert_eq!(calculate_order(16, &cfg), 0);
    // A 1-CPU config (nr_cpu_ids=1): min_objects = 4*(fls(1)+1) =
    // 4*(1+1) = 8. size=4096: max_objects=8; min_objects=min(8,8)=8;
    // min_order=get_order(8*4096=32768)=3; calc_slab_order(4096,3,3,16)
    // =3 → 3.
    let cfg1 = OrderConfig {
        nr_present_cpus: 1,
        nr_cpu_ids: 1,
        ..cfg
    };
    assert_eq!(
        calculate_order(4096, &cfg1),
        3,
        "1-CPU: size 4096 → order 3"
    );
}

// --- G9: the explicit min_objects override (slub_min_objects != 0). ---

#[test]
fn g9_explicit_min_objects() {
    // slub_min_objects = 32 (an explicit override): size=64 →
    // min_objects=32 (not the CPU-derived 16); max_objects=max(32768/
    // 64,1)=512; min_objects=min(32,512)=32; min_order=max(0,get_order
    // (32*64=2048))=get_order(2048)=fls64(2047>>12=0)=0;
    // calc_slab_order(64,0,3,16)=0 → 0.
    let cfg = OrderConfig {
        min_objects: 32,
        ..boot_cfg()
    };
    assert_eq!(calculate_order(64, &cfg), 0);
    // A large explicit min_objects forcing a higher min_order:
    // slub_min_objects=100000, size=64: max_objects=512; min_objects=
    // min(100000,512)=512; min_order=get_order(512*64=32768)=3;
    // calc_slab_order(64,3,3,16): order=3 slab 32768 rem 0 <= 2048 → 3.
    let cfg2 = OrderConfig {
        min_objects: 100000,
        ..boot_cfg()
    };
    assert_eq!(calculate_order(64, &cfg2), 3, "large min_objects → order 3");
}

// --- G10: the -ENOSYS path (a size exceeding MAX_PAGE_ORDER). ---

#[test]
fn g10_enosys_path() {
    // size=5000000 (5 MB — an object size SLUB never uses, but the
    // -ENOSYS path exists): max_objects=max(32768/5000000,1)=max(0,1)
    // =1; min_objects=min(16,1)=1; min_order=max(0,get_order(5000000))
    // =fls64(4999999>>12=1220)=11; order_objects(11,5000000)=
    // (4096<<11)/5000000=8388608/5000000=1 <= 32767 (step 4 skipped);
    // the fraction loop: calc_slab_order(5000000,11,3,*) — min_order
    // 11 > max_order 3 → the loop body never runs → returns 11 > 3
    // (all fractions fail); fallback get_order(5000000)=11 >
    // MAX_PAGE_ORDER 10 → return -ENOSYS.
    let cfg = boot_cfg();
    assert_eq!(
        calculate_order(5000000, &cfg),
        -ENOSYS,
        "size 5 MB → -ENOSYS (exceeds MAX_PAGE_ORDER)"
    );
    // Sanity: the constants.
    assert_eq!(PAGE_SIZE, 4096);
    assert_eq!(PAGE_SHIFT, 12);
    assert_eq!(MAX_PAGE_ORDER, 10);
    assert_eq!(MAX_OBJS_PER_PAGE, 32767);
    assert_eq!(ENOSYS, 38);
}
