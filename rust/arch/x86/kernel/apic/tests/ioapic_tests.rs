// SPDX-License-Identifier: GPL-2.0-only
//! F.7b — host cells for the IOAPIC substrate (`apic::ioapic`). The
//! fixtures encode the frozen QEMU q35 family: one IOAPIC id 0 @
//! 0xFEC00000, version 32 = 0x20, GSI 0-23 (the golden
//! `IOAPIC[0]: apic_id 0, version 32, address 0xfec00000, GSI 0-23`
//! line, golden boot log), BIOS leaves every RTE masked with vector
//! 0; the golden MADT carries five INT_SRC_OVRs (bus_irq 0→GSI 2
//! dfl/dfl plus 5/9/10/11 identity high-level) and no ExtINT source
//! (the golden `find_isa_irq_pin(0, mp_INT) = 2`,
//! `ioapic_i8259 = { -1, -1 }` facts pinned in
//! docs/design/interrupt-subsystem-notes.md). The NMI source entry
//! (LAPIC_NMI lint[1]) is NOT registered as an mp_irq upstream
//! (`acpi_parse_nmi_src` is a no-op — boot.c:571-585).

use apic::apicdef::{APIC_ESR, APIC_LVR};
use apic::ioapic::*;
use apic::{lapic_setup_esr, ApicAccess};

/// A byte-faithful IOAPIC MMIO device over the register window.
struct MockIoapic {
    id_reg: u32,
    ver_reg: u32,
    arb_reg: u32,
    /// Per-pin low words (high words fixed at 0 here — the golden
    /// dest is flat and the legs only rewrite whole entries).
    rte: Vec<u32>,
    /// Log of (reg, value) window writes, in order.
    writes: Vec<(u8, u32)>,
    /// Log of direct EOI writes.
    eois: Vec<u32>,
    /// Count of `io_apic_sync` dummy data-window reads.
    data_reads: usize,
    /// When set, every RTE READ also shows the remote-IRR bit (the
    /// `IrrStuck` leg).
    sticky_irr: bool,
}

impl MockIoapic {
    fn q35() -> Self {
        Self {
            id_reg: 0,                  // id 0 in bits 24-31
            ver_reg: (23 << 16) | 0x20, // golden: version 32, GSI 0-23
            arb_reg: 0x0f00_0000,       // the reserved reg reads 0 in bit form
            rte: vec![RTE_MASKED; 24],  // masked, vector 0
            writes: Vec::new(),
            eois: Vec::new(),
            data_reads: 0,
            sticky_irr: false,
        }
    }
}

impl IoApicAccess for MockIoapic {
    fn read_reg(&mut self, reg: u8) -> u32 {
        match reg {
            IOAPIC_REG_ID => self.id_reg,
            IOAPIC_REG_VER => self.ver_reg,
            0x02 => self.arb_reg,
            r if r >= IOAPIC_RTE_BASE && (r - IOAPIC_RTE_BASE).is_multiple_of(2) => {
                let pin = ((r - IOAPIC_RTE_BASE) / 2) as usize;
                if self.sticky_irr {
                    self.rte[pin] | RTE_REMOTE_IRR
                } else {
                    self.rte[pin]
                }
            }
            r if r >= IOAPIC_RTE_BASE => 0, // high word
            _ => 0,
        }
    }
    fn write_reg(&mut self, reg: u8, value: u32) {
        self.writes.push((reg, value));
        match reg {
            IOAPIC_REG_ID => self.id_reg = value,
            r if r >= IOAPIC_RTE_BASE && (r - IOAPIC_RTE_BASE).is_multiple_of(2) => {
                let pin = ((r - IOAPIC_RTE_BASE) / 2) as usize;
                self.rte[pin] = value;
            }
            _ => {}
        }
    }
    fn eoi(&mut self, vector: u32) {
        self.eois.push(vector);
    }
    fn data_read(&mut self) {
        self.data_reads += 1;
    }
}

fn q35_tables() -> MpTables<8, 16> {
    let mut io = MockIoapic::q35();
    let mut t = MpTables::<8, 16>::new();
    t.isa_bus_not_pci = true; // boot.c:1124 leg
    t.mp_register_ioapic(&mut io, 0, 0xFEC0_0000, 0).unwrap();
    // The golden five INT_SRC_OVRs, in MADT order (all mp_INT via
    // mp_register_ioapic_irq — boot.c:439-466).
    for (src, gsi) in [(0u8, 2u8), (5, 5), (9, 9), (10, 10), (11, 11)] {
        t.mp_register_irq(MpIrq {
            srcbus: MP_ISA_BUS,
            srcbusirq: src,
            dstapic: 0,
            dstirq: gsi,
            irqtype: MP_INT,
            // The live MADT `inti_flags` (f7b-live debug dump): the
            // timer override 0→2 conforms (0x0000); the rest are
            // active-high level = `(trigger 3) << 2 | polarity 1`.
            irqflag: if src == 0 { 0x0 } else { 0x000d },
        })
        .unwrap();
    }
    t
}

