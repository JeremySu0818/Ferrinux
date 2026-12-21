// SPDX-License-Identifier: GPL-2.0-only
//! M-B.23a-era: the shrinker registration subset — the Ferrinux in-tree
//! Rust mirror of the baseline shrinker ALLOC/REGISTER flow (mm/shrinker.c:
//! `shrinker_alloc` :690-747 + `shrinker_register` :751-772; the
//! `shrinker_list` global; include/linux/shrinker.h:82-123; the
//! completion/swait init legs — include/linux/completion.h + swait.h:43-
//! 46; the consumer: the vmap-node shrinker vmalloc.c:5580-5588).
//!
//! The defconfig reduction (all pinned to the baseline config):
//! - CONFIG_MEMCG off → the `id` field is ABSENT (shrinker.h:110-112)
//!   and the SHRINKER_MEMCG_AWARE leg of shrinker_alloc never runs for
//!   the vmalloc consumer (flags = 0 — vmalloc.c:5580).
//! - CONFIG_SHRINKER_DEBUG off → the debugfs_id/name/debugfs_entry
//!   fields are ABSENT (shrinker.h:113-117); `shrinker_debugfs_name_
//!   alloc` is the mm/internal.h:1498-1502 no-op returning 0; the
//!   `shrinker_debugfs_add` leg of shrinker_register is the no-op.
//!
//! THE MEMORY MODEL (the M-B.19b recorded item (i) — the vmalloc crate
//! precedent): the slub model's kmalloc products are RECORDED
//! IDENTITIES (the `base_pfn << 12` address arithmetic), not
//! host/payload-dereferenceable objects — the C's `struct shrinker`
//! state therefore lives in the typed [`Shrinker`] value here (the
//! VmapState.nodes precedent) and the C's raw pointer fields (the list
//! links, the completion's task_list self-link) carry the C's POINTER
//! IDENTITIES (alloc_addr + the hand-pinned field offsets — the layout
//! below) as values. NOTHING here dereferences a slub address, so the
//! crate is SAFE code (`#![forbid(unsafe_code)]`).
//!
//! The RECLAIM machinery (shrink_slab/do_shrink_scan + the callback
//! INVOCATIONS) STAYS out of this subset — the golden boots run zero
//! count/scan calls. Trigger: the VM reclaim slice. The
//! `do_shrink_slab` scan loop itself lives in `do_shrink`.
//! Likewise shrinker_free/unregister (the kfree model lands with them): the
//! nr_deferred-failure `kfree(shrinker)` leg (shrinker.c:743-746) LEAKS
//! in the model (the recorded gap — the leg is unreachable under the
//! golden conditions, the 19b pr_err-branch precedent).
//!
//! The single-thread model: the `shrinker_mutex` leg of
//! shrinker_register is a no-op; the list_add_tail_rcu rcu_assign legs
//! are plain field writes (no concurrent reader — the xarray rcu model
//! precedent). MULTI-SHRINKER registration is OUT of this subset: the
//! list_add_tail patch of a PREVIOUS tail requires the object registry
//! (the `ShrinkerRegisterError::ForeignPrev` fail-loud — the payload
//! registers exactly one shrinker (vmap-node); trigger: the second
//! shrinker registration, the FS/dcache slice).

#![no_std]
#![forbid(unsafe_code)]
#![allow(non_snake_case)]

pub mod do_shrink;
pub mod free;

use slub::sheaf::{kmalloc_objs, SlubState, GFP_KERNEL};
use slub::slab::{SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT};

