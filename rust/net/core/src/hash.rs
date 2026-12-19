// SPDX-License-Identifier: GPL-2.0-only
//! `mm/mm_init.c` `alloc_large_system_hash` (:2307-2405) — the
//! FUNCTIONAL core (F.12a). The sizing math mirrors mb/mm_init.c
//! legs 1:1 (the same math the M-B.43-F window computed with); what
//! makes this the functional unit is that the math now DRIVES the
//! real allocation through [`BootMem::alloc_pages_exact`], the
//! `pr_info` line is emitted only after a SUCCESSFUL allocation,
//! and the shift/mask outputs become the live struct fields every
//! downstream consumer (and every gate) reads.
//!
//! Recorded seams: `HASH_EARLY` (the memblock branch — no call site
//! on this path reaches it) and the `vmalloc_huge` branch
//! (`get_order > max_page_order || hashdist` — every golden table
//! is `linear`; the payload maps the Err to a loud sentinel). The
//! `--log2qty` pressure-retry loop is real (a retry is a fixture
//! divergence the payload may choose to gate; the loop itself is
//! upstream).

use crate::{BootInfo, BootLog, BootMem};

/// `HASH_EARLY` / `HASH_ZERO` (include/linux/mm.h — enum positions
/// 1<<0 / 1<<1 in this tree).
pub const HASH_EARLY: u32 = 1;
pub const HASH_ZERO: u32 = 2;

/// `ADAPT_SCALE_NPAGES` (SZ_64M / PAGE_SIZE) and
/// `ADAPT_SCALE_SHIFT` (2) (mm_init.c:~2310).
const ADAPT_SCALE_NPAGES: u64 = (64 << 20) >> 12;
const ADAPT_SCALE_SHIFT: u32 = 2;

