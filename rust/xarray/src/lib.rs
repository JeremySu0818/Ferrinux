// SPDX-License-Identifier: GPL-2.0-only
//! M-B.17b-era: the radix-tree xarray — the Ferrinux in-tree Rust
//! mirror of the baseline xarray (design `docs/design/
//! concurrency-slice.md` §7 — the data-structure primitive; the
//! vmap_block_queue `vmap_blocks` index vmalloc.c:2618/:5552 + the
//! page-cache/radix-tree consumers).
//!
//! Baseline = include/linux/xarray.h (1915 LOC — the structs + the
//! inline entry-encoding + the init) + lib/xarray.c (2486 LOC — the
//! tree operations). The defconfig reduction: CONFIG_XARRAY_MULTI=y
//! (the reference defconfig build .config:5108) + CONFIG_BASE_SMALL
//! unset (XA_CHUNK_SHIFT = 6).
//!
//! This is the FOUNDATION sub-unit (x.1): the constants + the entry
//! encoding (the tagged-pointer "language" of the xarray) + the
//! struct models (xarray 16 B / xa_node 576 B) + xa_init/xa_empty +
//! the RCU pointer helpers. The tree operations (xas_load/xas_store/
//! xa_store/xa_load/xa_erase/xa_for_each) are the later sub-units
//! (x.2 traversal / x.3 mutation / x.4 API).
//!
//! The C's pointer model: entries are tagged `void *` (the low bits
//! carry the node/sibling/value/internal/retry tags); the Rust mirror
//! uses u64 (the pointer address as u64 — the llist raw-pointer
//! precedent). The atomics bedrock maps to core::sync::atomic (the
//! language atomics — the spinlock/llist precedent, design
//! concurrency-slice.md §4 decision (iv)).

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use spinlock::QSpinlock;

// ---------------------------------------------------------------------------
// Constants (include/linux/xarray.h:1153-1159 + gfp_types.h + bits.h).
// ---------------------------------------------------------------------------

/// `XA_CHUNK_SHIFT` (xarray.h:1153-1154): `IS_ENABLED(CONFIG_BASE_SMALL)
/// ? 4 : 6` — BASE_SMALL unset in the reference defconfig → 6.
pub const XA_CHUNK_SHIFT: u32 = 6;

/// `XA_CHUNK_SIZE` (xarray.h:1156): `1UL << XA_CHUNK_SHIFT` = 64.
pub const XA_CHUNK_SIZE: u64 = 1 << XA_CHUNK_SHIFT;

/// `XA_CHUNK_MASK` (xarray.h:1157): `XA_CHUNK_SIZE - 1` = 63.
pub const XA_CHUNK_MASK: u64 = XA_CHUNK_SIZE - 1;

/// `XA_MAX_MARKS` (xarray.h:1158): 3.
pub const XA_MAX_MARKS: usize = 3;

/// `XA_MARK_LONGS` (xarray.h:1159): `BITS_TO_LONGS(XA_CHUNK_SIZE)` =
/// `DIV_ROUND_UP(64, 64)` = 1 (bitops.h:11).
pub const XA_MARK_LONGS: usize = 1;

/// `BITS_PER_XA_VALUE` (xarray.h:49): `BITS_PER_LONG - 1` = 63.
pub const BITS_PER_XA_VALUE: u32 = 63;

/// `MAX_ERRNO` (err.h:18): 4095.
pub const MAX_ERRNO: u64 = 4095;

/// `CONFIG_XARRAY_MULTI` — the reference defconfig build .config:5108
/// (`CONFIG_XARRAY_MULTI=y`, selected by ZONE_DEVICE mm/Kconfig:1228;
/// TRANSPARENT_HUGEPAGE is NOT set). Enables the sibling entries.
pub const XARRAY_MULTI: bool = true;

// ---------------------------------------------------------------------------
// Entry encoding (include/linux/xarray.h:60-229 + :1256-1297).
//
// The tagged-pointer "language": the low bits of an entry encode its
// kind. value = (v<<1)|1; internal/sibling = (v<<2)|2; node = ptr|2.
// ---------------------------------------------------------------------------

