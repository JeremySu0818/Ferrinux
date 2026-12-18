//! F.7a — the IDT gate-encoding cells against the frozen
//! `struct gate_struct` / `struct idt_ptr` memory layouts.

use idt::*;

#[test]
fn struct_sizes_match_the_c_layout() {
    assert_eq!(core::mem::size_of::<IdtGate>(), 16);
    assert_eq!(core::mem::size_of::<IdtTable>(), 256 * 16);
    assert_eq!(core::mem::align_of::<IdtTable>(), 16);
    // struct idt_ptr: u16 + u64 packed(2) = 10 bytes (desc.h:63-67)
    assert_eq!(core::mem::size_of::<IdtPtr>(), 10);
}

#[test]
fn golden_interrupt_gate_encoding() {
    // pack_gate(func = 0x1234567890abcdef, GATE_INTERRUPT, dpl 0,
    // ist 0, __KERNEL_CS): the 16-byte LE image the CPU fetches.
    let g = IdtGate::pack(0x1234_5678_90ab_cdef, GATE_INTERRUPT, 0, 0, KERNEL_CS);
    assert_eq!(g.bits, 0x8E00); // p=1, type=0xE
    assert_eq!(
        g.to_le_bytes(),
        [
            0xEF, 0xCD, // offset_low
            0x10, 0x00, // segment __KERNEL_CS
            0x00, 0x8E, // bits
            0xAB, 0x90, // offset_middle (bits 16-31 = 0x90ab)
            0x78, 0x56, 0x34, 0x12, // offset_high
            0x00, 0x00, 0x00, 0x00, // reserved
        ]
    );
    assert_eq!(g.offset(), 0x1234_5678_90ab_cdef);
    assert_eq!(g.gate_segment(), 0x10);
    assert!(g.present());
}

#[test]
fn ist_and_dpl_composition() {
    // idt_bits: ist at bits 0-2, type at 8-12, dpl at 13-14, p at 15.
    assert_eq!(idt_bits_raw(2, GATE_INTERRUPT, 0, true), 0x8E02);
    // int3 (X86_TRAP_BP): GATE_TRAP, dpl 3, ist 0 → 0xEF00
    assert_eq!(idt_bits_raw(0, GATE_TRAP, 3, true), 0xEF00);
    // NOT-present keeps everything else.
    assert_eq!(idt_bits_raw(1, GATE_TRAP, 0, false), 0x0F01);
}

#[test]
fn zeroed_table_is_all_not_present() {
    let t = IdtTable::new();
    for g in t.gates.iter() {
        assert!(g.is_empty() && !g.present());
    }
}

#[test]
fn set_gate_roundtrips_offset_and_segment() {
    let mut t = IdtTable::new();
    t.set_gate(0x20, 0xffff_8000_0010_1234, GATE_INTERRUPT, 0, 0);
    let g = &t.gates[0x20];
    assert_eq!(g.offset(), 0xffff_8000_0010_1234);
    assert_eq!(g.segment, KERNEL_CS);
    assert_eq!(g.bits, 0x8E00);
    // The neighbours stay empty.
    assert!(t.gates[0x1f].is_empty() && t.gates[0x21].is_empty());
}

#[test]
fn idt_ptr_covers_the_full_table() {
    let t = IdtTable::new();
    let p = IdtPtr::for_table(&t);
    let (limit, base) = (p.limit, p.base); // packed-field copies
    assert_eq!(limit, 4096 - 1); // IDT_ENTRIES * 16 - 1 = 0xfff
    assert_eq!(base, &t as *const IdtTable as u64);
}
