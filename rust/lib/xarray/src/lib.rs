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
    XARRAY_MULTI && xa_is_internal(entry) && entry < xa_mk_sibling(XA_CHUNK_SIZE - 1)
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
        // spin_lock_init(&xa->xa_lock) (spinlock.h:336) — performed as
        // the store (M-B.18f.4b: the C performs it unconditionally;
        // inert on already-zeroed storage, observable nowhere else).
        self.xa_lock.spin_lock_init();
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

// ---------------------------------------------------------------------------
// x.2 — the xas traversal (lib/xarray.c:145-251 + include/linux/
// xarray.h:1354-1540/:1601-1632). The xarray state (xa_state) + the
// read-path traversal (xas_start/xas_descend/xas_load) + the helpers.
//
// The xa_node field holds the node address as u64 OR a special tag:
// XAS_BOUNDS (1) / XAS_RESTART (3) / XA_ERROR(errno) = xa_mk_internal
// (the low bits != 0 → xas_invalid). The real node pointer is 8-aligned
// (&3 == 0). The node derefs are the unsafe (the caller's invariant —
// the llist raw-pointer precedent).
// ---------------------------------------------------------------------------

/// `XAS_BOUNDS` (xarray.h:1372): `(struct xa_node *)1` — the index is
/// outside the array's scope.
pub const XAS_BOUNDS: u64 = 1;
/// `XAS_RESTART` (xarray.h:1373): `(struct xa_node *)3` — the initial
/// / retry state.
pub const XAS_RESTART: u64 = 3;

/// `struct xa_state` (xarray.h:1354-1365) — the xarray operation state.
/// The traversal fields (xa/xa_index/xa_shift/xa_sibs/xa_offset/
/// xa_node); xa_alloc/xa_update/xa_lru are the mutation path (x.3 —
/// NULL here).
#[repr(C)]
pub struct XaState<'a> {
    /// `xa` (xarray.h:1355) — the array.
    pub xa: &'a XArray,
    /// `xa_index` (xarray.h:1356) — the index.
    pub xa_index: u64,
    /// `xa_shift` (xarray.h:1357) — the shift.
    pub xa_shift: u8,
    /// `xa_sibs` (xarray.h:1358) — the sibling count.
    pub xa_sibs: u8,
    /// `xa_offset` (xarray.h:1359) — the slot offset.
    pub xa_offset: u8,
    /// `xa_pad` (xarray.h:1360) — padding.
    pub xa_pad: u8,
    /// `xa_node` (xarray.h:1361) — the node address as u64, or the
    /// special tag (XAS_BOUNDS/XAS_RESTART/XA_ERROR).
    pub xa_node: u64,
    /// `xa_alloc` (xarray.h:1362) — the allocation node (x.3; NULL).
    pub xa_alloc: u64,
    /// `xa_update` (xarray.h:1363) — the update callback (x.3; NULL).
    pub xa_update: u64,
    /// `xa_lru` (xarray.h:1364) — the lru (x.3; NULL).
    pub xa_lru: u64,
}

impl<'a> XaState<'a> {
    /// `XA_STATE(name, array, index)` (xarray.h:1396-1397):
    /// `__XA_STATE(array, index, 0, 0)` — shift 0, sibs 0, xa_node =
    /// XAS_RESTART.
    pub fn new(xa: &'a XArray, index: u64) -> Self {
        Self {
            xa,
            xa_index: index,
            xa_shift: 0,
            xa_sibs: 0,
            xa_offset: 0,
            xa_pad: 0,
            xa_node: XAS_RESTART,
            xa_alloc: 0,
            xa_update: 0,
            xa_lru: 0,
        }
    }

    /// `XA_STATE_ORDER(name, array, index, order)` (xarray.h:1410-1414):
    /// xa_index = (index >> order) << order; xa_shift = order - (order
    /// % XA_CHUNK_SHIFT); xa_sibs = (1 << (order % XA_CHUNK_SHIFT)) - 1.
    pub fn new_order(xa: &'a XArray, index: u64, order: u32) -> Self {
        let chunk_shift = XA_CHUNK_SHIFT;
        Self {
            xa,
            xa_index: (index >> order) << order,
            xa_shift: (order - (order % chunk_shift)) as u8,
            xa_sibs: ((1u64 << (order % chunk_shift)) - 1) as u8,
            xa_offset: 0,
            xa_pad: 0,
            xa_node: XAS_RESTART,
            xa_alloc: 0,
            xa_update: 0,
            xa_lru: 0,
        }
    }

    /// `xas_invalid` (xarray.h:1460-1463): `(xa_node & 3) != 0`.
    #[inline]
    pub fn invalid(&self) -> bool {
        (self.xa_node & 3) != 0
    }

    /// `xas_valid` (xarray.h:1471-1474): `!xas_invalid`.
    #[inline]
    pub fn valid(&self) -> bool {
        !self.invalid()
    }

    /// `xas_error` (xarray.h:1435-1438): `xa_err(xa_node)`.
    #[inline]
    pub fn error(&self) -> i32 {
        xa_err(self.xa_node)
    }

    /// `xas_set_err` (xarray.h:1449-1452): `xa_node = XA_ERROR(err)`
    /// = xa_mk_internal(err).
    #[inline]
    pub fn set_err(&mut self, err: i64) {
        self.xa_node = xa_mk_internal(err as u64);
    }

    /// `xas_reset` (xarray.h:1515-1518): `xa_node = XAS_RESTART`.
    #[inline]
    pub fn reset(&mut self) {
        self.xa_node = XAS_RESTART;
    }

    /// `xas_retry` (xarray.h:1532-1540): zero → true; retry → reset +
    /// true; else false.
    pub fn retry(&mut self, entry: u64) -> bool {
        if xa_is_zero(entry) {
            return true;
        }
        if !xa_is_retry(entry) {
            return false;
        }
        self.reset();
        true
    }

    /// `xa_head` (xarray.h:1208-1212): `rcu_dereference_check(xa->
    /// xa_head, ...)`.
    #[inline]
    pub fn head(&self) -> u64 {
        rcu_dereference(&self.xa.xa_head)
    }

    /// `xas_reload` (xarray.h:1614-1632): re-fetch the entry at the
    /// current node/offset.
    ///
    /// # Safety
    ///
    /// If xa_node is a real node pointer, it must be valid.
    pub unsafe fn reload(&self) -> u64 {
        let node = self.xa_node;
        if node == 0 {
            return self.head();
        }
        let node_ptr = node as *const XaNode;
        if XARRAY_MULTI {
            let shift = (*node_ptr).shift;
            let offset = (self.xa_index >> (shift as u32)) & XA_CHUNK_MASK;
            let entry = xa_entry_at(node, offset);
            if !xa_is_sibling(entry) {
                return entry;
            }
            let offset = xa_to_sibling(entry);
            xa_entry_at(node, offset)
        } else {
            let offset = self.xa_offset as u64;
            xa_entry_at(node, offset)
        }
    }

    /// `set_bounds` (xarray.c:174-178): `xa_node = XAS_BOUNDS`; NULL.
    #[inline]
    fn set_bounds(&mut self) -> u64 {
        self.xa_node = XAS_BOUNDS;
        0
    }

    /// `xas_start` (xarray.c:182-203): start the walk.
    ///
    /// # Safety
    ///
    /// If xa_head is a node pointer, it must be valid.
    pub unsafe fn start(&mut self) -> u64 {
        if self.valid() {
            return self.reload();
        }
        if self.error() != 0 {
            return 0;
        }
        let entry = self.head();
        if !xa_is_node(entry) {
            if self.xa_index != 0 {
                return self.set_bounds();
            }
        } else {
            let node = xa_to_node(entry);
            let node_ptr = node as *const XaNode;
            let shift = (*node_ptr).shift;
            if (self.xa_index >> (shift as u32)) > XA_CHUNK_MASK {
                return self.set_bounds();
            }
        }
        self.xa_node = 0;
        entry
    }

    /// `xas_descend` (xarray.c:204-220): descend into `node` at the
    /// current index (following siblings).
    ///
    /// # Safety
    ///
    /// `node` must be a valid node pointer.
    pub unsafe fn descend(&mut self, node: u64) -> u64 {
        let node_ptr = node as *const XaNode;
        let mut offset = get_offset(self.xa_index, node);
        let mut entry = xa_entry_at(node, offset);
        self.xa_node = node;
        while xa_is_sibling(entry) {
            offset = xa_to_sibling(entry);
            entry = xa_entry_at(node, offset);
            if (*node_ptr).shift != 0 && xa_is_node(entry) {
                entry = XA_RETRY_ENTRY;
            }
        }
        self.xa_offset = offset as u8;
        entry
    }

    /// `xas_load` (xarray.c:237-251): load the entry at the current
    /// index (the read-path traversal).
    ///
    /// # Safety
    ///
    /// The node pointers reached must be valid.
    pub unsafe fn load(&mut self) -> u64 {
        let mut entry = self.start();
        while xa_is_node(entry) {
            let node = xa_to_node(entry);
            let node_ptr = node as *const XaNode;
            let shift = (*node_ptr).shift;
            if self.xa_shift > shift {
                break;
            }
            entry = self.descend(node);
            if shift == 0 {
                break;
            }
        }
        entry
    }

    /// `xas_move_index` (xarray.c:156-161): move the index to `offset`
    /// within the current node (clear the chunk bits, add offset <<
    /// shift).
    ///
    /// # Safety
    ///
    /// xa_node must be a valid node pointer.
    unsafe fn move_index(&mut self, offset: u64) {
        let node_ptr = self.xa_node as *const XaNode;
        let shift = (*node_ptr).shift as u32;
        self.xa_index &= !(XA_CHUNK_MASK << shift);
        self.xa_index += offset << shift;
    }