/// `xa_mk_value` (xarray.h:60-62): `(v << 1) | 1`.
#[inline]
pub const fn xa_mk_value(v: u64) -> u64 {
    (v << 1) | 1
}

/// `xa_to_value` (xarray.h:71-74): `entry >> 1`.
#[inline]
pub const fn xa_to_value(entry: u64) -> u64 {
    entry >> 1
}

/// `xa_is_value` (xarray.h:83-86): `entry & 1`.
#[inline]
pub const fn xa_is_value(entry: u64) -> bool {
    entry & 1 != 0
}

/// `xa_mk_internal` (xarray.h:149-152): `(v << 2) | 2`.
#[inline]
pub const fn xa_mk_internal(v: u64) -> u64 {
    (v << 2) | 2
}

/// `xa_to_internal` (xarray.h:161-164): `entry >> 2`.
#[inline]
pub const fn xa_to_internal(entry: u64) -> u64 {
    entry >> 2
}

/// `xa_is_internal` (xarray.h:173-176): `(entry & 3) == 2`.
#[inline]
pub const fn xa_is_internal(entry: u64) -> bool {
    (entry & 3) == 2
}

/// `XA_ZERO_ENTRY` (xarray.h:178): `xa_mk_internal(257)` = 1030.
pub const XA_ZERO_ENTRY: u64 = xa_mk_internal(257);

/// `XA_RETRY_ENTRY` (xarray.h:1297): `xa_mk_internal(256)` = 1026.
pub const XA_RETRY_ENTRY: u64 = xa_mk_internal(256);

/// `xa_is_zero` (xarray.h:189-192): `entry == XA_ZERO_ENTRY`.
#[inline]
pub const fn xa_is_zero(entry: u64) -> bool {
    entry == XA_ZERO_ENTRY
}

/// `xa_mk_node` (xarray.h:1256-1259): `node | 2`.
#[inline]
pub const fn xa_mk_node(node: u64) -> u64 {
    node | 2
}

/// `xa_to_node` (xarray.h:1262-1265): `entry - 2`.
#[inline]
pub const fn xa_to_node(entry: u64) -> u64 {
    entry - 2
}

/// `xa_is_node` (xarray.h:1268-1271): `xa_is_internal(entry) &&
/// entry > 4096` (the node pointers are above the small internal tags).
#[inline]
pub const fn xa_is_node(entry: u64) -> bool {
    xa_is_internal(entry) && entry > 4096
}

/// `xa_mk_sibling` (xarray.h:1274-1277): `xa_mk_internal(offset)`.
#[inline]
pub const fn xa_mk_sibling(offset: u64) -> u64 {
    xa_mk_internal(offset)
}

/// `xa_to_sibling` (xarray.h:1280-1283): `xa_to_internal(entry)`.
#[inline]
pub const fn xa_to_sibling(entry: u64) -> u64 {
    xa_to_internal(entry)
}

/// `xa_is_sibling` (xarray.h:1291-1295): `IS_ENABLED(CONFIG_XARRAY_MULTI)
/// && xa_is_internal(entry) && entry < xa_mk_sibling(XA_CHUNK_SIZE - 1)`.
#[inline]
pub const fn xa_is_sibling(entry: u64) -> bool {
    XARRAY_MULTI
        && xa_is_internal(entry)
        && entry < xa_mk_sibling(XA_CHUNK_SIZE - 1)
}

/// `xa_tag_pointer` (xarray.h:101-104): `p | tag`.
#[inline]
pub const fn xa_tag_pointer(p: u64, tag: u64) -> u64 {
    p | tag
}

/// `xa_untag_pointer` (xarray.h:116-119): `entry & ~3`.
#[inline]
pub const fn xa_untag_pointer(entry: u64) -> u64 {
    entry & !3
}

/// `xa_pointer_tag` (xarray.h:131-134): `entry & 3`.
#[inline]
pub const fn xa_pointer_tag(entry: u64) -> u64 {
    entry & 3
}

