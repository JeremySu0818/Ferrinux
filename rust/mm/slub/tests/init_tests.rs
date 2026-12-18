// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13b — the "SLUB:" banner + cache-line + slub-tunable pins
//! (design §3.12). Hand-derived from the frozen baseline
//! (v7.3.9 `d88db0afbbce`): `arch/x86/include/asm/cache.h`
//! (L1_CACHE_SHIFT/BYTES), `include/linux/cache.h` (cache_line_size),
//! `include/linux/mmzone.h` (PAGE_ALLOC_COSTLY_ORDER), `mm/slub.c`
//! (the tunables :7662-7665 + the banner `pr_info` :8799-8802).

use slub::init::{
    cache_line_size, write_slub_banner, slub_banner_tunables, L1_CACHE_BYTES,
    L1_CACHE_SHIFT, PAGE_ALLOC_COSTLY_ORDER, SLUB_MAX_ORDER,
    SLUB_MIN_OBJECTS, SLUB_MIN_ORDER,
};

/// A minimal core-only `fmt::Write` buffer (the test captures the
/// banner; no std/alloc dependency).
struct BannerBuf {
    bytes: [u8; 128],
    len: usize,
}

impl core::fmt::Write for BannerBuf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        if self.len + b.len() > self.bytes.len() {
            return Err(core::fmt::Error);
        }
        self.bytes[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
        Ok(())
    }
}

impl BannerBuf {
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap()
    }
}

// --- I1: the cache line + the slub tunables (the reference config). ---

#[test]
fn i1_cache_line_and_tunables() {
    // arch/x86/include/asm/cache.h:8-9 — L1_CACHE_SHIFT =
    // CONFIG_X86_L1_CACHE_SHIFT (the reference defconfig pins 6),
    // L1_CACHE_BYTES = 1 << 6 = 64.
    assert_eq!(L1_CACHE_SHIFT, 6);
    assert_eq!(L1_CACHE_BYTES, 64);
    // include/linux/cache.h:104 — cache_line_size() = L1_CACHE_BYTES.
    assert_eq!(cache_line_size(), 64);
    // include/linux/mmzone.h:63 — PAGE_ALLOC_COSTLY_ORDER = 3.
    assert_eq!(PAGE_ALLOC_COSTLY_ORDER, 3);
    // mm/slub.c:7662-7665 — the reference-config tunables (no
    // slab_min_order=/slub_max_order=/slab_min_objects= cmdline).
    assert_eq!(SLUB_MIN_ORDER, 0);
    assert_eq!(SLUB_MAX_ORDER, 3, "PAGE_ALLOC_COSTLY_ORDER (TINY unset)");
    assert_eq!(SLUB_MIN_OBJECTS, 0);
    assert_eq!(slub_banner_tunables(), (64, 0, 3, 0));
}

// --- I2: the reference-boot banner — THE golden line's message. ---

#[test]
fn i2_banner_reference() {
    // The golden: "[ 0.079371] SLUB: HWalign=64, Order=0-3,
    // MinObjects=0, CPUs=4, Nodes=1" (the "[ 0.079371] " time prefix is
    // the console layer's, M-B.13e). The message: HWalign=64
    // (cache_line_size), Order=0-3 (slub_min/max_order), MinObjects=0
    // (slub_min_objects), CPUs=4 (nr_cpu_ids, the harness smp=4),
    // Nodes=1 (nr_node_ids, single node).
    let mut buf = BannerBuf {
        bytes: [0; 128],
        len: 0,
    };
    write_slub_banner(
        &mut buf,
        cache_line_size(),
        SLUB_MIN_ORDER,
        SLUB_MAX_ORDER,
        SLUB_MIN_OBJECTS,
        4, // nr_cpu_ids
        1, // nr_node_ids
    )
    .unwrap();
    assert_eq!(
        buf.as_str(),
        "SLUB: HWalign=64, Order=0-3, MinObjects=0, CPUs=4, Nodes=1"
    );
}

// --- I3: the banner formatting generality (different inputs). ---

#[test]
fn i3_banner_general() {
    let mut buf = BannerBuf {
        bytes: [0; 128],
        len: 0,
    };
    write_slub_banner(&mut buf, 64, 1, 3, 16, 8, 2).unwrap();
    assert_eq!(
        buf.as_str(),
        "SLUB: HWalign=64, Order=1-3, MinObjects=16, CPUs=8, Nodes=2"
    );
}