#[test]
fn q35_register_geometry() {
    let t = q35_tables();
    assert_eq!(t.nr_ioapics, 1);
    assert_eq!(t.gsi_top, 24); // io_apic.c:2749-2750: gsi_end(23) + 1
    let io0 = &t.ioapics[0];
    assert_eq!(io0.nr_entries, 24); // (VER >> 16 & 0xff) + 1
    assert_eq!(io0.apicver, 0x20); // VER & 0xff (golden "version 32")
    assert_eq!(io0.gsi_base, 0);
    assert_eq!(io0.gsi_end, 23);
    assert_eq!(t.ioapic_index_by_id(0), Some(0));
    assert_eq!(t.ioapic_index_by_id(1), None);
}

#[test]
fn gsi_range_overlap_is_refused() {
    let mut io = MockIoapic::q35();
    let mut t = MpTables::<8, 16>::new();
    t.mp_register_ioapic(&mut io, 0, 0xFEC0_0000, 0).unwrap();
    // Overlapping base (16 <= gsi_end 23) — the pr_warn leg, refused.
    assert_eq!(
        t.mp_register_ioapic(&mut io, 1, 0xFEC0_1000, 16),
        Err(IoApicError::GsiRangeOverlap)
    );
    // An ADJACENT non-overlapping range registers fine and raises
    // gsi_top (the second device carries the same mocked 24-entry
    // VER). A second ioapic would shift every derived quantity — the
    // payload boundary catches that; the table models it right.
    t.mp_register_ioapic(&mut io, 1, 0xFEC0_1000, 24).unwrap();
    assert_eq!(t.gsi_top, 48);
    assert_eq!(t.nr_ioapics, 2);
}