    /// `xas_next_offset` (xarray.c:163-167): `xa_offset++;
    /// xas_move_index(xa_offset)`.
    ///
    /// # Safety
    ///
    /// xa_node must be a valid node pointer.
    unsafe fn next_offset(&mut self) {
        self.xa_offset = self.xa_offset.wrapping_add(1);
        self.move_index(self.xa_offset as u64);
    }

    /// `xas_find` (xarray.c:1396-1444): find the next present entry at
    /// or after the current index (up to `max`).
    ///
    /// # Safety
    ///
    /// The node pointers reached must be valid.
    pub unsafe fn find(&mut self, max: u64) -> u64 {
        if self.error() != 0 || self.xa_node == XAS_BOUNDS {
            return 0;
        }
        if self.xa_index > max {
            return self.set_bounds();
        }
        if self.xa_node == 0 {
            self.xa_index = 1;
            return self.set_bounds();
        } else if self.xa_node == XAS_RESTART {
            let entry = self.load();
            if entry != 0 || xas_not_node(self.xa_node) {
                return entry;
            }
        } else if self.xa_offset as u64 != get_offset(self.xa_index, self.xa_node) {
            let node_ptr = self.xa_node as *const XaNode;
            if (*node_ptr).shift == 0 {
                self.xa_offset = (((self.xa_index - 1) & XA_CHUNK_MASK) + 1) as u8;
            } else {
                self.xa_offset = get_offset(self.xa_index, self.xa_node) as u8;
            }
        }
        self.next_offset();
        while self.xa_node != 0 && self.xa_index <= max {
            if self.xa_offset as u64 == XA_CHUNK_SIZE {
                let node_ptr = self.xa_node as *const XaNode;
                self.xa_offset = ((*node_ptr).offset as u64 + 1) as u8;
                self.xa_node = xa_parent(self.xa_node);
                continue;
            }
            let entry = xa_entry_at(self.xa_node, self.xa_offset as u64);
            if xa_is_node(entry) {
                self.xa_node = xa_to_node(entry);
                self.xa_offset = 0;
                continue;
            }
            if entry != 0 && !xa_is_sibling(entry) {
                return entry;
            }
            self.next_offset();
        }
        if self.xa_node == 0 {
            self.xa_node = XAS_BOUNDS;
        }
        0
    }
}

/// `get_offset` (xarray.c:145-148): `(index >> node->shift) &
/// XA_CHUNK_MASK`.
///
/// # Safety
///
/// `node` must be a valid node pointer.
#[inline]
pub unsafe fn get_offset(index: u64, node: u64) -> u64 {
    let node_ptr = node as *const XaNode;
    let shift = (*node_ptr).shift;
    (index >> (shift as u32)) & XA_CHUNK_MASK
}

/// `xa_entry` (xarray.h:1222-1228): `rcu_dereference_check(node->
/// slots[offset], ...)`. (The `xa` lockdep argument is a no-op in the
/// model.)
///
/// # Safety
///
/// `node` must be a valid node pointer; offset < XA_CHUNK_SIZE.
#[inline]
pub unsafe fn xa_entry_at(node: u64, offset: u64) -> u64 {
    let node_ptr = node as *const XaNode;
    rcu_dereference(&(*node_ptr).slots[offset as usize])
}

/// `xa_is_retry` (xarray.h:1305-1308): `entry == XA_RETRY_ENTRY`.
#[inline]
pub const fn xa_is_retry(entry: u64) -> bool {
    entry == XA_RETRY_ENTRY
}

/// `xa_zero_to_null` (xarray.c:440-443): `xa_is_zero(entry) ? NULL :
/// entry`.
#[inline]
pub const fn xa_zero_to_null(entry: u64) -> u64 {
    if xa_is_zero(entry) {
        0
    } else {
        entry
    }
}

/// `xa_parent` (xarray.h:1240-1245): `rcu_dereference_check(node->
/// parent, ...)`. (The `xa` lockdep argument is a no-op in the model.)
///
/// # Safety
///
/// `node` must be a valid node pointer.
#[inline]
pub unsafe fn xa_parent(node: u64) -> u64 {
    let node_ptr = node as *const XaNode;
    rcu_dereference(&(*node_ptr).parent)
}

/// `xas_not_node` (xarray.h:1488-1491): `((node & 3) != 0) || !node`
/// — the xa_state is not on a real node (a special tag or NULL).
#[inline]
pub const fn xas_not_node(node: u64) -> bool {
    (node & 3) != 0 || node == 0
}

// ---------------------------------------------------------------------------
// x.3 — the read-path API + the RCU read-side (include/linux/rcupdate.h
// :844-883 + lib/xarray.c:1617-1630).
//
// rcu_read_lock/unlock = preempt_disable/enable (__rcu_read_lock
// rcupdate.h:110-120 — the non-PREEMPT_RCU path). The early-boot
// payload has no scheduler/preemption → the no-op model (the recorded
// reduction: the observable behavior is identical — no preemption).
// ---------------------------------------------------------------------------

/// `rcu_read_lock` (rcupdate.h:844-852): `__rcu_read_lock()` =
/// `preempt_disable()` (rcupdate.h:110-113) + the lockdep annotations
/// (no-op at runtime). The early-boot no-scheduler model: the no-op.
#[inline]
pub fn rcu_read_lock() {}

/// `rcu_read_unlock` (rcupdate.h:875-883): `__rcu_read_unlock()` =
/// `preempt_enable()` (rcupdate.h:115-120) + the lockdep annotations.
/// The early-boot no-scheduler model: the no-op.
#[inline]
pub fn rcu_read_unlock() {}

/// `xa_load` (xarray.c:1617-1630): load the entry at `index` (the
/// read-path wrapper — XA_STATE + the rcu_read_lock + the xas_load/
/// xa_zero_to_null/xas_retry loop).
///
/// # Safety
///
/// The node pointers reached must be valid.
pub unsafe fn xa_load(xa: &XArray, index: u64) -> u64 {
    let mut xas = XaState::new(xa, index);
    rcu_read_lock();
    let mut entry = xa_zero_to_null(xas.load());
    while xas.retry(entry) {
        entry = xa_zero_to_null(xas.load());
    }
    rcu_read_unlock();
    entry
}

// ---------------------------------------------------------------------------
// x.4 — the mutation path (lib/xarray.c:68-140/:254-400/:416-961/
// :1632-1742 + lib/radix-tree.c:290-305 + include/linux/xarray.h:
// 255-281/:1482-1503/:1316-1319).
//
// THE ENVIRONMENT MODEL (the same injection discipline as design
// rcu-callback-slice.md §3/§4 — the globals the frozen logic names):
//
//   * radix_tree_node_cachep (radix-tree.c:1601, shared with the
//     radix-tree code) — the XA_NODE_CACHE global (an XaNodeCache):
//     a bounded pool + the SLUB object-freelist LIFO pop/push at this
//     granularity, plus the deterministic fail_next ENOMEM injection.
//     Allocated objects are zeroed: the baseline relies on the
//     "must only free zeroed nodes into the slab" invariant
//     (radix-tree.c:296-303), which the mirror enforces identically
//     (radix_tree_node_rcu_free zeroes before the cache free).
//   * this_cpu_read(rcu_data) — the XA_RCU_DATA global (an RcuData);
//     call_rcu enqueues the node's EMBEDDED rcu_head (the
//     private_list/rcu_head union, xarray.h:1175-1178 — the alias
//     offset 24 is a layout pin). The grace-period/batch mechanics
//     (rcu_do_batch) are the tracked deferred slice: the driver's
//     scripted GP step (advance + extract_done + invoke-in-order, the
//     rcu-crate mirror functions) is the shared model on BOTH sides
//     of the differential.
//   * xa_lock — the no-op (the single-threaded host/oracle model;
//     the qspinlock itself is mirrored and oracle-differentially
//     verified in the spinlock crate; the x.3 xa_load precedent).
//     Consequently __xas_nomem's unlock/relock legs are no-ops and
//     the call_rcu irqs-disabled argument is false (the default
//     xa_lock type = plain spin_lock, xa_flags & XA_FLAGS_LOCK_IRQ ==
//     0 in this configuration).
//
// Safety invariants for the raw-node field writes (uniform across
// this section): every node pointer is a cache allocation live for
// the duration of the operation under the (modelled) xa_lock — the
// single-mutator discipline; the pool storage is mutable (Box), so
// &mut from the shared XArray/XaNode addresses names live mutable
// storage; the offsets are the x.1 layout pins.
// ---------------------------------------------------------------------------

use core::cell::UnsafeCell;
use rcu::{call_rcu, gp::Machine, RcuData, RcuHead};

/// `__GFP_BITS_SHIFT` (gfp_types.h:293): `___GFP_LAST_BIT` = 24 at
/// this reference config (LOCKDEP=n drops ___GFP_NOLOCKDEP_BIT,
/// KASAN_HW_TAGS=n drops ___GFP_SKIP_ZERO_BIT/_KASAN_BIT — the enum
/// members are implicitly numbered, ZEROTAGS = 23 → LAST_BIT = 24;
/// the M-B.17b-era value 27 assumed LOCKDEP=y/KASAN=y and was
/// corrected through the M-B.21d differential, where the
/// XA_FLAGS_MARK aggregate-bit leg diverged).
pub const __GFP_BITS_SHIFT: u32 = 24;
/// `___GFP_DIRECT_RECLAIM` (gfp_types.h:35/:72): bit 10 = 0x400.
pub const __GFP_DIRECT_RECLAIM: u32 = 1 << 10;
/// `___GFP_KSWAPD_RECLAIM` (gfp_types.h:36): bit 11 = 0x800.
pub const __GFP_KSWAPD_RECLAIM: u32 = 1 << 11;
/// `___GFP_IO` (gfp_types.h:31): bit 6.
pub const __GFP_IO: u32 = 1 << 6;
/// `___GFP_FS` (gfp_types.h:32): bit 7.
pub const __GFP_FS: u32 = 1 << 7;
/// `___GFP_NOWARN` (gfp_types.h:38): bit 13.
pub const __GFP_NOWARN: u32 = 1 << 13;
/// `___GFP_ACCOUNT` (gfp_types.h:48): bit 22.
pub const __GFP_ACCOUNT: u32 = 1 << 22;
/// `GFP_KERNEL` (gfp_types.h:371): `__GFP_RECLAIM | __GFP_IO |
/// __GFP_FS` = 0xCC0.
pub const GFP_KERNEL: u32 = __GFP_DIRECT_RECLAIM | __GFP_KSWAPD_RECLAIM | __GFP_IO | __GFP_FS;
/// `GFP_NOWAIT` (gfp_types.h:373): `__GFP_KSWAPD_RECLAIM |
/// __GFP_NOWARN` = 0x2800.
pub const GFP_NOWAIT: u32 = __GFP_KSWAPD_RECLAIM | __GFP_NOWARN;