/// `DEFAULT_SEEKS` (shrinker.h:119): 2.
pub const DEFAULT_SEEKS: i32 = 2;
/// `SHRINKER_REGISTERED` (shrinker.h:122): BIT(0).
pub const SHRINKER_REGISTERED: u32 = 1;
/// `SHRINKER_ALLOCATED` (shrinker.h:123): BIT(1).
pub const SHRINKER_ALLOCATED: u32 = 2;
/// `SHRINKER_NUMA_AWARE` (shrinker.h:126): BIT(2).
pub const SHRINKER_NUMA_AWARE: u32 = 4;
/// `SHRINKER_MEMCG_AWARE` (shrinker.h:127): BIT(3).
pub const SHRINKER_MEMCG_AWARE: u32 = 8;
/// `SHRINKER_NONSLAB` (shrinker.h:132): BIT(4).
pub const SHRINKER_NONSLAB: u32 = 16;
/// `SHRINK_STOP` (shrinker.h:58): ~0UL.
pub const SHRINK_STOP: u64 = u64::MAX;
/// `SHRINK_EMPTY` (shrinker.h:59): ~0UL - 1.
pub const SHRINK_EMPTY: u64 = u64::MAX - 1;

/// `struct swait_queue_head` (swait.h:43-46) — 24 bytes: raw_spinlock_t
/// lock 4 (the qspinlock — the !DEBUG_SPINLOCK raw_spinlock_t) + pad 4
/// + list_head task_list 16.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwaitQueueHead {
    /// `lock` (swait.h:44) — raw_spinlock_t (the qspinlock val).
    pub lock_val: u32,
    _pad: u32,
    /// `task_list` (swait.h:45) — struct list_head.
    pub task_list_next: u64,
    pub task_list_prev: u64,
}

/// `struct completion` (completion.h: `unsigned int done` + `struct
/// swait_queue_head wait`) — 32 bytes (done 4 + pad 4 + wait 24).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Completion {
    /// `done` (completion.h).
    pub done: u32,
    _pad: u32,
    /// `wait` (completion.h) — the swait queue.
    pub wait: SwaitQueueHead,
}

/// `struct rcu_head` (next + func) — 16 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RcuHead {
    pub next: u64,
    pub func: u64,
}

/// `struct shrinker` (shrinker.h:82-118 — the !CONFIG_MEMCG /
/// !CONFIG_SHRINKER_DEBUG field set). The VALUE model (crate header):
/// the object's C-state lives here; the raw-pointer fields carry the
/// C's pointer IDENTITIES.
///
/// x86_64 layout (host-tested): count_objects 0 + scan_objects 8 +
/// batch 16 + seeks 24 + flags 28 + refcount 32 + pad 4 + done 40..72
/// (done 40, wait.lock 48, wait.task_list 56..72) + rcu 72..88 +
/// private_data 88 + list 96..112 + nr_deferred 112 → **120 bytes**.
#[repr(C, align(8))]
pub struct Shrinker {
    /// `count_objects` (shrinker.h:83-84) — the callback pointer.
    pub count_objects: u64,
    /// `scan_objects` (shrinker.h:85-86) — the callback pointer.
    pub scan_objects: u64,
    /// `batch` (shrinker.h:88) — the reclaim batch size (0 = default).
    pub batch: i64,
    /// `seeks` (shrinker.h:89).
    pub seeks: i32,
    /// `flags` (shrinker.h:90).
    pub flags: u32,
    /// `refcount` (shrinker.h:98 — refcount_t = `struct { atomic_t }`).
    pub refcount: u32,
    /// `done` (shrinker.h:99) — the completion.
    pub done: Completion,
    /// `rcu` (shrinker.h:100).
    pub rcu: RcuHead,
    /// `private_data` (shrinker.h:102).
    pub private_data: u64,
    /// `list` (shrinker.h:105) — the shrinker_list linkage (the C
    /// identities of next/prev).
    pub list_next: u64,
    pub list_prev: u64,
    /// `nr_deferred` (shrinker.h:117) — the atomic_long_t array's
    /// identity (the kzalloc(8) product).
    pub nr_deferred: u64,

    // ---- value-model bookkeeping (NOT C fields) ----
    /// The `kzalloc_obj(struct shrinker)` product identity (the C's
    /// `struct shrinker *`) — the pointer the callbacks/list would
    /// carry (the VmapState.alloc_addr precedent). 0 = not allocated.
    pub alloc_addr: u64,
}