/// The allocation outcome: the real span + everything the C
/// outputs (and the print) carry.
#[derive(Debug)]
pub struct HashTable {
    /// The identity-mapped span.
    pub virt: u64,
    /// `1 << log2qty` (the printed "entries").
    pub entries: u64,
    /// The `*_hash_shift` output.
    pub log2qty: u32,
    /// `bucketsize << log2qty` (the printed bytes).
    pub size: u64,
    /// `get_order(size)` (the printed order).
    pub order: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HashAllocErr {
    /// The memblock (HASH_EARLY) branch — never reached on this
    /// window's call sites (the pinned call order runs post-mm_init);
    /// explicit, never silent.
    EarlyNotModeled,
    /// The vmalloc_huge branch (order > MAX_PAGE_ORDER || hashdist):
    /// would print "vmalloc" where the goldens print "linear".
    VmallocNotModeled,
    /// C's `panic("Failed to allocate %s hash table")` site — the
    /// payload's loud seam.
    OutOfMemory,
    /// A bucketsize shape the modeled alloc_pages_exact path does
    /// not carry (non-pow2 — the tail-free interaction with the
    /// printed size; every window table is pow2).
    BucketShapeNotModeled,
}

/// `get_order(size)` at `page_size` granularity
/// (`include/linux/pgtable.h`/asm-generic pure math: the least
/// order with `(1 << order) * PAGE_SIZE >= size`).
pub fn get_order(bi: &BootInfo, size: u64) -> u32 {
    let pages = size.div_ceil(bi.page_size).max(1);
    if pages <= 1 {
        0
    } else {
        pages.next_power_of_two().ilog2()
    }
}

/// Local `ilog2`/`roundup_pow_of_two` helpers (linux/math.h
/// semantics — C's ilog2 truncates, roundup_pow_of_two rounds up).
pub fn ilog2(v: u64) -> u32 {
    debug_assert!(v > 0);
    63 - v.leading_zeros()
}

pub fn roundup_pow_of_two(v: u64) -> u64 {
    if v <= 1 {
        1
    } else {
        1u64 << (64 - (v - 1).leading_zeros())
    }
}

/// Minimal `"%s hash table entries: %ld (order: %d, %lu bytes, %s)"`
/// formatter (the pr_info at mm_init.c:2396-2398).
fn emit_hash_line(
    log: &mut dyn BootLog,
    name: &[u8],
    entries: u64,
    order: u32,
    size: u64,
    kind: &[u8],
) {
    let mut buf = [0u8; 160];
    let mut n = 0usize;
    buf[n..n + name.len()].copy_from_slice(name);
    n += name.len();
    let tail = b" hash table entries: ";
    buf[n..n + tail.len()].copy_from_slice(tail);
    n += tail.len();
    n += put_dec(&mut buf[n..], entries);
    let tail = b" (order: ";
    buf[n..n + tail.len()].copy_from_slice(tail);
    n += tail.len();
    n += put_dec(&mut buf[n..], u64::from(order));
    let tail = b", ";
    buf[n..n + tail.len()].copy_from_slice(tail);
    n += tail.len();
    n += put_dec(&mut buf[n..], size);
    let tail = b" bytes, ";
    buf[n..n + tail.len()].copy_from_slice(tail);
    n += tail.len();
    buf[n..n + kind.len()].copy_from_slice(kind);
    n += kind.len();
    buf[n] = b')';
    n += 1;
    log.pr_info(&buf[..n]);
}

/// Decimal render; returns the bytes written.
pub fn put_dec(buf: &mut [u8], mut v: u64) -> usize {
    let mut tmp = [0u8; 20];
    let mut n = 0usize;
    loop {
        tmp[n] = b'0' + (v % 10) as u8;
        v /= 10;
        n += 1;
        if v == 0 {
            break;
        }
    }
    for i in 0..n {
        buf[i] = tmp[n - 1 - i];
    }
    n
}

/// `alloc_large_system_hash` (mm/mm_init.c:2307) — the full leg
/// order: auto-sizing (:2325-2350, the `numentries == 0` branch),
/// roundup_pow_of_two (:2352), the max derivation + clamp
/// (:2355-2360), the low/high clamps (:2361-2364), `ilog2` (:2366),
/// then the REAL alloc loop (:2372-2393) and the post-success
/// `pr_info` (:2396-2398) + shift/mask outputs (:2400-2403).
#[allow(clippy::too_many_arguments)]
pub fn alloc_large_system_hash(
    bi: &BootInfo,
    log: &mut dyn BootLog,
    mem: &mut dyn BootMem,
    tablename: &[u8],
    bucketsize: u64,
    mut numentries: u64,
    mut scale: u32,
    flags: u32,
    hash_shift: Option<&mut u32>,
    hash_mask: Option<&mut u64>,
    low_limit: u64,
    high_limit: u64,
) -> Result<HashTable, HashAllocErr> {
    if flags & HASH_EARLY != 0 {
        // The memblock branch: no window call site is early (the
        // fs_initcall run is post-mm_core_init).
        return Err(HashAllocErr::EarlyNotModeled);
    }
    if !bucketsize.is_power_of_two() {
        return Err(HashAllocErr::BucketShapeNotModeled);
    }
    let mut max = high_limit; // :2312

    // :2325-2350 — the auto-sizing branch.
    if numentries == 0 {
        numentries = bi.nr_kernel_pages;
        // round up to the nearest megabyte (:2333-2336; PAGE_SIZE
        // < SZ_1M always here).
        let per_mb = 1048576 / bi.page_size;
        numentries = numentries.div_ceil(per_mb) * per_mb;
        // :2338-2346 — the adapt-scale loop (only when high_limit
        // == 0; every window site passes non-zero — kept faithful).
        if high_limit == 0 {
            let mut adapt = ADAPT_SCALE_NPAGES;
            while adapt < numentries {
                adapt <<= ADAPT_SCALE_SHIFT;
                scale += 1;
            }
        }
        // :2348-2353 — one bucket per 2^scale bytes.
        let page_shift = bi.page_size.ilog2();
        if scale > page_shift {
            numentries >>= scale - page_shift;
        } else {
            numentries <<= page_shift - scale;
        }
        // :2355-2357 — the one-page floor.
        if numentries.saturating_mul(bucketsize) < bi.page_size {
            numentries = bi.page_size / bucketsize;
        }
    }
    // :2359 — roundup_pow_of_two.
    numentries = roundup_pow_of_two(numentries);

    // :2361-2367 — the max derivation + the 0x80000000 cap.
    if max == 0 {
        let mut m = (bi.nr_all_pages << bi.page_size.ilog2()) >> 4;
        m /= bucketsize;
        max = m;
    }
    max = max.min(0x8000_0000);
    // :2369-2372 — the clamps.
    if numentries < low_limit {
        numentries = low_limit;
    }
    if numentries > max {
        numentries = max;
    }
    // :2374 — log2qty = ilog2.
    let mut log2qty = ilog2(numentries);

    // :2376-2395 — the real alloc loop (the modeled non-early,
    // non-vmalloc branch; the branch gate mirrors :2381-2384).
    loop {
        let size = bucketsize << log2qty;
        let order = get_order(bi, size);
        if order > bi.max_page_order {
            // vmalloc_huge — the "vmalloc" print shape (absent from
            // the goldens): loud.
            return Err(HashAllocErr::VmallocNotModeled);
        }
        let zero = flags & HASH_ZERO != 0;
        if let Some(virt) = mem.alloc_pages_exact(size, zero) {
            // :2402-2404 — the pr_info on SUCCESS, "linear" (the
            // branch taken).
            emit_hash_line(log, tablename, 1u64 << log2qty, order, size, b"linear");
            // :2406-2410 — the shift/mask outputs.
            if let Some(s) = hash_shift {
                *s = log2qty;
            }
            if let Some(m) = hash_mask {
                *m = (1u64 << log2qty) - 1;
            }
            return Ok(HashTable {
                virt,
                entries: 1u64 << log2qty,
                log2qty,
                size,
                order,
            });
        }
        // :2392 — `while (!table && size > PAGE_SIZE && --log2qty)`
        // (a pressure retry is a fixture divergence; every window
        // table provably allocates on the first try — the loop is
        // kept faithful, the payload gates `retried`).
        if size <= bi.page_size || log2qty == 0 {
            return Err(HashAllocErr::OutOfMemory);
        }
        log2qty -= 1;
    }
}
