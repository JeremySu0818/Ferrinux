// SPDX-License-Identifier: GPL-2.0-only
//! M-B.22b — the vmap_area heap substrate (design
//! `docs/design/vmap-area-allocator.md` §4).
//!
//! The generic machinery the M-B.20e.1 wrapper family needs but for
//! MULTIPLE containers: the global free heap (augmented — the
//! oracle-proven [`crate::VmapAreaState`]), the per-node `busy`/`lazy`
//! rb_lists and the decay scratch tree (plain). The family lands ONCE
//! here, parameterized by `(tree, head)` over the shared area arena
//! (design §4.2: one C `vmap_area` lives in exactly one container at a
//! time, so one arena + one `subtree_max_size` home is faithful);
//! [`crate::VmapAreaState`] is the thin single-head caller (its frozen
//! oracle re-run — `tools/oracle/va-wrapper/run.sh` — is the
//! byte-identity gate on this refactor).
//!
//! # The list model (list.h semantics, the C write order preserved)
//!
//! An entry is its area id; a HEAD is a table slot referenced by a
//! tagged value (`HEAD_BIT | index`) — the crate's `LIST_HEAD`
//! sentinel is the single-head table's self-reference. The area
//! `list_next`/`list_prev` fields hold area ids or head refs (the C's
//! embedded `list_head` pointing at a head struct ≡ the ref).

use crate::{VaLinks, VmapArea, VmapAugment};
use rbtree::{RbTree, NODE_NONE};

/// The head-ref tag (bit 31). Area ids are `< CAP ≪ HEAD_BIT`; the
/// crate's `LIST_HEAD` sentinel decodes to index `0x7FFFFFFF` — only
/// ever consulted by a single-head table that ignores the index.
pub const HEAD_BIT: u32 = 1 << 31;

/// The head ref for table index `h`.
pub const fn head_ref(h: u32) -> u32 {
    HEAD_BIT | h
}

/// The head-ref test.
pub const fn is_head_ref(x: u32) -> bool {
    x & HEAD_BIT != 0
}

/// The head table: the `struct list_head` sentinels the lists hang off
/// (the C heads live in the global, the `vmap_node` fields and the
/// stack — here they live in indexed slots).
pub trait HeadTable {
    /// The head slot's `(next, prev)`.
    fn head_of(&self, href: u32) -> (u32, u32);
    /// The head slot store.
    fn set_head_of(&mut self, href: u32, next: u32, prev: u32);
}

/// A single head (the `VmapAreaState`'s `free_vmap_area_list` ≡ the
/// self-referencing `LIST_HEAD` INIT_LIST_HEAD :51-56 state; any ref
/// routes here — the single-head table ignores the index).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadSlot {
    pub next: u32,
    pub prev: u32,
}

impl HeadSlot {
    /// The `LIST_HEAD(name)` / post-`INIT_LIST_HEAD` state.
    pub const fn init(href: u32) -> Self {
        Self {
            next: href,
            prev: href,
        }
    }
}

impl HeadTable for HeadSlot {
    fn head_of(&self, _href: u32) -> (u32, u32) {
        (self.next, self.prev)
    }
    fn set_head_of(&mut self, _href: u32, next: u32, prev: u32) {
        self.next = next;
        self.prev = prev;
    }
}

impl HeadTable for [HeadSlot] {
    fn head_of(&self, href: u32) -> (u32, u32) {
        let h = self[(href & !HEAD_BIT) as usize];
        (h.next, h.prev)
    }
    fn set_head_of(&mut self, href: u32, next: u32, prev: u32) {
        let i = (href & !HEAD_BIT) as usize;
        self[i].next = next;
        self[i].prev = prev;
    }
}