#[test]
fn dead_register_probe() {
    struct Dead(#[allow(dead_code)] MockIoapic);
    impl IoApicAccess for Dead {
        fn read_reg(&mut self, _r: u8) -> u32 {
            u32::MAX
        }
        fn write_reg(&mut self, _r: u8, _v: u32) {}
        fn eoi(&mut self, _v: u32) {}
        fn data_read(&mut self) {}
    }
    let mut io = Dead(MockIoapic::q35());
    let mut t = MpTables::<8, 16>::new();
    assert_eq!(
        t.mp_register_ioapic(&mut io, 0, 0xFEC0_0000, 0),
        Err(IoApicError::DeadRegister)
    );
    assert_eq!(t.nr_ioapics, 0);
    assert_eq!(t.gsi_top, 0);
}

#[test]
fn find_isa_irq_q35_golden() {
    let t = q35_tables();
    // The golden ..TIMER inputs (io_apic.c:2080-2081).
    assert_eq!(t.find_isa_irq_pin(0, MP_INT), 2);
    assert_eq!(t.find_isa_irq_apic(0, MP_INT), 0);
    // The five golden overrides resolve; unlisted ISA irqs are NOT
    // in mp_irqs (identity pins get no mp_register_ioapic_irq call —
    // the identity stays in the acpi layer's isa_irq_to_gsi map).
    assert_eq!(t.find_isa_irq_pin(5, MP_INT), 5);
    assert_eq!(t.find_isa_irq_pin(9, MP_INT), 9);
    assert_eq!(t.find_isa_irq_apic(9, MP_INT), 0);
    // No ExtINT source in the q35 family (enable_IO_APIC's fallback).
    assert_eq!(t.find_isa_irq_pin(0, MP_EXTINT), -1);
    assert_eq!(t.find_isa_irq_apic(0, MP_EXTINT), -1);
    // IRQs without an override entry are NOT in mp_irqs (the identity
    // pins never get mp_register_irq calls) — find returns -1.
    assert_eq!(t.find_isa_irq_pin(1, MP_INT), -1);
    // find_irq_entry: the entry lives on PIN 2 (dstirq), not pin 0.
    assert_eq!(t.find_irq_entry(0, 2, MP_INT), 0);
    assert_eq!(t.find_irq_entry(0, 0, MP_INT), -1);
}

#[test]
fn enable_io_apic_q35_golden_clears_all() {
    let mut io = MockIoapic::q35();
    let mut t = q35_tables();
    let before_writes = io.writes.len(); // registration probes 3 reads, 0 writes
    assert_eq!(before_writes, 0);

    let disc = t.enable_io_apic(&mut io).unwrap();
    assert_eq!(disc, I8259Discovery::None);
    assert_eq!((t.ioapic_i8259_pin, t.ioapic_i8259_apic), (-1, -1));

    // clear_IO_APIC touched every pin: the unconditional
    // ioapic_mask_entry `{ .masked = true }` pair (high word first),
    // and NOTHING else (all RTEs were already masked, irr clear).
    let expect: Vec<(u8, u32)> = (0..24u8)
        .flat_map(|p| {
            [
                (IOAPIC_RTE_BASE + 2 * p + 1, 0u32),   // w2 first
                (IOAPIC_RTE_BASE + 2 * p, RTE_MASKED), // w1 = mask only
            ]
        })
        .collect();
    assert_eq!(io.writes, expect);
    assert!(io.rte.iter().all(|&w| w == RTE_MASKED));
    assert!(io.eois.is_empty());
}

#[test]
fn enable_scan_finds_hardware_extint() {
    let mut io = MockIoapic::q35();
    io.rte[1] = 0x20 | (APIC_DELIVERY_MODE_EXTINT << RTE_DELIVERY_MODE_SHIFT); // unmasked ExtINT, vector 0x20
    let mut t = q35_tables();
    let disc = t.enable_io_apic(&mut io).unwrap();
    assert_eq!(disc, I8259Discovery::HardwareExtint { pin: 1, apic: 0 });
    assert_eq!((t.ioapic_i8259_pin, t.ioapic_i8259_apic), (1, 0));
}

#[test]
fn enable_mp_table_extint_and_disagree_legs() {
    // (a) hardware silent, MP table reports ExtINT: the pr_warn leg.
    let mut io = MockIoapic::q35();
    let mut t = q35_tables();
    t.mp_register_irq(MpIrq {
        srcbus: MP_ISA_BUS,
        srcbusirq: 0,
        dstapic: 0,
        dstirq: 2,
        irqtype: MP_EXTINT,
        irqflag: 0x0,
    })
    .unwrap();
    assert_eq!(
        t.enable_io_apic(&mut io).unwrap(),
        I8259Discovery::MpTableExtint { pin: 2, apic: 0 }
    );
    // The payload does NOT adopt the MP-table values at this pin
    // (recorded boundary): ioapic_i8259 stays { -1, -1 }.
    assert_eq!((t.ioapic_i8259_pin, t.ioapic_i8259_apic), (-1, -1));

    // (b) hardware pin 1 vs table pin 2: the disagree leg.
    let mut io = MockIoapic::q35();
    io.rte[1] = 0x20 | (APIC_DELIVERY_MODE_EXTINT << RTE_DELIVERY_MODE_SHIFT);
    let mut t = q35_tables();
    t.mp_register_irq(MpIrq {
        srcbus: MP_ISA_BUS,
        srcbusirq: 0,
        dstapic: 0,
        dstirq: 2,
        irqtype: MP_EXTINT,
        irqflag: 0x0,
    })
    .unwrap();
    assert_eq!(t.enable_io_apic(&mut io).unwrap(), I8259Discovery::Disagree);
}

#[test]
fn clear_pin_legs_smi_skip_unmasked_and_irr() {
    // SMI pin: untouched.
    let mut io = MockIoapic::q35();
    io.rte[3] = RTE_MASKED | (APIC_DELIVERY_MODE_SMI << RTE_DELIVERY_MODE_SHIFT);
    let mut t = q35_tables();
    t.clear_io_apic_pin(&mut io, 0, 3).unwrap();
    assert!(io.writes.iter().all(|(r, _)| *r != IOAPIC_RTE_BASE + 2 * 3));

    // Unmasked edge pin: force-mask write (content kept), then the
    // final mask-only write.
    let mut io = MockIoapic::q35();
    io.rte[5] = 0x31; // unmasked, vector 0x31, edge
    t.clear_io_apic_pin(&mut io, 0, 5).unwrap();
    assert_eq!(
        io.writes,
        vec![
            (IOAPIC_RTE_BASE + 2 * 5 + 1, 0),
            (IOAPIC_RTE_BASE + 2 * 5, RTE_MASKED | 0x31), // entry.masked = true
            (IOAPIC_RTE_BASE + 2 * 5 + 1, 0),
            (IOAPIC_RTE_BASE + 2 * 5, RTE_MASKED), // ioapic_mask_entry
        ]
    );

    // Masked + remote-IRR, ioapic ver 0x11 (< 0x20): the
    // mask/edge/restore leg, then mask-only. (Masked entry: no
    // force-mask write; already level: no is_level fix write.)
    let mut io = MockIoapic::q35();
    io.rte[6] = RTE_MASKED | RTE_REMOTE_IRR | RTE_LEVEL | 0x33;
    let mut t = q35_tables();
    t.ioapics[0].apicver = 0x11; // the legacy (pre-EOI-register) part
    t.clear_io_apic_pin(&mut io, 0, 6).unwrap();
    assert_eq!(
        io.writes,
        vec![
            (IOAPIC_RTE_BASE + 2 * 6 + 1, 0),
            (IOAPIC_RTE_BASE + 2 * 6, RTE_MASKED | RTE_REMOTE_IRR | 0x33), // masked edge (vector kept)
            (IOAPIC_RTE_BASE + 2 * 6 + 1, 0),
            (
                IOAPIC_RTE_BASE + 2 * 6,
                RTE_MASKED | RTE_REMOTE_IRR | RTE_LEVEL | 0x33
            ), // restore
            (IOAPIC_RTE_BASE + 2 * 6 + 1, 0),
            (IOAPIC_RTE_BASE + 2 * 6, RTE_MASKED), // final mask-only
        ]
    );
    assert!(io.eois.is_empty()); // ver < 0x20: no direct EOI write
}

#[test]
fn clear_irr_stuck_is_an_error() {
    let mut io = MockIoapic::q35();
    io.sticky_irr = true; // every read shows remote-IRR set
    io.rte[7] = RTE_MASKED | RTE_LEVEL | 0x34;
    let mut t = q35_tables();
    // q35 golden version 0x20 (>= 0x20): the direct EOI-register leg.
    assert_eq!(
        t.clear_io_apic_pin(&mut io, 0, 7),
        Err(IoApicError::IrrStuck)
    );
    assert_eq!(io.eois, vec![0x34]); // the EOI write happened first
}

// -------------------------------------------------------------------
// lapic_setup_esr (the end_local_APIC_setup x86_64 body)
// -------------------------------------------------------------------

struct MockLapic {
    regs: Vec<(u16, u32)>, // tiny register file
    writes: Vec<(u16, u32)>,
}

impl MockLapic {
    fn new(maxlvt: u32, esr_initial: u32) -> Self {
        Self {
            regs: vec![
                (APIC_LVR, maxlvt << 16 | 0x14),
                (APIC_ESR, esr_initial),
                (0x370, 0x100fe), // LVTERR: masked + vector 0xfe residue
            ],
            writes: Vec::new(),
        }
    }
    fn get(&self, r: u16) -> u32 {
        self.regs
            .iter()
            .find(|(k, _)| *k == r)
            .map(|(_, v)| *v)
            .unwrap_or(0)
    }
}

impl ApicAccess for MockLapic {
    fn read(&mut self, reg: u16) -> u32 {
        self.get(reg)
    }
    fn write(&mut self, reg: u16, val: u32) {
        self.writes.push((reg, val));
        for (k, v) in self.regs.iter_mut() {
            if *k == reg {
                *v = val;
                return;
            }
        }
        self.regs.push((reg, val));
    }
}

#[test]
fn lapic_setup_esr_golden_sequence() {
    // maxlvt 4 (> 3): the erratum-3AP clears run; the stale 0x123
    // ESR reads 0 after the first clear.
    let mut apic = MockLapic::new(4, 0x123);
    let st = lapic_setup_esr(&mut apic);
    assert_eq!(st.maxlvt, 4);
    assert_eq!(st.esr_before, 0);
    assert_eq!(st.esr_after, 0);
    assert_eq!(st.lvterr, 0xfe);
    assert_eq!(
        apic.writes,
        vec![(APIC_ESR, 0), (0x370, 0xfe), (APIC_ESR, 0)] // apic.c:1417-1428
    );
}

#[test]
fn lapic_setup_esr_small_maxlvt_skips_clears() {
    let mut apic = MockLapic::new(3, 0x5);
    let st = lapic_setup_esr(&mut apic);
    assert_eq!(st.esr_before, 0x5); // no clears: stale value persists
    assert_eq!(
        apic.writes,
        vec![(0x370, 0xfe)] // only the ERROR_APIC_VECTOR enable
    );
}

#[test]
fn isa_irq_vector_goldens() {
    use apic::apicdef::{isa_irq_vector, FIRST_EXTERNAL_VECTOR};
    assert_eq!(FIRST_EXTERNAL_VECTOR, 0x20);
    assert_eq!(isa_irq_vector(0), 0x30); // the ..TIMER vector
    assert_eq!(isa_irq_vector(2), 0x32); // the cascade
    assert_eq!(isa_irq_vector(15), 0x3f);
}