/// `gfpflags_allow_blocking(gfp)` (gfp.h:20-23): `!!(gfp &
/// __GFP_DIRECT_RECLAIM)`.
#[inline]
pub const fn gfpflags_allow_blocking(gfp: u32) -> bool {
    gfp & __GFP_DIRECT_RECLAIM != 0
}

/// `XA_FLAGS_MARK(mark)` (xarray.h:277-278): `1U <<
/// (__GFP_BITS_SHIFT + mark)`.
#[inline]
pub const fn xa_flags_mark(mark: u32) -> u32 {
    1u32 << (__GFP_BITS_SHIFT + mark)
}

/// `XA_MARK_0..2` / `XA_MARK_MAX` / `XA_FREE_MARK` (xarray.h:
/// 255-260): the marks are the small ints; XA_FREE_MARK = XA_MARK_0.
pub type XaMark = u32;
/// `XA_MARK_MAX` (xarray.h:259): XA_MARK_2 = 2.
pub const XA_MARK_MAX: XaMark = 2;
/// `XA_FREE_MARK` (xarray.h:260): XA_MARK_0 = 0.
pub const XA_FREE_MARK: XaMark = 0;

/// `XA_RCU_FREE` (xarray.c:254): `((struct xarray *)1)` — the
/// freed-pending marker written to node->array.
pub const XA_RCU_FREE: u64 = 1;

/// The union{private_list / rcu_head} offset (xarray.h:1175-1178):
/// shift/offset/count/nr_values (4) + pad (4) + parent (8) + array
/// (8) = 24. The container_of base for radix_tree_node_rcu_free.
pub const XA_NODE_RCU_HEAD_OFFSET: usize = 24;

/// `-ENOMEM` / `-EINVAL` / `-EBUSY` (errno.h:13/:23/:16 — the 4.9-era
/// values carried
/// by the baseline).
pub const ENOMEM_ERR: i64 = -12;
pub const EINVAL_ERR: i64 = -22;
/// `-EBUSY` (the x.5 `xa_insert` busy leg).
pub const EBUSY_ERR: i64 = -16;

/// `xa_track_free` (xarray.c:57-60): `xa->xa_flags &
/// XA_FLAGS_TRACK_FREE`.
#[inline]
pub fn xa_track_free(xa: &XArray) -> bool {
    xa.xa_flags.load(Ordering::Relaxed) & XA_FLAGS_TRACK_FREE != 0
}

/// `xa_zero_busy` (xarray.c:62-65): `xa->xa_flags &
/// XA_FLAGS_ZERO_BUSY`.
#[inline]
pub fn xa_zero_busy(xa: &XArray) -> bool {
    xa.xa_flags.load(Ordering::Relaxed) & XA_FLAGS_ZERO_BUSY != 0
}

impl XArray {
    /// `xa_marked` (xarray.h:422-425): `xa->xa_flags &
    /// XA_FLAGS_MARK(mark)`.
    #[inline]
    pub fn xa_marked(&self, mark: XaMark) -> bool {
        self.xa_flags.load(Ordering::Relaxed) & xa_flags_mark(mark) != 0
    }

    /// `xa_mark_set` (xarray.c:68-73): set XA_FLAGS_MARK(mark).
    #[inline]
    pub fn xa_mark_set(&self, mark: XaMark) {
        self.xa_flags
            .fetch_or(xa_flags_mark(mark), Ordering::Relaxed);
    }