/// The multi-head table (the allocator's heads: the global free list,
/// the per-node busy/lazy/purge rb_list heads + purge_list, the 256
/// pools per node, the two transient stack LIST_HEADs — the design
/// §4.2 index scheme). The head-ref index space:
///
/// - `0` — `free_vmap_area_list` (:910);
/// - `1 + n` — node n's `busy.head`; `1 + NN + n` — `lazy.head`;
///   `1 + 2·NN + n` — `purge_list` (all :966-972);
/// - `1 + 3·NN + 256·n + i` — node n's `pool[i].head` (:961,
///   :949-952);
/// - `1 + 3·NN + 256·NN` — the DECAY transient (`decay_va_pool_node`'s
///   `LIST_HEAD(decay_list)` :2246); `+1` — the LOCAL transient
///   (the `purge_vmap_node` `local_list` :2324). The transients are
///   SAFE as single slots: the scripted purge/decay choreography is
///   SEQUENTIAL (design §4.2 invariant).
pub struct VaHeads<const NN: usize> {
    /// `free_vmap_area_list` (:910).
    pub free: HeadSlot,
    /// The per-node `busy.head` (the `rb_list` :966).
    pub busy: [HeadSlot; NN],
    /// The per-node `lazy.head` (:967).
    pub lazy: [HeadSlot; NN],
    /// The per-node `purge_list` (:972).
    pub purge: [HeadSlot; NN],
    /// The per-node `pool[i].head` (:961).
    pub pool: [[HeadSlot; crate::MAX_VA_SIZE_PAGES]; NN],
    /// The DECAY transient head.
    pub decay: HeadSlot,
    /// The LOCAL transient head.
    pub local: HeadSlot,
    /// The TMP transient head (the `decay_va_pool_node` per-pool
    /// `tmp_list` :2250 — the third sequential-scratch list; decay
    /// runs one pool at a time so a single slot suffices).
    pub tmp: HeadSlot,
}

impl<const NN: usize> VaHeads<NN> {
    /// The head-ref index of node `n`'s busy head.
    pub const fn busy_idx(n: usize) -> u32 {
        1 + n as u32
    }
    /// The head-ref index of node `n`'s lazy head.
    pub const fn lazy_idx(n: usize) -> u32 {
        1 + NN as u32 + n as u32
    }
    /// The head-ref index of node `n`'s purge list.
    pub const fn purge_idx(n: usize) -> u32 {
        1 + 2 * NN as u32 + n as u32
    }
    /// The head-ref index of node `n`'s pool `i`.
    pub const fn pool_idx(n: usize, i: usize) -> u32 {
        1 + 3 * NN as u32 + crate::MAX_VA_SIZE_PAGES as u32 * n as u32 + i as u32
    }
    /// The DECAY transient index.
    pub const fn decay_idx() -> u32 {
        1 + 3 * NN as u32 + crate::MAX_VA_SIZE_PAGES as u32 * NN as u32
    }
    /// The LOCAL transient index.
    pub const fn local_idx() -> u32 {
        Self::decay_idx() + 1
    }
    /// The TMP transient index.
    pub const fn tmp_idx() -> u32 {
        Self::local_idx() + 1
    }
}

impl<const NN: usize> VaHeads<NN> {
    /// The post-`vmap_init_nodes` state: every head self-linked (the
    /// :5486/:5491/:5494 INIT_LIST_HEAD loop — the heads ALL live,
    /// unlike the M-B.19b window model's sentinel flags).
    pub const fn new() -> Self {
        let mut h = Self {
            free: HeadSlot::init(head_ref(0)),
            busy: [HeadSlot::init(0); NN],
            lazy: [HeadSlot::init(0); NN],
            purge: [HeadSlot::init(0); NN],
            pool: [[HeadSlot::init(0); crate::MAX_VA_SIZE_PAGES]; NN],
            decay: HeadSlot::init(0),
            local: HeadSlot::init(0),
            tmp: HeadSlot::init(0),
        };
        let mut n = 0;
        while n < NN {
            h.busy[n] = HeadSlot::init(head_ref(Self::busy_idx(n)));
            h.lazy[n] = HeadSlot::init(head_ref(Self::lazy_idx(n)));
            h.purge[n] = HeadSlot::init(head_ref(Self::purge_idx(n)));
            let mut i = 0;
            while i < crate::MAX_VA_SIZE_PAGES {
                h.pool[n][i] = HeadSlot::init(head_ref(Self::pool_idx(n, i)));
                i += 1;
            }
            n += 1;
        }
        h.decay = HeadSlot::init(head_ref(Self::decay_idx()));
        h.local = HeadSlot::init(head_ref(Self::local_idx()));
        h.tmp = HeadSlot::init(head_ref(Self::tmp_idx()));
        h
    }
}