impl Shrinker {
    /// The zero state (the kzalloc image — every byte 0).
    pub const fn new() -> Self {
        Self {
            count_objects: 0,
            scan_objects: 0,
            batch: 0,
            seeks: 0,
            flags: 0,
            refcount: 0,
            done: Completion {
                done: 0,
                _pad: 0,
                wait: SwaitQueueHead {
                    lock_val: 0,
                    _pad: 0,
                    task_list_next: 0,
                    task_list_prev: 0,
                },
            },
            rcu: RcuHead { next: 0, func: 0 },
            private_data: 0,
            list_next: 0,
            list_prev: 0,
            nr_deferred: 0,
            alloc_addr: 0,
        }
    }

    /// The C `&shrinker->list` identity (alloc_addr + the list field's
    /// offset — the layout-pinned offset_of).
    pub fn list_addr(&self) -> u64 {
        self.alloc_addr + core::mem::offset_of!(Shrinker, list_next) as u64
    }

    /// The C `&shrinker->done.wait.task_list` identity (the
    /// init_swait_queue_head self-link's target).
    pub fn task_list_addr(&self) -> u64 {
        self.alloc_addr
            + core::mem::offset_of!(Shrinker, done) as u64
            + core::mem::offset_of!(Completion, wait) as u64
            + core::mem::offset_of!(SwaitQueueHead, task_list_next) as u64
    }
}

/// `sizeof(struct shrinker)` (shrinker.h:82-118 — the !MEMCG/
/// !SHRINKER_DEBUG field set): the C object size for the kzalloc_obj
/// leg. The VALUE model's `alloc_addr` bookkeeping field is NOT a C
/// field, so the C size is the nr_deferred field's offset + 8
/// (host-tested = 120) — NOT size_of of the value struct.
pub const SHRINKER_C_SIZE: u32 =
    (core::mem::offset_of!(Shrinker, nr_deferred) + 8) as u32;

impl Default for Shrinker {
    fn default() -> Self {
        Self::new()
    }
}

/// The shrinker_register failure legs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShrinkerRegisterError {
    /// The `!(flags & SHRINKER_ALLOCATED)` guard (shrinker.c:753-756 —
    /// the pr_warn + early return leg).
    NotAllocated,
    /// The list_add_tail leg of a NON-empty shrinker_list (the previous
    /// tail's `next` patch would need the object registry — the
    /// multi-shrinker subset boundary, crate header).
    ForeignPrev,
}

/// `shrinker_alloc(flags, fmt)` (mm/shrinker.c:690-747) — the
/// non-memcg-aware leg (the vmalloc consumer passes flags = 0):
///
/// 1. `kzalloc_obj(struct shrinker)` (:697-700 — the GFP_KERNEL
///    default; the product is the RECORDED identity — the crate
///    header; the zero image is the `Shrinker::new()` state);
/// 2. `shrinker_debugfs_name_alloc` (:702-704 — the mm/internal.h:
///    1498-1502 !SHRINKER_DEBUG no-op returning 0);
/// 3. `shrinker->flags = flags | SHRINKER_ALLOCATED` + `seeks =
///    DEFAULT_SEEKS` (:707-708);
/// 4. the SHRINKER_MEMCG_AWARE leg (:710-721) — not taken;
/// 5. `nr_deferred = kzalloc(sizeof(*nr_deferred), GFP_KERNEL)`
///    (:732-737 — the non-NUMA_AWARE single element).
///
/// Ok(None) = the C's NULL return (the caller's pr_err leg); the
/// :743-746 `kfree(shrinker)` leg LEAKS in the model (the recorded
/// gap).
pub fn shrinker_alloc(
    state: &mut SlubState,
    model: &mut buddy::BuddyObjModel<'_>,
    zonelist: &[usize],
    flags: u32,
) -> Result<Option<Shrinker>, SlabError> {
    // 1. kzalloc_obj(struct shrinker) — the kmalloc_charge small path
    //    (120 B → kmalloc-128); the value model starts at the zero
    //    (kzalloc) image.
    let addr = match kmalloc_objs(
        state,
        model,
        zonelist,
        SHRINKER_C_SIZE,
        1,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )? {
        Some(a) => a,
        None => return Ok(None),
    };

    // 2. shrinker_debugfs_name_alloc — the no-op leg (returns 0).

    let mut sh = Shrinker::new();
    sh.alloc_addr = addr;
    // 3. flags | SHRINKER_ALLOCATED + seeks.
    sh.flags = flags | SHRINKER_ALLOCATED;
    sh.seeks = DEFAULT_SEEKS;

    // 4. the MEMCG_AWARE leg — not taken (flags & SHRINKER_MEMCG_AWARE
    //    == 0; CONFIG_MEMCG is also off).

    // 5. nr_deferred = kzalloc(8, GFP_KERNEL) (shrinker.c:732-737).
    match kmalloc_objs(
        state,
        model,
        zonelist,
        8,
        1,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )? {
        Some(nr) => sh.nr_deferred = nr,
        None => {
            // :743-746 — err_flags: debugfs_name_free (no-op) +
            // kfree(shrinker) — the recorded leak gap (crate header).
            return Ok(None);
        }
    }

    Ok(Some(sh))
}

