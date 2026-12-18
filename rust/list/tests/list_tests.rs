// SPDX-License-Identifier: GPL-2.0-only
//! M-B.18f.4b list-primitive host tests — the ListHead layout + the
//! INIT_LIST_HEAD self-link. Expected values HAND-DERIVED from the
//! frozen baseline (v7.3.9 `d88db0afbbce`, include/linux/types.h:206-
//! 208 + list.h:27/:51-55/:264-267).

use list::ListHead;

#[test]
fn list_head_layout() {
    // struct list_head { struct list_head *next, *prev; } — two
    // pointers (LP64 8 B each) = 16, align 8, next at 0 / prev at 8.
    assert_eq!(core::mem::size_of::<ListHead>(), 16);
    assert_eq!(core::mem::align_of::<ListHead>(), 8);
    assert_eq!(core::mem::offset_of!(ListHead, next), 0);
    assert_eq!(core::mem::offset_of!(ListHead, prev), 8);
}

#[test]
fn init_list_head_self_links() {
    // INIT_LIST_HEAD(list): next = prev = list (the address of the
    // head itself — types.h:206-208: the head pointer IS the address
    // of the next field, offset 0).
    let mut head = ListHead::new();
    let addr = core::ptr::addr_of_mut!(head) as u64;
    head.init();
    assert_eq!(head.next, addr);
    assert_eq!(head.prev, addr);
    // list_empty(head): next == head.
    assert!(head.is_empty(addr));
    head.next = 1234;
    assert!(!head.is_empty(addr));
}

#[test]
fn nested_head_address_is_field_address() {
    // The C's INIT_LIST_HEAD(&outer->list) — the self-address is the
    // EMBEDDED field's address (outer + offset), not the outer's.
    #[repr(C)]
    struct Outer {
        a: u64,
        list: ListHead,
    }
    let mut o = Outer {
        a: 0,
        list: ListHead::new(),
    };
    let field = core::ptr::addr_of_mut!(o.list) as u64;
    unsafe {
        (*core::ptr::addr_of_mut!(o.list)).init();
    }
    assert_eq!(o.list.next, field);
    assert_eq!(o.list.prev, field);
    assert_eq!(field, core::ptr::addr_of_mut!(o) as u64 + 8);
}