impl<const NN: usize> Default for VaHeads<NN> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const NN: usize> HeadTable for VaHeads<NN> {
    fn head_of(&self, href: u32) -> (u32, u32) {
        let s = self.slot(href);
        (s.next, s.prev)
    }
    fn set_head_of(&mut self, href: u32, next: u32, prev: u32) {
        let idx = (href & !HEAD_BIT) as usize;
        let slot = Self::slot_mut_bounded(self, idx);
        slot.next = next;
        slot.prev = prev;
    }
}

impl<const NN: usize> VaHeads<NN> {
    fn slot(&self, href: u32) -> &HeadSlot {
        let idx = (href & !HEAD_BIT) as usize;
        if idx == 0 {
            &self.free
        } else if idx <= NN {
            &self.busy[idx - 1]
        } else if idx <= 2 * NN {
            &self.lazy[idx - 1 - NN]
        } else if idx <= 3 * NN {
            &self.purge[idx - 1 - 2 * NN]
        } else if idx <= 3 * NN + crate::MAX_VA_SIZE_PAGES * NN {
            let k = idx - 1 - 3 * NN;
            &self.pool[k / crate::MAX_VA_SIZE_PAGES][k % crate::MAX_VA_SIZE_PAGES]
        } else if idx as u32 == Self::decay_idx() {
            &self.decay
        } else if idx as u32 == Self::local_idx() {
            &self.local
        } else {
            assert!(
                idx as u32 == Self::tmp_idx(),
                "head index {idx} out of range"
            );
            &self.tmp
        }
    }
    fn slot_mut_bounded(s: &mut Self, idx: usize) -> &mut HeadSlot {
        // The same decode as `slot` (the split avoids the borrow
        // clash in set_head_of).
        let st = if idx == 0 {
            0
        } else if idx <= NN {
            1
        } else if idx <= 2 * NN {
            2
        } else if idx <= 3 * NN {
            3
        } else if idx <= 3 * NN + crate::MAX_VA_SIZE_PAGES * NN {
            4
        } else if idx as u32 == Self::decay_idx() {
            5
        } else if idx as u32 == Self::local_idx() {
            6
        } else {
            assert!(
                idx as u32 == Self::tmp_idx(),
                "head index {idx} out of range"
            );
            7
        };
        match st {
            0 => &mut s.free,
            1 => &mut s.busy[idx - 1],
            2 => &mut s.lazy[idx - 1 - NN],
            3 => &mut s.purge[idx - 1 - 2 * NN],
            4 => {
                let k = idx - 1 - 3 * NN;
                &mut s.pool[k / crate::MAX_VA_SIZE_PAGES][k % crate::MAX_VA_SIZE_PAGES]
            }
            5 => &mut s.decay,
            6 => &mut s.local,
            _ => &mut s.tmp,
        }
    }
}

// ===========================================================================
// The list ops (include/linux/list.h — the C write order preserved)
// ===========================================================================

/// The `next` of an entry-or-head (the C dereference).
#[inline]
fn link_next<HT: HeadTable + ?Sized>(areas: &[VmapArea], ht: &HT, x: u32) -> u32 {
    if is_head_ref(x) {
        ht.head_of(x).0
    } else {
        areas[x as usize].list_next
    }
}

/// The `prev` of an entry-or-head.
#[inline]
fn link_prev<HT: HeadTable + ?Sized>(areas: &[VmapArea], ht: &HT, x: u32) -> u32 {
    if is_head_ref(x) {
        ht.head_of(x).1
    } else {
        areas[x as usize].list_prev
    }
}