    /// `xa_mark_clear` (xarray.c:74-78): clear XA_FLAGS_MARK(mark).
    #[inline]
    pub fn xa_mark_clear(&self, mark: XaMark) {
        self.xa_flags
            .fetch_and(!xa_flags_mark(mark), Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// The single-long bitops (asm-generic bitops on one unsigned long —
// XA_MARK_LONGS == 1): test_bit (__set_bit...) — asm-generic/bitops/
// non-atomic.h:19-64 + find_next_bit lib/find_bit.c:202-214 (the
// one-word case) + bitmap_fill/clear/empty include/linux/bitmap.h:
// 224/:234-240/:150-153 (the one-long cases).
// ---------------------------------------------------------------------------

#[inline]
fn bits_test(w: u64, off: usize) -> bool {
    w & (1u64 << off) != 0
}

#[inline]
fn bits_test_and_set(w: &mut u64, off: usize) -> bool {
    let bit = 1u64 << off;
    let old = *w & bit != 0;
    *w |= bit;
    old
}

#[inline]
fn bits_test_and_clear(w: &mut u64, off: usize) -> bool {
    let bit = 1u64 << off;
    let old = *w & bit != 0;
    *w &= !bit;
    old
}

#[inline]
fn bits_fill(w: &mut u64) {
    *w = u64::MAX; // bitmap_fill(_, XA_CHUNK_SIZE == 64)
}

#[inline]
fn bits_empty(w: u64) -> bool {
    w == 0
}

#[inline]
fn bits_clear(w: &mut u64, start: usize, len: usize) {
    if len == 0 {
        return;
    }
    let end = (start + len).min(XA_CHUNK_SIZE as usize);
    for o in start..end {
        *w &= !(1u64 << o);
    }
}

/// `find_next_bit(addr, nbits, start)` (lib/find_bit.c:202-214, the
/// one-word case): the next set bit >= start below nbits, else nbits.
#[inline]
fn bits_find_next(w: u64, nbits: usize, start: usize) -> usize {
    if start >= nbits {
        return nbits;
    }
    let masked = w & (!0u64 << start) & (!0u64 >> (XA_CHUNK_SIZE as usize - nbits));
    if masked == 0 {
        nbits
    } else {
        masked.trailing_zeros() as usize
    }
}

// ---------------------------------------------------------------------------
// The node-mark accessors (lib/xarray.c:80-113 — node_marks/
// node_get_mark/node_set_mark/node_clear_mark/node_any_mark/
// node_mark_all; the marks are the tags/marks union words).
// ---------------------------------------------------------------------------

/// `node_get_mark` (xarray.c:85-89): `test_bit(offset, node->
/// marks[mark])`.
///
/// # Safety
///
/// `node` must be a valid live node pointer; offset < 64.
#[inline]
pub unsafe fn node_get_mark(node: u64, offset: usize, mark: XaMark) -> bool {
    bits_test((*(node as *const XaNode)).tags[mark as usize][0], offset)
}

/// `node_set_mark` (xarray.c:91-96): `__test_and_set_bit`; returns
/// true if the bit was set.
///
/// # Safety
///
/// `node` must be a valid live node pointer; offset < 64.
#[inline]
pub unsafe fn node_set_mark(node: u64, offset: usize, mark: XaMark) -> bool {
    let np = node as *mut XaNode;
    bits_test_and_set(&mut (*np).tags[mark as usize][0], offset)
}

/// `node_clear_mark` (xarray.c:98-103): `__test_and_clear_bit`;
/// returns true if the bit was set.
///
/// # Safety
///
/// `node` must be a valid live node pointer; offset < 64.
#[inline]
pub unsafe fn node_clear_mark(node: u64, offset: usize, mark: XaMark) -> bool {
    let np = node as *mut XaNode;
    bits_test_and_clear(&mut (*np).tags[mark as usize][0], offset)
}

/// `node_any_mark` (xarray.c:105-108): `!bitmap_empty(marks, 64)`.
///
/// # Safety
///
/// `node` must be a valid live node pointer.
#[inline]
pub unsafe fn node_any_mark(node: u64, mark: XaMark) -> bool {
    !bits_empty((*(node as *const XaNode)).tags[mark as usize][0])
}

/// `node_mark_all` (xarray.c:110-113): `bitmap_fill(marks, 64)`.
///
/// # Safety
///
/// `node` must be a valid live node pointer.
#[inline]
pub unsafe fn node_mark_all(node: u64, mark: XaMark) {
    bits_fill(&mut (*(node as *mut XaNode)).tags[mark as usize][0]);
}

// ---------------------------------------------------------------------------
// The node slab cache — the radix_tree_node_cachep model (the global
// the frozen call sites name: kmem_cache_alloc_lru(radix_tree_node_
// cachep, xas->xa_lru, gfp) xarray.c:309/:341/:344/:378 +
// kmem_cache_free(radix_tree_node_cachep, node) radix-tree.c:303).
// ---------------------------------------------------------------------------

/// The cache pool capacity (the model's slab capacity; identical to
/// the C harness pool capacity — pool exhaustion makes the alloc
/// return NULL, the same -ENOMEM path as a real allocation failure,
/// both sides identical).
pub const XA_CACHE_CAP: usize = 128;

/// The static node pool (the model's slab pages — stable addresses,
/// id = index; the first XA_CACHE_CAP objects of the model's cache).
struct NodeSlot(UnsafeCell<XaNode>);
/// SAFETY: the single-threaded host/oracle model discipline (the
/// XaNodeCache free-stack serialises all object access — the same
/// discipline as the C harness's calloc'd pool).
unsafe impl Sync for NodeSlot {}
static XA_NODE_POOL: [NodeSlot; XA_CACHE_CAP] =
    [const { NodeSlot(UnsafeCell::new(XaNode::new())) }; XA_CACHE_CAP];

/// The cache model state (the radix_tree_node_cachep global): a
/// bounded static pool + the SLUB-object-freelist granularity (LIFO
/// head pop / head push over the pool ids). `fail_next > 0` makes
/// the next N cache allocations return NULL (the deterministic
/// ENOMEM-injection knob — both oracle sides carry the identical
/// model). The counters are dump-observable.
pub struct XaNodeCache {
    /// The active object capacity (<= XA_CACHE_CAP).
    pub cap: usize,
    /// The LIFO free stack (pool ids; free[nfree-1] is the head).
    free: [usize; XA_CACHE_CAP],
    nfree: usize,
    /// The fail injection countdown (> 0 ⇒ next allocs fail).
    pub fail_next: i32,
    /// kmem_cache_alloc successes.
    pub n_alloc: u64,
    /// kmem_cache_frees.
    pub n_free: u64,
    /// The injected allocation failures (incl. exhaustion).
    pub n_fail: u64,
}

impl XaNodeCache {
    /// The scenario init (the kmem_cache_create("radix_tree_node",
    /// ...) model): `cap` zeroed objects, the free stack ordered so
    /// the first allocations come out 0, 1, 2, ... (the harness
    /// model, both sides identical).
    pub fn rebuild(&mut self, cap: usize) {
        let cap = cap.min(XA_CACHE_CAP);
        for slot in XA_NODE_POOL.iter() {
            unsafe { *slot.0.get() = XaNode::new() };
        }
        self.cap = cap;
        self.nfree = cap;
        for i in 0..cap {
            self.free[i] = cap - 1 - i; // head = id 0 first
        }
        self.fail_next = 0;
        self.n_alloc = 0;
        self.n_free = 0;
        self.n_fail = 0;
    }

    /// `kmem_cache_alloc_lru(radix_tree_node_cachep, NULL, gfp)` —
    /// the fail knob first, then the LIFO pop. The returned object
    /// is zeroed (the rebuild zeroing + the free-zeroing invariant —
    /// radix-tree.c:296-303). 0 = NULL.
    fn alloc(&mut self) -> u64 {
        if self.fail_next > 0 {
            self.fail_next -= 1;
            self.n_fail += 1;
            return 0;
        }
        if self.nfree == 0 {
            self.n_fail += 1;
            return 0;
        }
        self.nfree -= 1;
        self.n_alloc += 1;
        self.node_of(self.free[self.nfree])
    }

    /// `kmem_cache_free(radix_tree_node_cachep, node)` — the LIFO
    /// push (the caller's contract: zeroed — radix_tree_node_rcu_
    /// free enforces it).
    fn free(&mut self, node: u64) {
        let id = self
            .id_of(node)
            .expect("kmem_cache_free of a foreign pointer");
        self.free[self.nfree] = id;
        self.nfree += 1;
        self.n_free += 1;
    }

    /// The free-stack depth (the dump's cache-reuse observability).
    pub fn free_count(&self) -> usize {
        self.nfree
    }

    /// The pool id of a node address (the dump's node identity —
    /// the pool index, both sides' stable ids).
    pub fn id_of(&self, node: u64) -> Option<usize> {
        if node == 0 || self.cap == 0 {
            return None;
        }
        let base = Self::node_of_static(0);
        let stride = core::mem::size_of::<XaNode>() as u64;
        if node < base {
            return None;
        }
        let off = node - base;
        if !off.is_multiple_of(stride) {
            return None;
        }
        let id = (off / stride) as usize;
        if id < self.cap {
            Some(id)
        } else {
            None
        }
    }

    /// The node address of a pool id.
    fn node_of_static(id: usize) -> u64 {
        XA_NODE_POOL[id].0.get() as *const XaNode as u64
    }

    /// The node address of a pool id (the dump's id → address).
    pub fn node_of(&self, id: usize) -> u64 {
        Self::node_of_static(id)
    }
}

struct CacheCell(UnsafeCell<XaNodeCache>);
/// SAFETY: the single-threaded host/oracle model — all access is
/// sequential under the (modelled) xa_lock discipline, the C
/// harness's g_node_cache global's same discipline. Never aliased
/// simultaneously (each access site is sequential).
unsafe impl Sync for CacheCell {}

/// The radix_tree_node_cachep global (xarray.c:309 etc. — the cache
/// the frozen code names directly).
static XA_NODE_CACHE: CacheCell = CacheCell(UnsafeCell::new(XaNodeCache {
    cap: 0,
    free: [0; XA_CACHE_CAP],
    nfree: 0,
    fail_next: 0,
    n_alloc: 0,
    n_free: 0,
    n_fail: 0,
}));

struct RcuCell(UnsafeCell<[RcuData; RCU_MODEL_CPUS]>);
/// SAFETY: as CacheCell (the C harness's g_rcu_data + g_rcu_cpus[]
/// globals — cpu 0 is the acting/this_cpu object every xa call_rcu
/// enqueues into; the other slots are the canonical per-cpu copies
/// the F/Q/S machine verbs address, exactly the C harness's
/// g_rcu_cpus[] geometry).
unsafe impl Sync for RcuCell {}

/// The model's CPU count (the oracle harness geometry — the C
/// harness's `g_rcu_cpus[NUM_CPUS]` with NUM_CPUS 4, design
/// rcu-grace-slice.md §1).
pub const RCU_MODEL_CPUS: usize = 4;

/// The per-cpu rcu_data globals (the C harness's g_rcu_data (cpu 0,
/// active) + g_rcu_cpus[NUM_CPUS]).
static XA_RCU_DATA: RcuCell = RcuCell(UnsafeCell::new([
    RcuData::zeroed(),
    RcuData::zeroed(),
    RcuData::zeroed(),
    RcuData::zeroed(),
]));

/// The this_cpu_read(rcu_data) global (the tree.h per-cpu rcu_data —
/// the 21c oracle harness's g_rcu_data model, shared via the rcu
/// crate's RcuData). The acting cpu 0 slot (the same object as
/// `rcu_data_cpus()[0]` — one canonical storage, mirroring the C
/// harness's cpu-0-always-active discipline).
///
/// # Safety
///
/// Single-threaded access discipline (see RcuCell).
pub fn rcu_data_this_cpu() -> &'static mut RcuData {
    unsafe { &mut (*XA_RCU_DATA.0.get())[0] }
}

/// The per-cpu rcu_data array (the C harness's g_rcu_cpus[] — the
/// canonical storage the multi-cpu machine verbs (gp_fqs's scan, the
/// Q/S witnesses) address as one slice).
///
/// # Safety
///
/// Single-threaded access discipline (see RcuCell).
pub fn rcu_data_cpus() -> &'static mut [RcuData; RCU_MODEL_CPUS] {
    unsafe { &mut *XA_RCU_DATA.0.get() }
}

struct GpCell(UnsafeCell<Machine>);
/// SAFETY: as RcuCell (the C harness's global rcu_state model).
unsafe impl Sync for GpCell {}

/// The `rcu_state` grace-period machine global (the kernel/rcu/tree.c
/// singleton the call_rcu GP-kick seam consults; M-B.26 gave
/// `call_rcu` its `&mut Machine` parameter and the harnesses pass
/// their global — this is this environment's).
static XA_GP_STATE: GpCell = GpCell(UnsafeCell::new(Machine::new()));

/// The node-cache global (the radix_tree_node_cachep model).
///
/// # Safety
///
/// Single-threaded access discipline (see CacheCell).
pub fn node_cache() -> &'static mut XaNodeCache {
    unsafe { &mut *XA_NODE_CACHE.0.get() }
}

/// The grace-period machine global (the `rcu_state` model).
///
/// # Safety
///
/// Single-threaded access discipline (see RcuCell).
pub fn gp_state() -> &'static mut Machine {
    unsafe { &mut *XA_GP_STATE.0.get() }
}

/// The environment reset for a fresh scenario: rebuild the node
/// cache with `cap` objects and zero the per-cpu rcu_data (the C
/// harness's per-scenario g_node_cache/g_rcu_data re-init), then the
/// BOOT-time cblist init (rcu_init_one/rcu_data_init — the state the
/// baseline guarantees before any call_rcu/GP work: `init` must run
/// IN PLACE on the static — the self-referential tails).
pub fn xa_env_reset(cap: usize) {
    node_cache().rebuild(cap);
    *rcu_data_this_cpu() = RcuData::zeroed();
    rcu_data_this_cpu().cblist.init();
    // The C harness's per-scenario rcu_state re-init (the GP machine
    // is plain state — no self-referential links — so replacing it is
    // sound, unlike the cblist above).
    *gp_state() = Machine::new();
}

/// `radix_tree_node_rcu_free` (radix-tree.c:290-305): the container_of
/// (the union at XA_NODE_RCU_HEAD_OFFSET), the slot/tag zeroing (the
/// "must only free zeroed nodes into the slab" memset pair), the
/// private_list INIT (the model's zero encoding), and the cache free.
/// (A SAFE fn signature — it is the fn(*mut RcuHead) callback value
/// call_rcu stores and the scripted batch invokes; the C is a plain
/// function. Its PRECONDITION — `head` is the rcu_head of a live
/// cache-allocated node whose entries are all dead — is maintained by
/// every xa_node_free/xas_destroy call site.)
pub fn radix_tree_node_rcu_free(head: *mut RcuHead) {
    let node = unsafe { (head as *mut u8).sub(XA_NODE_RCU_HEAD_OFFSET) as u64 };
    let np = node as *mut XaNode;
    unsafe {
        for s in &mut (*np).slots {
            s.store(0, Ordering::Relaxed);
        }
        for m in 0..XA_MAX_MARKS {
            (*np).tags[m][0] = 0;
        }
        (*np).private_list = [AtomicU64::new(0), AtomicU64::new(0)];
    }
    node_cache().free(node);
}