/// `xa_is_err` (xarray.h:205-209): `xa_is_internal(entry) && entry >=
/// xa_mk_internal(-MAX_ERRNO)`. `-MAX_ERRNO` as u64 wraps (the C's
/// unsigned arithmetic); `xa_mk_internal` shifts it (the high bits
/// fill with 1s — the negative-errno range).
#[inline]
pub const fn xa_is_err(entry: u64) -> bool {
    xa_is_internal(entry) && entry >= xa_mk_internal(MAX_ERRNO.wrapping_neg())
}

/// `xa_err` (xarray.h:223-229): `if (xa_is_err(entry)) return (long)
/// entry >> 2; return 0` — the arithmetic (sign) shift of the signed
/// long; the Rust mirror sign-extends the u64 to i64.
#[inline]
pub const fn xa_err(entry: u64) -> i32 {
    if xa_is_err(entry) {
        (entry as i64 >> 2) as i32
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// XA_FLAGS (include/linux/xarray.h:271-282).
//
// The vbq consumer uses xa_init (flags = 0); the ALLOC variants are
// for the allocation xarrays (a later sub-unit). The mark-based flags
// (XA_FLAGS_MARK/ALLOC/ALLOC1) depend on __GFP_BITS_SHIFT and land
// with the alloc path.
// ---------------------------------------------------------------------------

/// `XA_FLAGS_TRACK_FREE` (xarray.h:273): 4.
pub const XA_FLAGS_TRACK_FREE: u32 = 4;
/// `XA_FLAGS_ZERO_BUSY` (xarray.h:274): 8.
pub const XA_FLAGS_ZERO_BUSY: u32 = 8;
/// `XA_FLAGS_ALLOC_WRAPPED` (xarray.h:275): 16.
pub const XA_FLAGS_ALLOC_WRAPPED: u32 = 16;
/// `XA_FLAGS_ACCOUNT` (xarray.h:276): 32.
pub const XA_FLAGS_ACCOUNT: u32 = 32;

// ---------------------------------------------------------------------------
// struct xarray (include/linux/xarray.h:300-305) — 16 bytes.
// ---------------------------------------------------------------------------

/// `struct xarray` (xarray.h:300-305): xa_lock (spinlock_t 4 B) +
/// xa_flags (gfp_t 4 B) + xa_head (void __rcu * 8 B) = 16 bytes.
#[repr(C)]
pub struct XArray {
    /// `xa_lock` (xarray.h:301) — the qspinlock (spin_lock_init).
    pub xa_lock: QSpinlock,
    /// `xa_flags` (xarray.h:303) — the gfp_t flags (AtomicU32 — the
    /// same 4-byte layout; written under xa_lock).
    pub xa_flags: AtomicU32,
    /// `xa_head` (xarray.h:304) — the root entry (the RCU pointer as
    /// AtomicU64; NULL = 0).
    pub xa_head: AtomicU64,
}

impl XArray {
    /// The zero state (the C's XARRAY_INIT — xa_lock unlocked, flags 0,
    /// head NULL).
    pub const fn new() -> Self {
        Self {
            xa_lock: QSpinlock::new(),
            xa_flags: AtomicU32::new(0),
            xa_head: AtomicU64::new(0),
        }
    }

    /// `xa_init_flags` (xarray.h:382-387): spin_lock_init (the
    /// QSpinlock::new is already unlocked — val 0) + xa_flags = flags +
    /// xa_head = NULL.
    pub fn init_flags(&self, flags: u32) {
        // spin_lock_init(&xa->xa_lock) — the QSpinlock::new() is the
        // unlocked state (val 0); no re-init needed for a fresh array.
        self.xa_flags.store(flags, Ordering::Relaxed);
        self.xa_head.store(0, Ordering::Relaxed);
    }

    /// `xa_init` (xarray.h:397-400): `xa_init_flags(xa, 0)`.
    pub fn init(&self) {
        self.init_flags(0);
    }

    /// `xa_empty` (xarray.h:409-412): `xa->xa_head == NULL`.
    pub fn is_empty(&self) -> bool {
        self.xa_head.load(Ordering::Relaxed) == 0
    }
}

impl Default for XArray {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// struct xa_node (include/linux/xarray.h:1168-1184) — 576 bytes.
// ---------------------------------------------------------------------------

/// `struct xa_node` (xarray.h:1168-1184): shift/offset/count/nr_values
/// (4 × u8) + parent (8 B) + array (8 B) + union{private_list/rcu_head}
/// (16 B) + slots[64] (512 B) + union{tags/marks} (24 B) = 576 bytes.
///
/// The parent is the RCU pointer (AtomicU64); the slots are the RCU
/// entry pointers (AtomicU64); the array/private_list/tags are the
/// plain fields (the addresses/values as u64). The foundation models
/// the layout; the tree operations populate it (x.2/x.3).
#[repr(C)]
pub struct XaNode {
    /// `shift` (xarray.h:1169) — bits remaining in each slot.
    pub shift: u8,
    /// `offset` (xarray.h:1170) — slot offset in parent.
    pub offset: u8,
    /// `count` (xarray.h:1171) — total entry count.
    pub count: u8,
    /// `nr_values` (xarray.h:1172) — value entry count.
    pub nr_values: u8,
    /// `parent` (xarray.h:1173) — the parent node (the RCU pointer as
    /// AtomicU64; NULL at the top of the tree).
    pub parent: AtomicU64,
    /// `array` (xarray.h:1174) — the array we belong to (the address
    /// as u64; set at allocation, read-only after).
    pub array: AtomicU64,
    /// `union { private_list / rcu_head }` (xarray.h:1175-1178) — 16
    /// bytes (the list_head next/prev as u64).
    pub private_list: [AtomicU64; 2],
    /// `slots[XA_CHUNK_SIZE]` (xarray.h:1179) — the entry pointers
    /// (the RCU pointers as AtomicU64).
    pub slots: [AtomicU64; XA_CHUNK_SIZE as usize],
    /// `union { tags / marks }` (xarray.h:1180-1183) — [XA_MAX_MARKS]
    /// [XA_MARK_LONGS] = [3][1] u64.
    pub tags: [[u64; XA_MARK_LONGS]; XA_MAX_MARKS],
}

impl XaNode {
    /// The zero state (the C's kmem_cache_alloc zeroing — the node is
    /// zeroed before use; shift/offset/count/nr_values = 0, parent/
    /// array/slots NULL).
    pub const fn new() -> Self {
        Self {
            shift: 0,
            offset: 0,
            count: 0,
            nr_values: 0,
            parent: AtomicU64::new(0),
            array: AtomicU64::new(0),
            private_list: [AtomicU64::new(0), AtomicU64::new(0)],
            slots: [const { AtomicU64::new(0) }; XA_CHUNK_SIZE as usize],
            tags: [[0; XA_MARK_LONGS]; XA_MAX_MARKS],
        }
    }
}

impl Default for XaNode {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// RCU pointer helpers (include/linux/rcupdate.h:567-576 +
// asm-generic/barrier.h:171-203).
//
// rcu_assign_pointer(p, v) = smp_store_release(&p, v) (a release
// store); rcu_dereference(p) = the data-dependency load (the relaxed
// load — the barrier is the compiler/CPU ordering, modelled by the
// atomic ordering). The xarray's xa_head/slots/parent are the RCU
// pointers (AtomicU64).
// ---------------------------------------------------------------------------

/// `rcu_assign_pointer(p, v)` (rcupdate.h:567-576): `smp_store_release
/// (&p, v)` — the release store (the pointer publish; the readers
/// acquire via rcu_dereference).
#[inline]
pub fn rcu_assign_pointer(slot: &AtomicU64, v: u64) {
    slot.store(v, Ordering::Release);
}

/// `rcu_dereference(p)` (rcupdate.h:751): the data-dependency load —
/// the relaxed load (the C's sparse/barrier annotation is a no-op at
/// runtime; the ordering is the atomic's).
#[inline]
pub fn rcu_dereference(slot: &AtomicU64) -> u64 {
    slot.load(Ordering::Relaxed)
}

/// `rcu_dereference_protected(p, c)` (rcupdate.h:741): the load under
/// the held lock (the relaxed load — the lock provides the ordering).
#[inline]
pub fn rcu_dereference_protected(slot: &AtomicU64) -> u64 {
    slot.load(Ordering::Relaxed)
}