/// The `next` store (head-ref ⇒ the table slot).
#[inline]
fn set_next<HT: HeadTable + ?Sized>(areas: &mut [VmapArea], ht: &mut HT, x: u32, v: u32) {
    if is_head_ref(x) {
        let (n, p) = ht.head_of(x);
        let _ = n;
        ht.set_head_of(x, v, p);
    } else {
        areas[x as usize].list_next = v;
    }
}

/// The `prev` store (head-ref ⇒ the table slot).
#[inline]
fn set_prev<HT: HeadTable + ?Sized>(areas: &mut [VmapArea], ht: &mut HT, x: u32, v: u32) {
    if is_head_ref(x) {
        let (n, p) = ht.head_of(x);
        let _ = p;
        ht.set_head_of(x, n, v);
    } else {
        areas[x as usize].list_prev = v;
    }
}

/// `INIT_LIST_HEAD` (:51-56) on a HEAD slot (self-link).
pub fn init_head<HT: HeadTable + ?Sized>(ht: &mut HT, href: u32) {
    ht.set_head_of(href, href, href);
}

/// `list_add(new, head)` = `__list_add(new, head, head->next)`
/// (:189-193/:165-176 — the write order: `next->prev`, `new->next`,
/// `new->prev`, `prev->next`). `head` is a head ref OR an entry id
/// (the `__link_va` :1300 adds after an ENTRY).
pub fn list_add<HT: HeadTable + ?Sized>(areas: &mut [VmapArea], ht: &mut HT, new: u32, head: u32) {
    let next = link_next(areas, ht, head);
    set_prev(areas, ht, next, new); // next->prev = new
    areas[new as usize].list_next = next; // new->next = next
    areas[new as usize].list_prev = head; // new->prev = prev
    set_next(areas, ht, head, new); // prev->next = new
}

/// `list_add_tail(new, head)` = `__list_add(new, head->prev, head)`
/// (:204-207).
pub fn list_add_tail<HT: HeadTable + ?Sized>(
    areas: &mut [VmapArea],
    ht: &mut HT,
    new: u32,
    head: u32,
) {
    let prev = link_prev(areas, ht, head);
    set_prev(areas, ht, head, new); // next->prev = new (next = head)
    areas[new as usize].list_next = head; // new->next = next
    areas[new as usize].list_prev = prev; // new->prev = prev
    set_next(areas, ht, prev, new); // prev->next = new
}

/// `__list_del_entry` (:259-267 — no self-init: the C leaves the
/// entry's own pointers stale until the next add — never read in
/// between; the faithful stale window).
pub fn list_del_entry<HT: HeadTable + ?Sized>(areas: &mut [VmapArea], ht: &mut HT, entry: u32) {
    let prev = areas[entry as usize].list_prev;
    let next = areas[entry as usize].list_next;
    set_next(areas, ht, prev, next); // prev->next = next
    set_prev(areas, ht, next, prev); // next->prev = prev
}

/// `list_del_init` (:331-335 — `__list_del_entry` + the self-link).
pub fn list_del_init<HT: HeadTable + ?Sized>(areas: &mut [VmapArea], ht: &mut HT, entry: u32) {
    list_del_entry(areas, ht, entry);
    areas[entry as usize].list_next = entry; // INIT_LIST_HEAD(entry)
    areas[entry as usize].list_prev = entry;
}

/// `list_move_tail(list, head)` (:353-357 — `__list_del_entry` +
/// `list_add_tail`; the `node_pool_del_va` alignment-rotation :1990).
pub fn list_move_tail<HT: HeadTable + ?Sized>(
    areas: &mut [VmapArea],
    ht: &mut HT,
    entry: u32,
    head: u32,
) {
    list_del_entry(areas, ht, entry);
    list_add_tail(areas, ht, entry, head);
}