/// `xa_node_free` (xarray.c:256-261): the XA_RCU_FREE marker in
/// node->array + call_rcu of the embedded rcu_head. The irqs-argument
/// false: the default xa_lock type is a plain spin_lock (the env
/// model's call_rcu irqs state — see the section header).
///
/// # Safety
///
/// `node` must be a live cache-allocated node already detached from
/// the tree (the baseline call-site contract — xas_shrink/
/// xas_delete_node/xas_free_nodes).
pub unsafe fn xa_node_free(node: u64) {
    (*(node as *mut XaNode))
        .array
        .store(XA_RCU_FREE, Ordering::Relaxed);
    let head = (node as *mut u8).add(XA_NODE_RCU_HEAD_OFFSET) as *mut RcuHead;
    // XA_NODE_BUG_ON(!list_empty(&node->private_list)) — the model's
    // list_empty is the zero encoding, always true (a never-linked
    // list) — the check cannot fire (the same in the C harness).
    call_rcu(
        rcu_data_this_cpu(),
        head,
        Some(radix_tree_node_rcu_free),
        false,
        // rcu_is_watching() env read (kernel context): the G-4b
        // seam parameter.
        true,
        gp_state(),
    );
}

// ---------------------------------------------------------------------------
// The xa_state helpers (include/linux/xarray.h:1482-1503 + lib/
// xarray.c:148-151/:404-438/:1632-1637).
// ---------------------------------------------------------------------------

/// `xas_top` (xarray.h:1500-1503): `node <= XAS_RESTART` — the head-
/// of-tree, RESTART or BOUNDS state (0/1/3 as u64 addresses).
#[inline]
pub const fn xas_top(node: u64) -> bool {
    node <= XAS_RESTART
}

impl<'a> XaState<'a> {
    /// `xas_is_node` (xarray.h:1482-1485): `xas_valid && xa_node`.
    #[inline]
    pub fn is_node(&self) -> bool {
        self.valid() && self.xa_node != 0
    }

    /// `xas_set_offset` (xarray.c:148-151): `xa_offset =
    /// get_offset(xa_index, xa_node)`.
    ///
    /// # Safety
    ///
    /// xa_node must be a valid node pointer.
    #[inline]
    unsafe fn set_offset(&mut self) {
        self.xa_offset = get_offset(self.xa_index, self.xa_node) as u8;
    }

    /// `xas_size` (xarray.c:404-407, CONFIG_XARRAY_MULTI=y —
    /// XARRAY_MULTI the config pin): `(xa_sibs + 1) << xa_shift`.
    #[inline]
    fn size(&self) -> u64 {
        (self.xa_sibs as u64 + 1) << self.xa_shift
    }

    /// `xas_max` (xarray.c:416-430, the CONFIG_XARRAY_MULTI=y body).
    fn max(&self) -> u64 {
        let mut max = self.xa_index;
        if self.xa_shift != 0 || self.xa_sibs != 0 {
            let mask = self.size() - 1;
            max |= mask;
            if mask == max {
                max += 1;
            }
        }
        max
    }

    /// `xas_result` (xarray.c:1632-1637): the error state returns the
    /// XA_ERROR value instead of `curr`.
    fn result(&mut self, curr: u64) -> u64 {
        if self.error() != 0 {
            return self.xa_node;
        }
        curr
    }

    /// `xas_update` (xarray.c:354-360): the xa_update callback (never
    /// installed in this model — the XA_NODE_BUG_ON leg is the no-op
    /// check; see the private_list encoding note).
    ///
    /// # Safety
    ///
    /// `node` must be a valid live node pointer (the check reads it).
    #[inline]
    unsafe fn update(&self, node: u64) {
        if self.xa_update != 0 {
            // The update callback (xarray.h:1363) — no consumer in
            // this slice ever installs one (the radix-tree
            // radix_tree_preload users are the deferred page-cache
            // slice) — the else-leg's XA_NODE_BUG_ON is the no-op.
        }
        // XA_NODE_BUG_ON(node, !list_empty(&node->private_list)) —
        // cannot fire (the model encoding — see xa_node_free).
        let _ = node;
    }

    /// `xas_alloc` (xarray.c:362-400): the node from xa_alloc or the
    /// cache (the ENOMEM leg sets the error state), then the parent
    /// count++ and the full field initialisation (the zeroed-object
    /// contract covers slots/marks).
    ///
    /// # Safety
    ///
    /// If xa_node is non-NULL it is a valid live node pointer (the
    /// parent); the returned node is a fresh cache object.
    unsafe fn alloc(&mut self, shift: u32) -> u64 {
        let parent = self.xa_node;
        let mut node = self.xa_alloc;

        if self.invalid() {
            return 0;
        }

        if node != 0 {
            self.xa_alloc = 0;
        } else {
            // GFP_NOWAIT + the __GFP_ACCOUNT leg (the flag never set
            // by this slice's consumers — the branch is mirrored for
            // fidelity; the gfp value is behaviourally inert at this
            // call site — the cache model does not read it).
            let _gfp = GFP_NOWAIT
                | if self.xa.xa_flags.load(Ordering::Relaxed) & XA_FLAGS_ACCOUNT != 0 {
                    __GFP_ACCOUNT
                } else {
                    0
                };
            node = node_cache().alloc();
            if node == 0 {
                self.set_err(ENOMEM_ERR);
                return 0;
            }
        }

        let np = node as *mut XaNode;
        if parent != 0 {
            (*np).offset = self.xa_offset;
            let pp = parent as *mut XaNode;
            (*pp).count = (*pp).count.wrapping_add(1);
            // XA_NODE_BUG_ON(node, parent->count > XA_CHUNK_SIZE) —
            // the structural invariant (the baseline keeps count <=
            // 64 at every step); debug-only in the baseline.
            self.update(parent);
        }
        // XA_NODE_BUG_ON(node, shift > BITS_PER_LONG) / !list_empty —
        // no-ops (the model).
        (*np).shift = shift as u8;
        (*np).count = 0;
        (*np).nr_values = 0;
        // RCU_INIT_POINTER(node->parent, xas->xa_node) — the plain
        // init store.
        (*np).parent.store(parent, Ordering::Relaxed);
        // node->array = xas->xa — the address as u64 (the shared ref
        // derives from mutable storage — the section invariant).
        (*np)
            .array
            .store(core::ptr::from_ref(self.xa) as u64, Ordering::Relaxed);

        node
    }

    /// `xas_nomem` (xarray.c:301-317): refill xa_alloc when the state
    /// is the ENOMEM error; returns true if memory was needed and
    /// allocated.
    ///
    /// # Safety
    ///
    /// The cache global's single-threaded discipline (the section
    /// invariant).
    pub unsafe fn nomem(&mut self, gfp: u32) -> bool {
        if self.error() != ENOMEM_ERR as i32 {
            self.destroy();
            return false;
        }
        // The gfp adjustment (xarray.c:307-308) — the flag feeds the
        // slab alloc only (the cache model does not read it).
        let _gfp = gfp
            | if self.xa.xa_flags.load(Ordering::Relaxed) & XA_FLAGS_ACCOUNT != 0 {
                __GFP_ACCOUNT
            } else {
                0
            };
        let node = node_cache().alloc();
        self.xa_alloc = node;
        if node == 0 {
            return false;
        }
        (*(node as *mut XaNode)).parent.store(0, Ordering::Relaxed);
        self.reset();
        true
    }

    /// `__xas_nomem` (xarray.c:328-352): the internal variant — the
    /// lock-drop leg for blocking gfp is the no-op (the lock model).
    ///
    /// # Safety
    ///
    /// As `nomem`.
    unsafe fn nomem_internal(&mut self, gfp: u32) -> bool {
        if self.error() != ENOMEM_ERR as i32 {
            self.destroy();
            return false;
        }
        let gfp = gfp
            | if self.xa.xa_flags.load(Ordering::Relaxed) & XA_FLAGS_ACCOUNT != 0 {
                __GFP_ACCOUNT
            } else {
                0
            };
        if gfpflags_allow_blocking(gfp) {
            // xas_unlock_type / xas_lock_type — the no-op lock model;
            // the alloc itself is identical either leg.
        }
        let node = node_cache().alloc();
        self.xa_alloc = node;
        if node == 0 {
            return false;
        }
        (*(node as *mut XaNode)).parent.store(0, Ordering::Relaxed);
        self.reset();
        true
    }

    /// `xas_destroy` (xarray.c:270-281): free the xa_alloc chain
    /// SYNCHRONOUSLY (the nodes were never published — direct
    /// radix_tree_node_rcu_free, no grace period).
    ///
    /// # Safety
    ///
    /// The xa_alloc chain must be live cache nodes (the field is set
    /// only by nomem).
    pub unsafe fn destroy(&mut self) {
        let mut node = self.xa_alloc;
        while node != 0 {
            let next = (*(node as *const XaNode)).parent.load(Ordering::Relaxed);
            radix_tree_node_rcu_free((node as *mut u8).add(XA_NODE_RCU_HEAD_OFFSET) as *mut RcuHead);
            self.xa_alloc = next;
            node = next;
        }
    }

    /// `max_index` (xarray.c:433-438): the maximum index the head
    /// entry's tree can contain.
    ///
    /// # Safety
    ///
    /// If `entry` is a node it must be valid.
    unsafe fn head_max_index(entry: u64) -> u64 {
        if !xa_is_node(entry) {
            return 0;
        }
        let shift = (*(xa_to_node(entry) as *const XaNode)).shift as u32;
        (XA_CHUNK_SIZE << shift) - 1
    }

