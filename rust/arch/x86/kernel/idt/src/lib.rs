// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
//! F.7a — the x86-64 interrupt descriptor table substrate
//! (`arch/x86/include/asm/desc.h` + `desc_defs.h`, `head_64.S`).
//!
//! Frozen v7.3.9 `d88db0afbbce` — all cites line-verified 2026-12-19.
//!
//! The gate descriptor is the frozen `struct gate_struct`
//! (desc_defs.h:134-145, 16 bytes on X86_64):
//! `offset_low:u16 | segment:u16 | bits:u16 | offset_middle:u16 |
//! offset_high:u32 | reserved:u32`, with the little-endian bitfield
//! `struct idt_bits` (desc_defs.h:120-125): `ist:3` (bits 0-2),
//! `zero:5` (3-7), `type:5` (8-12), `dpl:2` (13-14), `p:1` (15).
//!
//! The composition mirrors `pack_gate()` (desc.h:78-98) /
//! `idt_init_desc()` (desc.h:420-435): segment = `__KERNEL_CS` =
//! `GDT_ENTRY_KERNEL_CS * 8` = **0x10** (segment.h:135 + :170), the
//! 64-bit code descriptor — the payload boot GDT entry [2]
//! (0x00af9a000000ffff) carries selector 0x10 with the L bit set,
//! matching baseline `head_64.S` exactly; the offset splits at 16/16/32.
//!
//! The IDT-pointer is `struct idt_ptr` (desc.h:63-67): `limit:u16 +
//! base:u64`, packed (10 bytes) — the 64-bit `lidt`/`sidt` operand.
//!
//! SCOPE (the F.7a substrate, recorded in
//! docs/design/interrupt-subsystem-notes.md): gate ENCODING, the
//! 256-gate table and load/store. The F.7a payload install programs
//! real gates onto real entry stubs (device-range stubs return via
//! `iretq`; exception-range stubs are honest deterministic halts —
//! the upstream-equivalent trap dispatch (`idt_setup_traps`, IST
//! stacks, pt_regs) lands with its consuming milestones F.7c/F.8 and
//! upgrades these gates then, per the recorded contract). Until then
//! the payload runs `cli` throughout (the current, unchanged state) —
//! no interrupt is ever taken. Every IST field is 0 (the IST stacks
//! are an F.7c prerequisite before the first `sti`).

/// Gate type encodings — `enum` in desc_defs.h:90-95
/// (`GATE_TRAP`, `GATE_INTERRUPT`, `GATE_CALL`, `GATE_TASK`).
pub const GATE_TRAP: u16 = 0xF;
pub const GATE_INTERRUPT: u16 = 0xE;
pub const GATE_CALL: u16 = 0xC;
pub const GATE_TASK: u16 = 0x5;

/// `__KERNEL_CS` (segment.h:135 + :170, X86_64:
/// `GDT_ENTRY_KERNEL_CS(2) * 8`) — the hardcoded gate segment of
/// `pack_gate` (desc.h:89).
pub const KERNEL_CS: u16 = 0x10;

/// `NR_VECTORS` (irq_vectors.h:121).
pub const NR_VECTORS: usize = 256;

/// The `struct idt_bits` bit layout (desc_defs.h:120-125):
/// `ist:3 | zero:5 | type:5 | dpl:2 | p:1` little-endian.
pub const fn idt_bits_raw(ist: u16, typ: u16, dpl: u16, present: bool) -> u16 {
    let mut v = (ist & 0x7) | ((typ & 0x1f) << 8) | ((dpl & 0x3) << 13);
    if present {
        v |= 1 << 15;
    }
    v
}

/// One IDT gate — the frozen 16-byte `struct gate_struct`
/// (desc_defs.h:134-145). Field-identical to the C bitfield struct's
/// memory image; encoded via [`IdtGate::pack`].
#[derive(Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct IdtGate {
    /// `offset_low` — bits 0-15 of the handler address.
    pub offset_low: u16,
    /// `segment` — always [`KERNEL_CS`] for installed gates.
    pub segment: u16,
    /// `bits` — the [`idt_bits_raw`] composition.
    pub bits: u16,
    /// `offset_middle` — bits 16-31.
    pub offset_middle: u16,
    /// `offset_high` — bits 32-63.
    pub offset_high: u32,
    /// `reserved` — zero (pack_gate, desc.h:93).
    pub reserved: u32,
}

impl IdtGate {
    /// A not-present (all-zero) gate entry.
    pub const fn empty() -> Self {
        IdtGate {
            offset_low: 0,
            segment: 0,
            bits: 0,
            offset_middle: 0,
            offset_high: 0,
            reserved: 0,
        }
    }