/// `list_replace(old, new)` (:287-296 — the C write order: `new->next`,
/// `new->next->prev`, `new->prev`, `new->prev->next`). Both operands
/// are HEAD slots in every vmalloc call site (the pool detach/attach
/// :2259/:2290 + the lazy swap :2402).
pub fn list_replace<HT: HeadTable + ?Sized>(
    areas: &mut [VmapArea],
    ht: &mut HT,
    old: u32,
    new: u32,
) {
    let n = link_next(areas, ht, old);
    set_next(areas, ht, new, n); // new->next = old->next
    set_prev(areas, ht, n, new); // new->next->prev = new
    let p = link_prev(areas, ht, old);
    set_prev(areas, ht, new, p); // new->prev = old->prev
    set_next(areas, ht, p, new); // new->prev->next = new
}

/// `list_replace_init(old, new)` (:303-308) on HEAD slots: transfer
/// the chain to `new`, re-`INIT` `old`.
pub fn list_replace_init<HT: HeadTable + ?Sized>(
    areas: &mut [VmapArea],
    ht: &mut HT,
    old: u32,
    new: u32,
) {
    list_replace(areas, ht, old, new);
    init_head(ht, old);
}

/// `list_empty(head)` (:417-427 — `head->next == head`).
pub fn list_empty<HT: HeadTable + ?Sized>(ht: &HT, href: u32) -> bool {
    ht.head_of(href).0 == href
}

/// `list_first_entry(head)` — the id; `None` = the empty list (the C
/// would dereference the head ≡ UB there).
pub fn list_first_entry<HT: HeadTable + ?Sized>(ht: &HT, href: u32) -> Option<u32> {
    let n = ht.head_of(href).0;
    (n != href).then_some(n)
}

/// `list_last_entry(head)`.
pub fn list_last_entry<HT: HeadTable + ?Sized>(ht: &HT, href: u32) -> Option<u32> {
    let p = ht.head_of(href).1;
    (p != href).then_some(p)
}

/// The `list_for_each` walk (head → tail) — the test/dump helper.
pub fn list_walk<HT: HeadTable + ?Sized>(
    areas: &[VmapArea],
    ht: &HT,
    href: u32,
    f: &mut dyn FnMut(u32),
) {
    let mut n = ht.head_of(href).0;
    let mut guard = 0usize;
    while n != href {
        f(n);
        guard += 1;
        assert!(guard <= areas.len() + 1, "the list cycle (fail-loud)");
        n = areas[n as usize].list_next;
    }
}

// ===========================================================================
// The vmap_area_cachep model (the 20e.1 discipline + the 21d fail knob)
// ===========================================================================

/// The cache state: the bump cursor, the LIFO free stack (the
/// recorded slub per-cpu-freelist reduction, M-B.20e.1), the counters
/// and the scripted fail knob (design §4.1 — making the ENOMEM legs
/// reachable).
#[derive(Debug)]
pub struct VaCache<const CAP: usize> {
    /// The next bump slot.
    pub used: u32,
    /// The LIFO free stack.
    pub free: [u32; CAP],
    pub free_len: u32,
    /// The fail knob: `1` = the NEXT allocation returns NULL (then the
    /// knob disarms); `n > 1` = the nth coming allocation fails; `0` =
    /// never.
    pub fail_knob: u32,
    /// The alloc/free/fail counters (the dump/verifier fields).
    pub n_alloc: u64,
    pub n_free: u64,
    pub n_fail: u64,
}

impl<const CAP: usize> VaCache<CAP> {
    pub const fn new() -> Self {
        Self {
            used: 0,
            free: [0; CAP],
            free_len: 0,
            fail_knob: 0,
            n_alloc: 0,
            n_free: 0,
            n_fail: 0,
        }
    }
}

impl<const CAP: usize> Default for VaCache<CAP> {
    fn default() -> Self {
        Self::new()
    }
}