    /// `xas_expand` (xarray.c:567-632): grow the head of the tree
    /// until it can contain `xas_max`; returns the new head shift, or
    /// -ENOMEM. The CONFIG_XARRAY_MULTI=y xas_max body (the config
    /// pin).
    ///
    /// # Safety
    ///
    /// The section's node-validity + mutable-storage invariants.
    unsafe fn expand(&mut self, head: u64) -> i32 {
        let xa = self.xa;
        let head_slot = &raw const xa.xa_head as *mut AtomicU64;
        let mut node: u64 = 0;
        let mut shift: u32 = 0;
        let max = self.max();
        let mut head = head;

        if head == 0 {
            if max == 0 {
                return 0;
            }
            while (max >> shift) >= XA_CHUNK_SIZE {
                shift += XA_CHUNK_SHIFT;
            }
            return (shift + XA_CHUNK_SHIFT) as i32;
        } else if xa_is_node(head) {
            node = xa_to_node(head);
            shift = (*(node as *const XaNode)).shift as u32 + XA_CHUNK_SHIFT;
        }
        self.xa_node = 0;

        while max > Self::head_max_index(head) {
            // XA_NODE_BUG_ON(node, shift > BITS_PER_LONG) — no-op.
            node = self.alloc(shift);
            if node == 0 {
                return ENOMEM_ERR as i32;
            }

            (*(node as *mut XaNode)).count = 1;
            (*(node as *mut XaNode)).nr_values = if xa_is_value(head) { 1 } else { 0 };
            (*(node as *mut XaNode)).slots[0].store(head, Ordering::Relaxed);

            // Propagate the aggregated mark info to the new child
            // (xarray.c:599-613 — the mark_inc loop).
            let mut mark: XaMark = 0;
            loop {
                if xa_track_free(xa) && mark == XA_FREE_MARK {
                    node_mark_all(node, mark);
                    if !xa.xa_marked(mark) {
                        node_clear_mark(node, 0, mark);
                        xa.xa_mark_set(mark);
                    }
                } else if xa.xa_marked(mark) {
                    node_set_mark(node, 0, mark);
                }
                if mark == XA_MARK_MAX {
                    break;
                }
                mark += 1;
            }

            // Now that the new node is fully initialised, we can add
            // it to the tree (xarray.c:615-624).
            if xa_is_node(head) {
                let hp = xa_to_node(head) as *mut XaNode;
                (*hp).offset = 0;
                rcu_assign_pointer(head_slot_ref(&raw const (*hp).parent), node);
            }
            head = xa_mk_node(node);
            rcu_assign_pointer(head_slot_ref(head_slot), head);
            self.update(node);

            shift += XA_CHUNK_SHIFT;
        }

        self.xa_node = node;
        shift as i32
    }

    /// `xas_create` (xarray.c:647-701): create the slot for the
    /// current state (expanding the tree as needed); returns the
    /// existing contents of the slot.
    ///
    /// # Safety
    ///
    /// The section's node-validity + mutable-storage invariants.
    pub unsafe fn create(&mut self, allow_root: bool) -> u64 {
        let xa = self.xa;
        let order = self.xa_shift as u32;
        let head_slot = &raw const xa.xa_head as *mut AtomicU64;
        let mut node = self.xa_node;
        let mut slot: *mut AtomicU64;
        let mut shift: u32;
        let mut entry: u64;

        if xas_top(node) {
            entry = (*head_slot).load(Ordering::Relaxed);
            self.xa_node = 0;
            if entry == 0 && xa_zero_busy(xa) {
                entry = XA_ZERO_ENTRY;
            }
            let s = self.expand(entry);
            if s < 0 {
                return 0;
            }
            shift = s as u32;
            if shift == 0 && !allow_root {
                shift = XA_CHUNK_SHIFT;
            }
            entry = (*head_slot).load(Ordering::Relaxed);
            slot = head_slot;
        } else if self.error() != 0 {
            return 0;
        } else if node != 0 {
            let offset = self.xa_offset as usize;
            shift = (*(node as *const XaNode)).shift as u32;
            entry = (*(node as *const XaNode)).slots[offset].load(Ordering::Relaxed);
            slot = &raw mut (*(node as *mut XaNode)).slots[offset];
        } else {
            shift = 0;
            entry = (*head_slot).load(Ordering::Relaxed);
            slot = head_slot;
        }

        while shift > order {
            shift -= XA_CHUNK_SHIFT;
            if entry == 0 {
                node = self.alloc(shift);
                if node == 0 {
                    break;
                }
                if xa_track_free(xa) {
                    node_mark_all(node, XA_FREE_MARK);
                }
                rcu_assign_pointer(head_slot_ref(slot), xa_mk_node(node));
            } else if xa_is_node(entry) {
                node = xa_to_node(entry);
            } else {
                break;
            }
            entry = self.descend(node);
            slot = &raw mut (*(node as *mut XaNode)).slots[self.xa_offset as usize];
        }

        entry
    }

    /// `xas_create_range` (xarray.c:712-753): create all the slots in
    /// the range covered by the state (the goto restore/success merge
    /// into the flag).
    ///
    /// # Safety
    ///
    /// The section's node-validity + mutable-storage invariants.
    pub unsafe fn create_range(&mut self) {
        let index = self.xa_index;
        let shift = self.xa_shift;
        let sibs = self.xa_sibs;

        self.xa_index |= ((sibs as u64 + 1) << shift) - 1;
        if self.is_node() && (*(self.xa_node as *const XaNode)).shift == self.xa_shift {
            self.xa_offset |= sibs;
        }
        self.xa_shift = 0;
        self.xa_sibs = 0;

        let mut ok = false;
        loop {
            self.create(true);
            if self.error() != 0 {
                break; // goto restore
            }
            if self.xa_index <= (index | XA_CHUNK_MASK) {
                ok = true;
                break; // goto success
            }
            self.xa_index -= XA_CHUNK_SIZE;

            loop {
                let node = self.xa_node;
                let np = node as *const XaNode;
                if (*(np)).shift >= shift {
                    break;
                }
                self.xa_node = (*(np)).parent.load(Ordering::Relaxed);
                self.xa_offset = ((*(np)).offset).wrapping_sub(1);
                if (*(np)).offset != 0 {
                    break;
                }
            }
        }

        // restore: (xarray.c:743-747) restore shift/sibs/index.
        // success: (xarray.c:748-752) index + the offset recompute.
        self.xa_shift = shift;
        self.xa_sibs = sibs;
        self.xa_index = index;
        if ok && self.xa_node != 0 {
            self.set_offset();
        }
    }

    /// `update_node` (xarray.c:755-768): the count/values delta; a
    /// negative count triggers xas_delete_node.
    ///
    /// # Safety
    ///
    /// `node` is NULL or a valid live node pointer.
    unsafe fn update_node(&mut self, node: u64, count: i32, values: i32) {
        if node == 0 || (count == 0 && values == 0) {
            return;
        }
        let np = node as *mut XaNode;
        (*np).count = ((*np).count as i32 + count) as u8;
        (*np).nr_values = ((*np).nr_values as i32 + values) as u8;
        // XA_NODE_BUG_ON(count > 64 / nr_values > 64) — the baseline
        // structural invariants (debug-only; the fuzz maintains).
        self.update(node);
        if count < 0 {
            self.delete_node();
        }
    }

    /// `xas_shrink` (xarray.c:445-480): collapse single-entry child
    /// nodes up from the state's node (called from xas_delete_node
    /// for the root).
    ///
    /// # Safety
    ///
    /// The section's node-validity + mutable-storage invariants.
    unsafe fn shrink(&mut self) {
        let xa = self.xa;
        let head_slot = &raw const xa.xa_head as *mut AtomicU64;
        let mut node = self.xa_node;

        loop {
            // XA_NODE_BUG_ON(node->count > XA_CHUNK_SIZE) — no-op.
            if (*(node as *const XaNode)).count != 1 {
                break;
            }
            let mut entry = (*(node as *const XaNode)).slots[0].load(Ordering::Relaxed);
            if entry == 0 {
                break;
            }
            if !xa_is_node(entry) && (*(node as *const XaNode)).shift != 0 {
                break;
            }
            if xa_zero_busy(xa) {
                entry = xa_zero_to_null(entry);
            }
            self.xa_node = XAS_BOUNDS;

            // RCU_INIT_POINTER(xa->xa_head, entry) — the plain init.
            (*head_slot).store(entry, Ordering::Relaxed);
            if xa_track_free(xa) && !node_get_mark(node, 0, XA_FREE_MARK) {
                xa.xa_mark_clear(XA_FREE_MARK);
            }

            (*(node as *mut XaNode)).count = 0;
            (*(node as *mut XaNode)).nr_values = 0;
            if !xa_is_node(entry) {
                (*(node as *mut XaNode)).slots[0].store(XA_RETRY_ENTRY, Ordering::Relaxed);
            }
            self.update(node);
            xa_node_free(node);
            if !xa_is_node(entry) {
                break;
            }
            node = xa_to_node(entry);
            (*(node as *mut XaNode)).parent.store(0, Ordering::Relaxed);
        }
    }

    /// `xas_delete_node` (xarray.c:489-520): delete the state's node
    /// upward while it stays empty (the root empties the head); else
    /// shrink at the root.
    ///
    /// # Safety
    ///
    /// The section's node-validity + mutable-storage invariants.
    unsafe fn delete_node(&mut self) {
        let mut node = self.xa_node;

        loop {
            // XA_NODE_BUG_ON(node->count > XA_CHUNK_SIZE) — no-op.
            if (*(node as *const XaNode)).count != 0 {
                break;
            }

            let parent = (*(node as *const XaNode)).parent.load(Ordering::Relaxed); // xa_parent_locked
            self.xa_node = parent;
            self.xa_offset = (*(node as *const XaNode)).offset;
            xa_node_free(node);

            if parent == 0 {
                head_slot_ptr(self.xa).store(0, Ordering::Relaxed); // xas->xa->xa_head = NULL
                self.xa_node = XAS_BOUNDS;
                return;
            }

            (*(parent as *mut XaNode)).slots[self.xa_offset as usize].store(0, Ordering::Relaxed); // parent->slots[...] = NULL
            (*(parent as *mut XaNode)).count = ((*(parent as *mut XaNode)).count).wrapping_sub(1);
            // XA_NODE_BUG_ON(parent->count > XA_CHUNK_SIZE) — no-op.
            node = parent;
            self.update(node);
        }

        if (*(node as *const XaNode)).parent.load(Ordering::Relaxed) == 0 {
            self.shrink();
        }
    }