/// `shrinker_register(shrinker)` (mm/shrinker.c:751-772) over the
/// CALLER-SUPPLIED shrinker_list head (`shrinker_list` — the C's
/// statically self-linked LIST_HEAD; the payload's head self-links at
/// first use — a Rust const cannot self-reference; the value-identity
/// model per the crate header):
///
/// 1. the `!(flags & SHRINKER_ALLOCATED)` guard (:753-756);
/// 2. `mutex_lock(&shrinker_mutex)` — the single-thread no-op;
/// 3. `list_add_tail_rcu(&shrinker->list, &shrinker_list)` (:759) —
///    the __list_add_rcu legs (list.h): new->next = head; new->prev =
///    old tail; prev->next = new (head when the list was EMPTY —
///    otherwise `ForeignPrev`); head->prev = new;
/// 4. `flags |= SHRINKER_REGISTERED` (:760);
/// 5. `shrinker_debugfs_add` — the !SHRINKER_DEBUG no-op (:761);
/// 6. `mutex_unlock` + `init_completion(&shrinker->done)` (:762-766):
///    done = 0 + the swait head (lock val 0 + the task_list SELF-link
///    at the C's &wait.task_list identity);
/// 7. `refcount_set(&shrinker->refcount, 1)` (:772).
pub fn shrinker_register(
    sh: &mut Shrinker,
    head: &mut list::ListHead,
    head_addr: u64,
) -> Result<(), ShrinkerRegisterError> {
    // 1. the ALLOCATED guard.
    if sh.flags & SHRINKER_ALLOCATED == 0 {
        // :754-755 — pr_warn("Must use shrinker_alloc() ...") + return.
        return Err(ShrinkerRegisterError::NotAllocated);
    }
    // 2. mutex_lock — the no-op leg.

    // 3. list_add_tail_rcu — the C link IDENTITIES (the list head's
    //    links point at the EMBEDDED list field of the object).
    let new = sh.list_addr();
    let prev = head.prev;
    sh.list_next = head_addr;
    sh.list_prev = prev;
    if prev != head_addr {
        // The previous tail is another shrinker OBJECT — its `next`
        // patch needs the registry (the subset boundary).
        return Err(ShrinkerRegisterError::ForeignPrev);
    }
    head.next = new; // rcu_assign(prev->next, new) — prev == head
    head.prev = new;

    // 4. flags |= SHRINKER_REGISTERED.
    sh.flags |= SHRINKER_REGISTERED;

    // 5. shrinker_debugfs_add — the no-op leg. 6. mutex_unlock — the
    // no-op leg.
    // 6b. init_completion(&shrinker->done) (completion.h:127-132 →
    // __init_swait_queue_head kernel/sched/swait.c): done = 0 + the
    // raw_spin_lock_init (val 0) + INIT_LIST_HEAD(&wait.task_list) —
    // the SELF-link (the C's &x->wait.task_list identity).
    sh.done.done = 0;
    sh.done.wait.lock_val = 0;
    let tl = sh.task_list_addr();
    sh.done.wait.task_list_next = tl;
    sh.done.wait.task_list_prev = tl;

    // 7. refcount_set(&shrinker->refcount, 1).
    sh.refcount = 1;
    Ok(())
}