/// The fresh-object fields: the zalloc ZERO (the list pair (0, 0) ≡
/// {NULL, NULL} — overwritten before any read; the flags/vm zero; the
/// subtree zero) + the `va_start`/`va_end` store + the scalar sync.
/// The M-B.22e finding: the ALLOC-PATH call sites are
/// `kmem_cache_alloc[_node]` (NO zero — the reused object carries its
/// previous life's fields, observable in the va-alloc dump's stale
/// V-line ranges); ONLY this reset (the `vmap_init_free_space`
/// zalloc shape) zeroes.
pub fn reset_area<const CAP: usize>(
    areas: &mut [VmapArea],
    store: &mut VmapAugment<CAP>,
    id: u32,
    va_start: u64,
    va_end: u64,
) {
    let a = &mut areas[id as usize];
    a.va_start = va_start;
    a.va_end = va_end;
    a.flags = 0;
    a.vm = 0;
    a.list_next = 0;
    a.list_prev = 0;
    store.subtree[id as usize] = 0;
    store.scalar[id as usize] = va_end.wrapping_sub(va_start);
}

// ===========================================================================
// The Heap context (the parts bag every mutating family op borrows —
// the disjoint fields of VmapAreaState / VaArena)
// ===========================================================================

/// The wrapper-family operands: one container's tree + the shared
/// arena parts + that container's head + the cache + the WARN homes.
pub struct Heap<'a, const CAP: usize, HT: HeadTable + ?Sized> {
    pub tree: &'a mut RbTree<CAP>,
    pub areas: &'a mut [VmapArea],
    pub store: &'a mut VmapAugment<CAP>,
    pub ht: &'a mut HT,
    pub cache: &'a mut VaCache<CAP>,
    pub warn_overlap: &'a mut u32,
    pub warn_unlink_empty: &'a mut u32,
}

impl<const CAP: usize, HT: HeadTable + ?Sized> Heap<'_, CAP, HT> {
    /// `kmem_cache_zalloc(vmap_area_cachep, ...)` — the zeroed shape
    /// (`vmap_init_free_space` :5437 = the corpus S op; the scripted
    /// seam inject). The alloc-path sites are [`Heap::alloc_raw`].
    pub fn alloc_va(&mut self, va_start: u64, va_end: u64) -> Option<u32> {
        let id = self.cache_alloc()?;
        reset_area(self.areas, self.store, id, va_start, va_end);
        Some(id)
    }

    /// `kmem_cache_alloc`/`kmem_cache_alloc_node` (:1794/:1924/:2081 —
    /// the alloc-path shape: NO zeroing, the reused object keeps its
    /// previous life's fields; every consumer writes the fields it
    /// reads before reading them — the M-B.22e differential pins this
    /// observable through the stale V lines).
    pub fn alloc_raw(&mut self) -> Option<u32> {
        self.cache_alloc()
    }

    /// The shared cache mechanics: the fail knob, the LIFO-then-bump
    /// id choice, the counters (fail-loud exhaustion).
    fn cache_alloc(&mut self) -> Option<u32> {
        if self.cache.fail_knob > 0 {
            self.cache.fail_knob -= 1;
            if self.cache.fail_knob == 0 {
                self.cache.n_fail += 1;
                return None;
            }
        }
        let id = if self.cache.free_len > 0 {
            self.cache.free_len -= 1;
            self.cache.free[self.cache.free_len as usize]
        } else {
            assert!(
                self.cache.used < CAP as u32,
                "the vmap_area pool exhaustion (the corpus-unreachable — design §4)"
            );
            let id = self.cache.used;
            self.cache.used += 1;
            id
        };
        self.cache.n_alloc += 1;
        Some(id)
    }

    /// `kmem_cache_free(vmap_area_cachep, va)` — the LIFO push.
    pub fn free_va(&mut self, id: u32) {
        self.cache.n_free += 1;
        self.cache.free[self.cache.free_len as usize] = id;
        self.cache.free_len += 1;
    }
}

/// The scalar mirror sync (`va_size` :1071-1074; the sync points: the
/// alloc + the merge field changes — the 20e.1 representation
/// decision).
pub fn sync_scalar<const CAP: usize>(areas: &[VmapArea], store: &mut VmapAugment<CAP>, id: u32) {
    let a = &areas[id as usize];
    store.scalar[id as usize] = a.va_end - a.va_start;
}

