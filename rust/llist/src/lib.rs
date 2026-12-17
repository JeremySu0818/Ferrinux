// SPDX-License-Identifier: GPL-2.0-only
//! M-B.17b-era: the lockless list (llist) — the Ferrinux in-tree Rust
//! mirror of the baseline llist (design `docs/design/concurrency-slice.md`
//! §7 — the data-structure primitive; the vfree_deferred list
//! vmalloc.c:5550 init_llist_head + the workqueue pending list + the
//! RCU callbacks).
//!
//! Baseline = include/linux/llist.h (317 LOC — the head/node structs +
//! the inline operations) + lib/llist.c (the del_first/del_first_this/
//! reverse_order implementations). The defconfig reduction: none (the
//! llist is config-independent).
//!
//! The C's pointer model: the operations take `struct llist_node *` /
//! `struct llist_head *` pointers; the Rust mirror uses raw pointers
//! (the node addresses as u64 in the AtomicU64 fields) + the unsafe
//! (the pointer arithmetic — the C's model). The atomics bedrock maps
//! to core::sync::atomic (the Relaxed + the Acquire where the C uses
//! smp_load_acquire).

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{AtomicU64, Ordering};

/// `struct llist_head` (include/linux/llist.h:56-58) — 8 bytes (the
/// first pointer). NULL = 0 (the C's NULL).
#[repr(C)]
pub struct LlistHead {
    /// The first node pointer (llist.h:57).
    pub first: AtomicU64,
}

/// `struct llist_node` (include/linux/llist.h:60-62) — 8 bytes (the
/// next pointer).
#[repr(C)]
pub struct LlistNode {
    /// The next node pointer (llist.h:61).
    pub next: AtomicU64,
}

impl LlistHead {
    /// The zero state (the C's LLIST_HEAD_INIT — { NULL }).
    pub const fn new() -> Self {
        Self {
            first: AtomicU64::new(0),
        }
    }

    /// `init_llist_head` (llist.h:71-74): `list->first = NULL`.
    pub fn init(&self) {
        self.first.store(0, Ordering::Relaxed);
    }

    /// `llist_empty` (llist.h:216-219): `READ_ONCE(head->first) ==
    /// NULL`.
    pub fn is_empty(&self) -> bool {
        self.first.load(Ordering::Relaxed) == 0
    }

    /// `llist_add` (llist.h:263-266 — `llist_add_batch(new, new,
    /// head)`; the cmpxchg loop :234-245). Returns true when the list
    /// was empty (`!first`).
    ///
    /// # Safety
    ///
    /// `new` must be a valid node (the caller's — the address stored
    /// in the list); the head must be valid. The pointer arithmetic
    /// (the node address as u64).
    pub unsafe fn add(&self, new: *mut LlistNode) -> bool {
        // :238 — first = READ_ONCE(head->first).
        let mut first = self.first.load(Ordering::Relaxed);
        loop {
            // :241 — new_last->next = first.
            (*new).next.store(first, Ordering::Relaxed);
            // :242 — try_cmpxchg(&head->first, &first, new_first).
            match self
                .first
                .compare_exchange(first, new as u64, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => break,
                Err(cur) => first = cur,
            }
        }
        // :244 — return !first.
        first == 0
    }

    /// `llist_del_all` (llist.h:281-284): `xchg(&head->first, NULL)`.
    ///
    /// # Safety
    ///
    /// The head must be valid; the returned chain's nodes must remain
    /// alive (the caller's).
    pub fn del_all(&self) -> *mut LlistNode {
        self.first.swap(0, Ordering::Relaxed) as *mut LlistNode
    }

    /// `llist_del_first` (lib/llist.c — the smp_load_acquire + the
    /// cmpxchg loop).
    ///
    /// # Safety
    ///
    /// The head must be valid; the chain's nodes must remain alive.
    pub unsafe fn del_first(&self) -> *mut LlistNode {
        // smp_load_acquire(&head->first).
        let mut entry = self.first.load(Ordering::Acquire);
        loop {
            if entry == 0 {
                return core::ptr::null_mut();
            }
            // READ_ONCE(entry->next).
            let next = (*(entry as *const LlistNode))
                .next
                .load(Ordering::Relaxed);
            // try_cmpxchg(&head->first, &entry, next).
            match self
                .first
                .compare_exchange(entry, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return entry as *mut LlistNode,
                Err(cur) => entry = cur,
            }
        }
    }

    /// `llist_del_first_init` (llist.h:303-310): del_first +
    /// init_llist_node(n) (the self-link).
    ///
    /// # Safety
    ///
    /// The head must be valid; the node must remain alive.
    pub unsafe fn del_first_init(&self) -> *mut LlistNode {
        let n = self.del_first();
        if !n.is_null() {
            // init_llist_node (:84-87): WRITE_ONCE(node->next, node).
            (*n).next.store(n as u64, Ordering::Relaxed);
        }
        n
    }

    /// `llist_del_first_this` (lib/llist.c — the `this` check).
    ///
    /// # Safety
    ///
    /// The head + `this` must be valid (the `this` node alive).
    pub unsafe fn del_first_this(&self, this: *mut LlistNode) -> bool {
        let mut entry = self.first.load(Ordering::Acquire);
        loop {
            if entry != this as u64 {
                return false;
            }
            let next = (*(entry as *const LlistNode))
                .next
                .load(Ordering::Relaxed);
            match self
                .first
                .compare_exchange(entry, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return true,
                Err(cur) => entry = cur,
            }
        }
    }
}

impl Default for LlistHead {
    fn default() -> Self {
        Self::new()
    }
}

impl LlistNode {
    /// The zero state.
    pub const fn new() -> Self {
        Self {
            next: AtomicU64::new(0),
        }
    }

    /// `init_llist_node` (llist.h:84-87): `WRITE_ONCE(node->next,
    /// node)` — the self-link (the off-list marker).
    pub fn init(&self) {
        // The C stores the node's own address; the Rust mirror stores
        // the address of THIS node (the caller passes &self — the
        // address is implicit).
        self.next
            .store(self as *const LlistNode as u64, Ordering::Relaxed);
    }

    /// `llist_on_list` (llist.h:98-101): `READ_ONCE(node->next) !=
    /// node`.
    pub fn on_list(&self) -> bool {
        self.next.load(Ordering::Relaxed) != self as *const LlistNode as u64
    }

    /// `llist_next` (llist.h:221-224): `READ_ONCE(node->next)`.
    pub fn next(&self) -> *mut LlistNode {
        self.next.load(Ordering::Relaxed) as *mut LlistNode
    }
}

impl Default for LlistNode {
    fn default() -> Self {
        Self::new()
    }
}

/// `llist_reverse_order` (lib/llist.c — the list reversal).
///
/// # Safety
///
/// `head` must be a valid node chain (the next pointers valid).
pub unsafe fn llist_reverse_order(head: *mut LlistNode) -> *mut LlistNode {
    let mut new_head: u64 = 0;
    let mut cur = head as u64;
    while cur != 0 {
        let tmp = cur;
        // head = head->next.
        cur = (*(cur as *const LlistNode)).next.load(Ordering::Relaxed);
        // tmp->next = new_head.
        (*(tmp as *mut LlistNode)).next.store(new_head, Ordering::Relaxed);
        new_head = tmp;
    }
    new_head as *mut LlistNode
}