    /// `pack_gate()` (desc.h:78-98): p=1, the given type/dpl/ist/seg,
    /// the 64-bit handler offset split low/middle/high.
    pub const fn pack(func: u64, typ: u16, dpl: u16, ist: u16, seg: u16) -> Self {
        IdtGate {
            offset_low: (func & 0xffff) as u16,
            segment: seg,
            bits: idt_bits_raw(ist, typ, dpl, true),
            offset_middle: ((func >> 16) & 0xffff) as u16,
            offset_high: (func >> 32) as u32,
            reserved: 0,
        }
    }

    /// `gate_offset()` (desc_defs.h:148-155).
    pub const fn offset(&self) -> u64 {
        self.offset_low as u64
            | ((self.offset_middle as u64) << 16)
            | ((self.offset_high as u64) << 32)
    }

    /// `gate_segment()` (desc_defs.h:157-160).
    pub const fn gate_segment(&self) -> u16 {
        self.segment
    }

    /// The P bit (`desc->bits.p`) — a zero (never-installed) gate is
    /// not present.
    pub const fn present(&self) -> bool {
        self.bits & (1 << 15) != 0
    }

    /// `desc_empty()` (desc.h:100-105 analogue on the 16-byte gate):
    /// an all-zero gate entry.
    pub const fn is_empty(&self) -> bool {
        self.bits == 0 && self.segment == 0 && self.offset_high == 0
    }

    /// The 16-byte little-endian memory image (host verification).
    pub const fn to_le_bytes(&self) -> [u8; 16] {
        let ol = self.offset_low.to_le_bytes();
        let sg = self.segment.to_le_bytes();
        let bi = self.bits.to_le_bytes();
        let om = self.offset_middle.to_le_bytes();
        let oh = self.offset_high.to_le_bytes();
        [
            ol[0], ol[1], sg[0], sg[1], bi[0], bi[1], om[0], om[1], oh[0], oh[1], oh[2], oh[3], 0,
            0, 0, 0,
        ]
    }
}

/// The 256-gate table (`idt_table`, `gate_desc idt_table[NR_VECTORS]`
/// — arch/x86/entry/entry_64.S; page/16-byte aligned).
#[derive(Clone, Copy)]
#[repr(C, align(16))]
pub struct IdtTable {
    /// The gates, indexed by vector.
    pub gates: [IdtGate; NR_VECTORS],
}

impl IdtTable {
    /// A zeroed table — all gates NOT-PRESENT (`desc_empty`), the
    /// C `.data..page_aligned` boot state.
    pub const fn new() -> Self {
        const EMPTY: IdtGate = IdtGate::empty();
        IdtTable {
            gates: [EMPTY; NR_VECTORS],
        }
    }

    /// The `idt_setup_*` gate write (desc.h:406-418
    /// `init_idt_data` + :420-435 `idt_init_desc`): `vector`'s gate
    /// becomes the present gate for `func`.
    pub fn set_gate(&mut self, vector: usize, func: u64, typ: u16, dpl: u16, ist: u16) {
        debug_assert!(vector < NR_VECTORS);
        self.gates[vector] = IdtGate::pack(func, typ, dpl, ist, KERNEL_CS);
    }
}

impl Default for IdtTable {
    fn default() -> Self {
        Self::new()
    }
}

/// `struct idt_ptr` (desc.h:63-67): the 10-byte packed 64-bit
/// IDT-pointer operand of `lidt`/`sidt`.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
#[repr(C, packed(2))]
pub struct IdtPtr {
    /// Table size - 1 (`NR_VECTORS * 16 - 1` = 0xfff).
    pub limit: u16,
    /// Table base address.
    pub base: u64,
}

impl IdtPtr {
    /// The IDTR for a full `NR_VECTORS`-gate table (the upstream
    /// `load_current_idt`: limit `IDT_ENTRIES * 16 - 1`).
    pub fn for_table(t: &IdtTable) -> Self {
        IdtPtr {
            limit: (NR_VECTORS * 16 - 1) as u16,
            base: t as *const IdtTable as u64,
        }
    }
}

/// `native_load_idt()` (desc.h `load_idt_desc`): LIDT with the
/// 64-bit 10-byte operand.
///
/// # Safety
/// `ptr` must point at a readable 10-byte [`IdtPtr`] whose `base`
/// addresses an aligned, live gate table of `limit` bytes (the CPU
/// starts consuming descriptors from it on any vector the moment it
/// is loaded).
#[cfg(target_arch = "x86_64")]
pub unsafe fn lidt(ptr: &IdtPtr) {
    core::arch::asm!("lidt [{}]", in(reg) ptr, options(readonly, preserves_flags));
}

/// `native_store_idt()` (desc.h `store_idt_desc`): SIDT into the
/// given operand.
///
/// # Safety
/// `out` must point at a writable 10-byte [`IdtPtr`].
#[cfg(target_arch = "x86_64")]
pub unsafe fn sidt(out: &mut IdtPtr) {
    // The write goes through the operand ([{}] memory reference), so
    // `nomem`/`readonly` are NOT claimed; no flags are touched.
    core::arch::asm!("sidt [{}]", in(reg) out, options(preserves_flags));
}