// ===========================================================================
// The wrapper family (vmalloc.c :1198-1558 — the 20e.1 transcription,
// (tree, head)-parameterized; the M-B.20e.2 oracle gate)
// ===========================================================================

/// `find_va_links` (:1198-1243 — the range-comparison descent + the
/// overlap check). `from` = NODE_NONE → the root path; else the
/// from-slot path (:1212-1214).
pub fn find_va_links<const CAP: usize>(
    tree: &RbTree<CAP>,
    areas: &[VmapArea],
    id: u32,
    from: u32,
) -> VaLinks {
    let mut n = if from == NODE_NONE {
        tree.root()
    } else {
        assert!(from != NODE_NONE, "find_va_links: from NONE (the C UB)");
        from
    };
    if from == NODE_NONE && n == NODE_NONE {
        return VaLinks::Root; // :1208-1211
    }
    let mut last: u32;
    let mut last_dir: bool;
    loop {
        last = n;
        let tmp = &areas[last as usize];
        let va = &areas[id as usize];
        if va.va_end <= tmp.va_start {
            n = tree.child(last, true);
            last_dir = true;
        } else if va.va_start >= tmp.va_end {
            n = tree.child(last, false);
            last_dir = false;
        } else {
            return VaLinks::Overlap; // :1233-1238
        }
        if n == NODE_NONE {
            break;
        }
    }
    VaLinks::Slot(last, last_dir) // :1241-1242
}

/// `get_va_next_sibling` (:1245-1261 — the C NULL ⇔ parent NONE; the
/// right slot → the parent's list->next; the left slot → the parent's
/// own list node).
pub fn get_va_next_sibling(areas: &[VmapArea], parent: u32, left: bool) -> Option<u32> {
    if parent == NODE_NONE {
        return None; // :1250-1257
    }
    Some(if left {
        parent
    } else {
        areas[parent as usize].list_next
    })
}

/// `__link_va` (:1263-1301 — the future-prev head computation
/// :1272-1276 + the rb_link_node/insert :1278-1297 + the list_add
/// :1300 "Address-sort this list").
pub fn link_va<HT: HeadTable + ?Sized, const CAP: usize>(
    h: &mut Heap<'_, CAP, HT>,
    id: u32,
    parent: u32,
    left: bool,
    head: u32,
    augment: bool,
) {
    // The head computation (:1272-1276).
    let list_head = if parent == NODE_NONE {
        head
    } else if left {
        h.areas[parent as usize].list_prev
    } else {
        parent
    };
    // The insert (:1278-1297).
    h.tree.link_node(id, parent, left); // rb_link_node :1279
    if augment {
        h.tree.insert_augmented(id, h.store); // :1292-1293
        h.store.subtree[id as usize] = 0; // :1294
    } else {
        h.tree.insert_color(id); // :1296
    }
    // :1300 — list_add(&va->list, head).
    list_add(h.areas, h.ht, id, list_head);
}

/// `__unlink_va` (:1319-1333 — the WARN_ON empty guard + the erase +
/// the list_del_init :1331 + the RB_CLEAR_NODE :1332).
pub fn unlink_va_impl<HT: HeadTable + ?Sized, const CAP: usize>(
    h: &mut Heap<'_, CAP, HT>,
    id: u32,
    augment: bool,
) {
    if h.tree.is_empty_node(id) {
        // WARN_ON(RB_EMPTY_NODE) (:1322-1323) — record + the C's
        // early return.
        *h.warn_unlink_empty += 1;
        return;
    }
    if augment {
        h.tree.erase_augmented(id, h.store); // :1326-1327
    } else {
        h.tree.erase(id); // :1329
    }
    list_del_init(h.areas, h.ht, id); // :1331
    h.tree.clear_node(id); // :1332
}