    /// `xas_free_nodes` (xarray.c:531-561): free `top` and everything
    /// below it (post-order), replacing every entry with the retry
    /// marker for the RCU walkers.
    ///
    /// # Safety
    ///
    /// `top` must be a live node already detached from the tree; the
    /// section's node-validity invariants.
    unsafe fn free_nodes(&mut self, top: u64) {
        let mut offset: usize = 0;
        let mut node = top;

        loop {
            let entry = (*(node as *const XaNode)).slots[offset].load(Ordering::Relaxed); // xa_entry_locked

            if (*(node as *const XaNode)).shift != 0 && xa_is_node(entry) {
                node = xa_to_node(entry);
                offset = 0;
                continue;
            }
            if entry != 0 {
                // RCU_INIT_POINTER(node->slots[offset], XA_RETRY_ENTRY)
                (*(node as *mut XaNode)).slots[offset].store(XA_RETRY_ENTRY, Ordering::Relaxed);
            }
            offset += 1;
            while offset == XA_CHUNK_SIZE as usize {
                let parent = (*(node as *const XaNode)).parent.load(Ordering::Relaxed); // xa_parent_locked
                offset = (*(node as *const XaNode)).offset as usize + 1;
                (*(node as *mut XaNode)).count = 0;
                (*(node as *mut XaNode)).nr_values = 0;
                self.update(node);
                xa_node_free(node);
                if node == top {
                    return;
                }
                node = parent;
            }
        }
    }

    /// `xas_squash_marks` (xarray.c:120-140): merge the marks of the
    /// sibling range onto the first entry.
    ///
    /// # Safety
    ///
    /// xa_node must be a valid live node pointer.
    unsafe fn squash_marks(&self) {
        let mut mark: XaMark = 0;
        let limit = self.xa_offset as usize + self.xa_sibs as usize + 1;

        loop {
            let w = &mut (*(self.xa_node as *mut XaNode)).tags[mark as usize][0];
            let off = self.xa_offset as usize;
            let sibs = self.xa_sibs as usize;
            if bits_find_next(*w, limit, off + 1) != limit {
                *w |= 1u64 << off; // __set_bit(xa_offset, marks)
                bits_clear(w, off + 1, sibs); // bitmap_clear(xa_offset+1, sibs)
            }
            if mark == XA_MARK_MAX {
                break;
            }
            mark += 1; // mark_inc
        }
    }

    /// `xas_store` (xarray.c:783-855): store `entry` at the state's
    /// position (multi-index via the shift/sibs fields); returns the
    /// old first entry.
    ///
    /// # Safety
    ///
    /// The section's node-validity + mutable-storage invariants.
    pub unsafe fn store(&mut self, mut entry: u64) -> u64 {
        let head_slot = &raw const self.xa.xa_head as *mut AtomicU64;
        let mut slot: *mut AtomicU64 = head_slot;
        let mut count: i32 = 0;
        let mut values: i32 = 0;
        let mut first: u64;
        let value = xa_is_value(entry);

        if entry != 0 {
            // allow_root: !xa_is_node(entry) && !xa_is_zero(entry)
            let allow_root = !xa_is_node(entry) && !xa_is_zero(entry);
            first = self.create(allow_root);
        } else {
            first = self.load();
        }

        if self.invalid() {
            return first;
        }
        let node = self.xa_node;
        if node != 0 && (self.xa_shift as u32) < (*(node as *const XaNode)).shift as u32 {
            self.xa_sibs = 0;
        }
        if first == entry && self.xa_sibs == 0 {
            return first;
        }

        let mut next = first;
        let mut offset = self.xa_offset as usize;
        let max = self.xa_offset as usize + self.xa_sibs as usize;
        if node != 0 {
            slot = &raw mut (*(node as *mut XaNode)).slots[offset];
            if self.xa_sibs != 0 {
                self.squash_marks();
            }
        }
        if entry == 0 {
            self.init_marks();
        }

        loop {
            // rcu_assign_pointer(*slot, entry) — the release store
            // (the mark clearing above appears before it).
            rcu_assign_pointer(head_slot_ref(slot), entry);
            if xa_is_node(next) && (node == 0 || (*(node as *const XaNode)).shift != 0) {
                self.free_nodes(xa_to_node(next));
            }
            if node == 0 {
                break;
            }
            // count += !next - !entry; values += !xa_is_value(first) - !value
            count += (next == 0) as i32 - (entry == 0) as i32;
            values += (!xa_is_value(first)) as i32 - (!value) as i32;
            if entry != 0 {
                if offset == max {
                    break;
                }
                if !xa_is_sibling(entry) {
                    entry = xa_mk_sibling(self.xa_offset as u64);
                }
            } else {
                if offset == XA_CHUNK_MASK as usize {
                    break;
                }
            }
            offset += 1;
            next = (*(node as *const XaNode)).slots[offset].load(Ordering::Relaxed); // xa_entry_locked(node, ++offset)
            if !xa_is_sibling(next) {
                if entry == 0 && offset > max {
                    break;
                }
                first = next;
            }
            slot = slot.wrapping_add(1); // slot++ (the node's slots array)
        }

        self.update_node(node, count, values);
        first
    }

    /// `xas_get_mark` (xarray.c:865-873): the mark state at the
    /// position (the head case: the array aggregate).
    ///
    /// # Safety
    ///
    /// xa_node must be a valid live node pointer when set.
    pub unsafe fn get_mark(&self, mark: XaMark) -> bool {
        if self.invalid() {
            return false;
        }
        if self.xa_node == 0 {
            return self.xa.xa_marked(mark);
        }
        node_get_mark(self.xa_node, self.xa_offset as usize, mark)
    }

    /// `xas_set_mark` (xarray.c:884-902): set the mark upward (the
    /// already-set early return; the array aggregate at the top).
    ///
    /// # Safety
    ///
    /// xa_node must be a valid live node pointer when set.
    pub unsafe fn set_mark(&self, mark: XaMark) {
        if self.invalid() {
            return;
        }
        let mut node = self.xa_node;
        let mut offset = self.xa_offset as usize;

        while node != 0 {
            if node_set_mark(node, offset, mark) {
                return;
            }
            offset = (*(node as *const XaNode)).offset as usize;
            node = (*(node as *const XaNode)).parent.load(Ordering::Relaxed); // xa_parent_locked
        }

        if !self.xa.xa_marked(mark) {
            self.xa.xa_mark_set(mark);
        }
    }

    /// `xas_clear_mark` (xarray.c:913-934): clear the mark upward
    /// (the already-clear / any-mark early returns; the array
    /// aggregate at the top).
    ///
    /// # Safety
    ///
    /// xa_node must be a valid live node pointer when set.
    pub unsafe fn clear_mark(&self, mark: XaMark) {
        if self.invalid() {
            return;
        }
        let mut node = self.xa_node;
        let mut offset = self.xa_offset as usize;

        while node != 0 {
            if !node_clear_mark(node, offset, mark) {
                return;
            }
            if node_any_mark(node, mark) {
                return;
            }
            offset = (*(node as *const XaNode)).offset as usize;
            node = (*(node as *const XaNode)).parent.load(Ordering::Relaxed); // xa_parent_locked
        }

        if self.xa.xa_marked(mark) {
            self.xa.xa_mark_clear(mark);
        }
    }

    /// `xas_init_marks` (xarray.c:947-961): the mark initialisation
    /// for a new entry (the track-free case sets XA_FREE_MARK, all
    /// others clear).
    ///
    /// # Safety
    ///
    /// xa_node must be a valid live node pointer when set.
    unsafe fn init_marks(&self) {
        let mut mark: XaMark = 0;
        loop {
            if xa_track_free(self.xa) && mark == XA_FREE_MARK {
                self.set_mark(mark);
            } else {
                self.clear_mark(mark);
            }
            if mark == XA_MARK_MAX {
                break;
            }
            mark += 1; // mark_inc
        }
    }
}

/// The `&AtomicU64` view of a raw slot pointer for
/// rcu_assign_pointer (the mutable-storage section invariant — the
/// RCU-pointer slots are the AtomicU64 storages of live objects).
///
/// # Safety
///
/// `slot` must be derived from a live object's AtomicU64 field.
#[inline]
unsafe fn head_slot_ref<'s>(slot: *const AtomicU64) -> &'s AtomicU64 {
    &*slot
}

/// The mutable `xa_head` storage view (the same invariant).
///
/// # Safety
///
/// The &XArray derives from mutable storage (the section invariant).
#[inline]
unsafe fn head_slot_ptr<'s>(xa: &XArray) -> &'s AtomicU64 {
    &*(&raw const xa.xa_head as *const AtomicU64)
}

/// `xa_is_advanced` (xarray.h:1316-1319): `xa_is_internal(entry) &&
/// entry <= XA_RETRY_ENTRY`.
#[inline]
pub const fn xa_is_advanced(entry: u64) -> bool {
    xa_is_internal(entry) && entry <= XA_RETRY_ENTRY
}

// ---------------------------------------------------------------------------
// The mutation API wrappers (lib/xarray.c:1651-1679/:1697-1742). The
// xa_lock/xa_unlock legs are the no-op model (the section header).
// ---------------------------------------------------------------------------

/// `__xa_erase` (xarray.c:1651-1656): XA_STATE + the xas_store(NULL)
/// + the xas_result.
///
/// # Safety
///
/// The section's node-validity invariants (through the store).
pub unsafe fn __xa_erase(xa: &XArray, index: u64) -> u64 {
    let mut xas = XaState::new(xa, index);
    let curr = xas.store(0);
    xas.result(xa_zero_to_null(curr))
}

