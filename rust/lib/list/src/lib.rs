// SPDX-License-Identifier: GPL-2.0-only
//! M-B.18f.4b-era: the doubly-linked circular list (list_head) — the
//! Ferrinux in-tree Rust mirror of the baseline list primitives
//! (design `docs/design/percpu-slice.md` §7.3 f.4 — include/linux/list.h;
//! the vmap_block_queue free list INIT_LIST_HEAD vmalloc.c:5548 + every
//! later list_head consumer).
//!
//! Baseline = include/linux/list.h (the head struct is types.h:206-208).
//! The defconfig reduction: CONFIG_LIST_HARDENED / CONFIG_DEBUG_LIST off
//! (the defconfig) — the bare next/prev pair + the unchecked inline
//! operations.
//!
//! The C's pointer model: `struct list_head *` pointers stored in the
//! next/prev links; the Rust mirror keeps them as u64 addresses (the
//! llist precedent). The WRITE_ONCE legs of INIT_LIST_HEAD (list.h:51-
//! 55) map to plain stores — the model is single-threaded at every
//! landed consumer (early-boot init, interrupts disabled).
//!
//! SCOPE (recorded): the primitives the landed consumers need — the
//! struct, LIST_HEAD_INIT, INIT_LIST_HEAD, list_empty. The
//! add/del/move/iterate families arrive with their first consumers
//! (the trigger: the first list_add/list_del caller — e.g. the vmalloc
//! area_list / the lru lists).

#![no_std]
#![allow(non_snake_case)]

/// `struct list_head` (include/linux/types.h:206-208) — 16 bytes (the
/// next + prev pointers). NULL = 0 (the C's NULL).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ListHead {
    /// `next` (types.h:207).
    pub next: u64,
    /// `prev` (types.h:207 — the C declares both on one line).
    pub prev: u64,
}

impl ListHead {
    /// The zero state (NOT a valid empty list — the C's uninitialized
    /// storage; `LIST_HEAD_INIT`/`init` produce the empty self-link).
    pub const fn new() -> Self {
        Self { next: 0, prev: 0 }
    }

    /// `LIST_HEAD_INIT(name)` (list.h:27): `{ &(name), &(name) }` — the
    /// const self-linked value (usable ONLY where the address of the
    /// containing object is a compile-time constant — a link-section
    /// static; the payload templates are zero-initialized instead, the
    /// C's empty DEFINE_PER_CPU initializers).
    pub const fn list_head_init_self(self_addr: u64) -> Self {
        Self {
            next: self_addr,
            prev: self_addr,
        }
    }

    /// `INIT_LIST_HEAD` (list.h:51-55): `WRITE_ONCE(list->next, list)`
    /// and `WRITE_ONCE(list->prev, list)` — both links point at the
    /// head itself (the empty circular list).
    pub fn init(&mut self) {
        let self_addr = core::ptr::addr_of_mut!(self.next) as u64;
        // The addr_of_mut!(self.next) address IS the `list` the C
        // passes — next is the first field (offset 0) of the embedded
        // list_head, so `&list->next == list`.
        self.next = self_addr;
        self.prev = self_addr;
    }

    /// `list_empty` (list.h:264-267 — the !CONFIG_DEBUG_LIST leg):
    /// `head->next == head` (one link suffices for a circular list).
    /// `head_self` is the address of the head (the C's `head` pointer).
    pub fn is_empty(&self, head_self: u64) -> bool {
        self.next == head_self
    }
}

impl Default for ListHead {
    fn default() -> Self {
        Self::new()
    }
}