/// `__merge_or_add_vmap_area` (:1458-1540 — the forward coalescing
/// :1490-1502 + the backward :1511-1533 + the insert :1535-1537).
/// The C's NULL (the overlap) → None; the returned area = the C's
/// `va` (the fresh or the merged sibling).
pub fn merge_or_add<HT: HeadTable + ?Sized, const CAP: usize>(
    h: &mut Heap<'_, CAP, HT>,
    id: u32,
    head: u32,
    augment: bool,
) -> Option<u32> {
    // :1472-1474.
    let (parent, left) = match find_va_links(h.tree, h.areas, id, NODE_NONE) {
        VaLinks::Root => (NODE_NONE, false),
        VaLinks::Slot(p, l) => (p, l),
        VaLinks::Overlap => {
            *h.warn_overlap += 1; // :1234 (the caller's WARN)
            return None;
        }
    };
    let mut merged = false;
    let mut va = id;
    // :1479-1481 — next == NULL → goto insert.
    if let Some(next) = get_va_next_sibling(h.areas, parent, left) {
        // The forward coalescing (:1490-1502).
        if !is_head_ref(next) {
            let sibling = next;
            if h.areas[sibling as usize].va_start == h.areas[va as usize].va_end {
                h.areas[sibling as usize].va_start = h.areas[va as usize].va_start;
                sync_scalar(h.areas, h.store, sibling);
                h.free_va(va); // :1496
                va = sibling; // :1499
                merged = true; // :1500
            }
        }
        // The backward coalescing (:1511-1533) — next->prev != head
        // (the C dereferences next — valid: the sentinel or an area
        // node).
        let np = link_prev(h.areas, h.ht, next);
        if !is_head_ref(np) {
            let sibling2 = np;
            if h.areas[sibling2 as usize].va_end == h.areas[va as usize].va_start {
                // The va_end capture BEFORE the unlink+free (the C's
                // order: :1522 unlink → :1524 extend → :1527 free).
                let va_end = h.areas[va as usize].va_end;
                if merged {
                    unlink_va_impl(h, va, augment); // :1521-1522
                }
                h.areas[sibling2 as usize].va_end = va_end; // :1524
                sync_scalar(h.areas, h.store, sibling2);
                h.free_va(va); // :1527
                va = sibling2; // :1530
                merged = true; // :1531
            }
        }
    }
    // :1535-1537 — insert.
    if !merged {
        link_va(h, va, parent, left, head, augment);
    }
    Some(va)
}

/// `augment_tree_propagate_from` (:1401-1414 — the propagate :1409;
/// the DEBUG check :1411-1413 compile-dead — design §3).
pub fn augment_tree_propagate_from<const CAP: usize>(
    tree: &mut RbTree<CAP>,
    store: &mut VmapAugment<CAP>,
    id: u32,
) {
    tree.propagate_augmented(store, id, NODE_NONE);
}

/// `insert_vmap_area` (:1416-1426 — the non-augmented).
pub fn insert_vmap_area<HT: HeadTable + ?Sized, const CAP: usize>(
    h: &mut Heap<'_, CAP, HT>,
    id: u32,
    head: u32,
) {
    match find_va_links(h.tree, h.areas, id, NODE_NONE) {
        VaLinks::Root => link_va(h, id, NODE_NONE, false, head, false),
        VaLinks::Slot(p, l) => link_va(h, id, p, l, head, false),
        VaLinks::Overlap => *h.warn_overlap += 1,
    }
}

/// `insert_vmap_area_augment` (:1428-1445 — the from-slot variant
/// :1436-1437 + the root path :1438-1439 + the link/propagate
/// :1441-1444).
pub fn insert_vmap_area_augment<HT: HeadTable + ?Sized, const CAP: usize>(
    h: &mut Heap<'_, CAP, HT>,
    id: u32,
    from: u32,
    head: u32,
) {
    let links = find_va_links(h.tree, h.areas, id, from);
    match links {
        VaLinks::Root => {
            link_va(h, id, NODE_NONE, false, head, true);
            augment_tree_propagate_from(h.tree, h.store, id); // :1443
        }
        VaLinks::Slot(p, l) => {
            link_va(h, id, p, l, head, true);
            augment_tree_propagate_from(h.tree, h.store, id); // :1443
        }
        VaLinks::Overlap => *h.warn_overlap += 1,
    }
}