/// `xa_erase` (xarray.c:1670-1679): the xa_lock-wrapped __xa_erase.
///
/// # Safety
///
/// As `__xa_erase`.
pub unsafe fn xa_erase(xa: &XArray, index: u64) -> u64 {
    // xa_lock(xa) / xa_unlock(xa) — the no-op model.
    __xa_erase(xa, index)
}

/// `__xa_store` (xarray.c:1697-1728): the advanced-entry rejection
/// (the WARN_ON_ONCE leg — the return-without-store is the modelled
/// control flow, the warn site lives in the oracle's model), the
/// track-free zero substitution, the xas_store/__xas_nomem retry
/// loop + the FREE_MARK clear per pass, and the xas_result.
///
/// # Safety
///
/// The section's node-validity invariants (through the store).
pub unsafe fn __xa_store(xa: &XArray, index: u64, entry: u64, gfp: u32) -> u64 {
    let mut xas = XaState::new(xa, index);
    let mut entry = entry;
    let mut curr;

    if xa_is_advanced(entry) {
        // WARN_ON_ONCE(xa_is_advanced(entry)); return XA_ERROR(-EINVAL)
        return xa_mk_internal(EINVAL_ERR as u64);
    }
    if xa_track_free(xa) && entry == 0 {
        entry = XA_ZERO_ENTRY;
    }

    loop {
        curr = xas.store(entry);
        if xa_track_free(xa) {
            xas.clear_mark(XA_FREE_MARK);
        }
        if !xas.nomem_internal(gfp) {
            break;
        }
    }

    xas.result(xa_zero_to_null(curr))
}

/// `xa_store` (xarray.c:1734-1742): the xa_lock-wrapped __xa_store.
///
/// # Safety
///
/// As `__xa_store`.
pub unsafe fn xa_store(xa: &XArray, index: u64, entry: u64, gfp: u32) -> u64 {
    // xa_lock(xa) / xa_unlock(xa) — the no-op model.
    __xa_store(xa, index, entry, gfp)
}

// ---------------------------------------------------------------------------
// The cmpxchg/insert family (lib/xarray.c:1746-1826, x.5 /
// M-B.18f.4a). The xa_lock/xa_unlock legs are the no-op model; the
// WARN_ON_ONCE legs' counters live in the oracle model (the 21d
// precedent).
// ---------------------------------------------------------------------------

/// `__xa_cmpxchg_raw` (xarray.c:1775-1797): the advanced-entry
/// rejection (the WARN leg — the modelled return), the
/// load/compare/store, the track-free FREE_MARK clear on the
/// NULL→entry transition, the `__xas_nomem` retry loop + the
/// xas_result. NO zero-substitution for `entry` (unlike the store —
/// a cmpxchg-to-NULL ERASES; the C asymmetry, pinned by the
/// x5-cmpxchg scenarios).
///
/// # Safety
///
/// The section's node-validity invariants (through the store).
pub unsafe fn __xa_cmpxchg_raw(xa: &XArray, index: u64, old: u64, entry: u64, gfp: u32) -> u64 {
    let mut xas = XaState::new(xa, index);
    let mut curr;

    if xa_is_advanced(entry) {
        // WARN_ON_ONCE(xa_is_advanced(entry)); return XA_ERROR(-EINVAL)
        return xa_mk_internal(EINVAL_ERR as u64);
    }

    loop {
        curr = xas.load();
        if curr == old {
            xas.store(entry);
            if xa_track_free(xa) && entry != 0 && curr == 0 {
                xas.clear_mark(XA_FREE_MARK);
            }
        }
        if !xas.nomem_internal(gfp) {
            break;
        }
    }

    xas.result(curr)
}

/// `__xa_cmpxchg` (xarray.c:1764-1773): the raw cmpxchg through
/// `xa_zero_to_null` (the reserved-entry view: a zero entry reads
/// NULL — the caller's success test then sees a FALSE success on a
/// reserved slot; faithful, the x5-insert-matrix pins it).
///
/// # Safety
///
/// As [`__xa_cmpxchg_raw`].
pub unsafe fn __xa_cmpxchg(xa: &XArray, index: u64, old: u64, entry: u64, gfp: u32) -> u64 {
    xa_zero_to_null(__xa_cmpxchg_raw(xa, index, old, entry, gfp))
}

/// `xa_cmpxchg` (xarray.h:692-704): the xa_lock-wrapped __xa_cmpxchg
/// (the `might_alloc` leg is a no-op here).
///
/// # Safety
///
/// As [`__xa_cmpxchg_raw`].
pub unsafe fn xa_cmpxchg(xa: &XArray, index: u64, old: u64, entry: u64, gfp: u32) -> u64 {
    // xa_lock(xa) / xa_unlock(xa) — the no-op model.
    __xa_cmpxchg(xa, index, old, entry, gfp)
}

/// `__xa_insert` (xarray.c:1812-1825): the NULL→ZERO_ENTRY
/// substitution, the raw cmpxchg against a NULL old, the
/// `0 | -EBUSY | xa_err` decode (the reserved-entry EBUSY, the
/// ENOMEM passthrough).
///
/// # Safety
///
/// As [`__xa_cmpxchg_raw`].
pub unsafe fn __xa_insert(xa: &XArray, index: u64, entry: u64, gfp: u32) -> i32 {
    let mut entry = entry;
    if entry == 0 {
        entry = XA_ZERO_ENTRY;
    }
    let curr = __xa_cmpxchg_raw(xa, index, 0, entry, gfp);
    let errno = xa_err(curr);
    if errno != 0 {
        return errno;
    }
    if curr != 0 {
        EBUSY_ERR as i32
    } else {
        0
    }
}

/// `xa_insert` (xarray.h:778-789): the xa_lock-wrapped __xa_insert.
///
/// # Safety
///
/// As [`__xa_cmpxchg_raw`].
pub unsafe fn xa_insert(xa: &XArray, index: u64, entry: u64, gfp: u32) -> i32 {
    // xa_lock(xa) / xa_unlock(xa) — the no-op model.
    __xa_insert(xa, index, entry, gfp)
}

// ---------------------------------------------------------------------------
// The scripted GP step — the rcu_core()/rcu_advance_cbs()/rcu_do_batch()
// analogue for this phase (design rcu-callback-slice.md §3: the softirq
// machinery is the tracked deferred slice; this step is the SHARED
// model on both sides of the xarray oracle: the C harness implements
// the identical sequence over the FROZEN rcu_segcblist functions —
// the 21c oracle proves those functions).
//
// One step, in the baseline's rcu_advance_cbs + rcu_do_batch order
// (kernel/rcu/tree.c:1216-1232 + the do_batch extract): (1) bump the
// root gp counter one GP (the scripted GP completes); (2)
// rcu_segcblist_advance against that poll state; (3)
// rcu_segcblist_accelerate classifying the rest (tree.c:1163-1165
// get_state_synchronize_rcu_full + rcu_segcblist_accelerate — the
// snapshot's `norm` is rcu_seq_snap of the gp counter: modelled from
// the SAME scripted counter, the tree.c:3497-3501 note's
// rcu_state-vs-root-rnp distinction collapsed — recorded), the
// `exp` leg from the always-zero expedited_sequence; (4) extract the
// DONE segment and invoke in list order. Returns the invoked count.
// Consequence (faithful): a callback enqueued between steps is
// invoked at the SECOND step after its enqueue (accelerate stamps
// snap(clock) = clock + GP boundary; the next advance completes it).
// ---------------------------------------------------------------------------

/// The scripted grace-period step (the section header).
///
/// # Safety
///
/// The environment globals' single-threaded discipline + the
/// pending-callback chain's validity (the invariant every xa_node_free
/// call maintains).
pub unsafe fn xa_gp_step(gp_seq: &mut u64) -> u64 {
    *gp_seq = gp_seq.wrapping_add(rcu::RCU_SEQ_GP);
    let rdp = rcu_data_this_cpu();
    rdp.cblist.advance(&rcu::GpPollState {
        root_gp_seq: *gp_seq,
        expedited_sequence: 0,
    });
    // The rcu_accelerate_cbs leg (tree.c:1163): gs from
    // get_state_synchronize_rcu_full — the model's norm snapshot is
    // rcu_seq_snap of the scripted clock; the expedited counter is
    // the constant 0, so its snap is the constant too.
    let gs = rcu::RcuGpSeq {
        norm: rcu::rcu_seq_snap(*gp_seq),
        exp: rcu::rcu_seq_snap(0),
    };
    rdp.cblist.accelerate(&gs);
    let mut cbs = rcu::RcuCblist {
        head: core::ptr::null_mut(),
        tail: core::ptr::null_mut(),
        len: 0,
    };
    cbs.tail = &raw mut cbs.head;
    rdp.cblist.extract_done_cbs(&mut cbs);
    // The invoke loop (tree.c:2638-2660): the drain is UNLIMITED at
    // this phase (no softirq budget/time breaks — the seam; the C
    // harness's batch drains the extracted list identically). The
    // WRITE_ONCE(rhp->func, 0L) before the call (tree.c:2655) is
    // mirrored (a double-invoked head would NULL-deref — faithful).
    let mut invoked: u64 = 0;
    loop {
        let head = cbs.dequeue();
        if head.is_null() {
            break;
        }
        let f = (*head)
            .func
            .expect("the scripted batch: every queued cb has a func");
        (*head).func = None;
        f(head);
        invoked += 1;
    }
    // The tail (tree.c:2690-2692): requeue any uninvoked remainder
    // (the full drain leaves rcl empty — the guard returns) and
    // subtract the invoked count from the pending total.
    rdp.cblist.insert_done_cbs(&mut cbs);
    rdp.cblist.add_len(-(invoked as i64));
    invoked
}
