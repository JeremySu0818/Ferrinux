//! F.7c host cells for the IOAPIC `mp_chip_data` slice: the
//! `IO_APIC_route_entry` bit layout, the preconfigure/message
//! routing bit preservation, the activate/deactivate write ORDERS
//! (high-word-first configure vs low-word-first mask — the
//! io_apic.c:303-331 hardware contract), the MP flag decodes, the
//! `irq_2_pin` list and `handle_spurious_interrupt`.

use apic::apicdef::{APIC_ISR, SPURIOUS_APIC_VECTOR};
use apic::ioapic::*;
use apic::{handle_spurious_interrupt, ApicAccess, SpuriousEvent};

/// Byte-faithful register-window device (order-logged).
struct MockIoapic {
    regs: Vec<(u8, u32)>,
    writes: Vec<(u8, u32)>,
    /// Full window-op log: `(reg, value)` writes and `SYNC` dummy
    /// data reads interleaved IN ORDER (the `io_apic_modify_irq`
    /// `final`-leg contract).
    ops: Vec<Op>,
}

/// One window op for the ordered log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Wr(u8, u32),
    Sync,
}

impl MockIoapic {
    fn new() -> Self {
        Self {
            regs: Vec::new(),
            writes: Vec::new(),
            ops: Vec::new(),
        }
    }
}

impl IoApicAccess for MockIoapic {
    fn read_reg(&mut self, reg: u8) -> u32 {
        self.regs
            .iter()
            .rev()
            .find(|(r, _)| *r == reg)
            .map_or(0, |(_, v)| *v)
    }
    fn write_reg(&mut self, reg: u8, value: u32) {
        self.writes.push((reg, value));
        self.regs.push((reg, value));
        self.ops.push(Op::Wr(reg, value));
    }
    fn eoi(&mut self, _vector: u32) {}
    fn data_read(&mut self) {
        self.ops.push(Op::Sync);
    }
}

// ---- io_apic_modify_irq legs --------------------------------------------

/// `io_apic_modify_irq` (io_apic.c:376-390): the software entry
/// carries the masked bit; per pin ONE low-word window write
/// (`0x10 + 2*pin`, no high word), then the `final` (sync) leg per
/// pin when non-NULL. `mask_ioapic_irq` runs WITH sync,
/// `__unmask_ioapic` (startup leg) WITHOUT.
#[test]
fn modify_irq_mask_unmask_legs() {
    let mut io = MockIoapic::new();
    let mut d = MpChipData::new(true);
    d.set_attr(false, false);
    d.preconfigure_entry();
    d.setup_msg_routing(0x30, 0);
    assert!(d.add_pin(0, 2));
    assert!(d.add_pin(0, 5));

    // mask (io_apic.c:402-408): entry.masked set, per pin low-word
    // write then a dummy sync read, INTERLEAVED per pin.
    io_apic_modify_irq(&mut io, &mut d, true, true);
    assert!(d.entry.masked(), "software entry keeps the bit");
    assert_eq!(
        io.ops,
        vec![
            Op::Wr(IOAPIC_RTE_BASE + 4, 0x30 | RTE_MASKED),
            Op::Sync,
            Op::Wr(IOAPIC_RTE_BASE + 10, 0x30 | RTE_MASKED),
            Op::Sync,
        ]
    );

    // __unmask_ioapic (io_apic.c:410-413 via startup): no sync.
    io.ops.clear();
    io_apic_modify_irq(&mut io, &mut d, false, false);
    assert!(!d.entry.masked());
    assert_eq!(
        io.ops,
        vec![
            Op::Wr(IOAPIC_RTE_BASE + 4, 0x30),
            Op::Wr(IOAPIC_RTE_BASE + 10, 0x30),
        ]
    );
}

// ---- RouteEntry layout pins --------------------------------------------

/// `struct IO_APIC_route_entry` bitfields (io_apic.h:58-73):
/// vector 0-7, delivery_mode 8-10, dest_mode_logical 11,
/// delivery_status 12, active_low 13, irr 14, is_level 15,
/// masked 16; destid_0_7 in w2 bits 24-31.
#[test]
fn rte_assemble_bit_layout() {
    // The activate-time legacy RTE: vector 0x30, Fixed, physical,
    // high-edge (no active_low/level), UNMASKED (pin 2 is edge:
    // `mp_preconfigure_entry` leaves edge unmasked).
    let e = RouteEntry::assemble(0x30, 0, false, false, false, false, 0);
    assert_eq!(e.w1, 0x0000_0030);
    assert_eq!(e.w2, 0);
    assert_eq!(e.vector(), 0x30);
    assert_eq!(e.delivery_mode(), 0);
    assert!(!e.masked());
    assert!(!e.is_level());
    assert!(!e.active_low());
    assert!(!e.dest_mode_logical());
    assert_eq!(e.dest(), 0);

    // The `ioapic_mask_entry` shape: the masked-only low word
    // (io_apic.c:321-331 writes exactly this + a zero high word).
    let m = RouteEntry::assemble(0, 0, false, false, false, true, 0);
    assert_eq!(m.w1, RTE_MASKED);
    assert_eq!(m.w1, 0x0001_0000);
    assert!(m.masked());

    // level + active_low + logical + dest 0x07 (an msi-style fill).
    let l = RouteEntry::assemble(0x31, 0, true, true, true, true, 0x07);
    assert_eq!(
        l.w1,
        0x0001_0000 | RTE_LEVEL | RTE_ACTIVE_LOW | RTE_DEST_MODE_LOGICAL | 0x31
    );
    assert_eq!(l.w2, 0x07 << RTE_DEST_SHIFT);
    assert!(l.active_low());
    assert!(l.dest_mode_logical());
    assert_eq!(l.dest(), 0x07);
    // delivery_mode field bits 8-10:
    let s = RouteEntry::assemble(0, APIC_DELIVERY_MODE_SMI, false, false, false, false, 0);
    assert_eq!(s.delivery_mode(), APIC_DELIVERY_MODE_SMI);
}

// ---- mp_chip_data legs ---------------------------------------------------

/// `mp_preconfigure_entry` (io_apic.c:2843-2856): the trigger
/// bits are copied and ONLY level irqs are masked; edge stays
/// unmasked ("Edge triggered irqs are masked by the irq core
/// code").
#[test]
fn preconfigure_entry_legs() {
    // The QEMU timer override (0→2, conforms → edge, active-high
    // on an ISA bus).
    let mut d = MpChipData::new(true);
    d.set_attr(false, false);
    d.preconfigure_entry();
    assert_eq!(d.entry.w1, 0, "edge: no bits, NOT masked");
    assert!(!d.entry.masked());

    // A level/active-low entry (e.g. a PCI default): masked.
    let mut d = MpChipData::new(false);
    d.set_attr(true, true);
    d.preconfigure_entry();
    assert_eq!(d.entry.w1, RTE_LEVEL | RTE_ACTIVE_LOW | RTE_MASKED);
    assert!(d.entry.masked(), "level irqs pre-masked");
    assert!(!d.isa_irq, "constructor carries the isa_irq flag");

    // `ioapic_setup_msg_from_msi` (io_apic.c:2046-2082): the
    // routing fields are rewritten, the preconfigured
    // level/active_low/masked bits are KEPT.
    d.setup_msg_routing(0x30, 0);
    assert_eq!(
        d.entry.w1,
        RTE_LEVEL | RTE_ACTIVE_LOW | RTE_MASKED | 0x30,
        "vector filled, trigger/mask preserved"
    );
    assert_eq!(d.entry.vector(), 0x30);

    let mut e = MpChipData::new(true);
    e.set_attr(false, false);
    e.preconfigure_entry();
    e.setup_msg_routing(0x30, 0);
    assert_eq!(e.entry.w1, 0x30, "the golden edge RTE");
    assert_eq!(e.entry.w2, 0, "physical dest 0");
}

/// `mp_irqdomain_activate` → `ioapic_configure_entry`: full entry
/// via `__ioapic_write_entry` — HIGH WORD FIRST;
/// `mp_irqdomain_deactivate` → `ioapic_mask_entry`: LOW (mask) WORD
/// FIRST (io_apic.c:321-331). Pin2 RTE registers are
/// `IOAPIC_RTE_BASE + 2*2`.
#[test]
fn activate_deactivate_write_orders() {
    let mut io = MockIoapic::new();
    let mut d = MpChipData::new(true);
    d.set_attr(false, false);
    d.preconfigure_entry();
    d.setup_msg_routing(0x30, 0);
    assert!(d.add_pin(0, 2));

    assert!(mp_irqdomain_activate(&mut io, &d));
    assert_eq!(
        io.writes,
        vec![
            (IOAPIC_RTE_BASE + 5, d.entry.w2), // HIGH first
            (IOAPIC_RTE_BASE + 4, d.entry.w1), // then LOW (vector, unmasked)
        ],
        "configure must not enable the line before the high word lands"
    );

    io.writes.clear();
    mp_irqdomain_deactivate(&mut io, &d);
    assert_eq!(
        io.writes,
        vec![
            (IOAPIC_RTE_BASE + 4, RTE_MASKED), // LOW first: mask set
            (IOAPIC_RTE_BASE + 5, 0),          // then high word
        ],
        "mask must be written low-first"
    );

    // Multi-pin (the irq_2_pin walk covers EVERY pin).
    io.writes.clear();
    let mut d2 = MpChipData::new(true);
    d2.set_attr(false, false);
    d2.preconfigure_entry();
    d2.setup_msg_routing(0x31, 0);
    assert!(d2.add_pin(0, 2));
    assert!(d2.add_pin(0, 5));
    assert!(mp_irqdomain_activate(&mut io, &d2));
    assert_eq!(
        io.writes,
        vec![
            (IOAPIC_RTE_BASE + 5, 0),
            (IOAPIC_RTE_BASE + 4, 0x31),
            (IOAPIC_RTE_BASE + 11, 0),
            (IOAPIC_RTE_BASE + 10, 0x31),
        ]
    );
}

#[test]
fn add_pin_list_legs() {
    let mut d = MpChipData::new(true);
    assert!(d.add_pin(0, 2));
    assert!(d.add_pin(0, 5));
    // "Don't allow duplicates" (io_apic.c:343-347): re-adding is a
    // no-op success (the existing entry).
    assert!(d.add_pin(0, 2));
    assert_eq!(d.n_pins, 2, "the duplicate added no entry");
    assert!(d.add_pin(0, 7));
    assert!(d.add_pin(0, 8));
    assert!(!d.add_pin(0, 9), "fixed-slot bound is loud");
}

// ---- MP flag decode legs -------------------------------------------------

fn q35_with_overrides() -> MpTables<8, 20> {
    let mut io = MockIoapic::new();
    // mp_register_ioapic reads ID/VER: present the q35 geometry
    // through the backing store.
    io.regs.push((IOAPIC_REG_ID, 0));
    io.regs.push((IOAPIC_REG_VER, (23u32 << 16) | 0x20));
    let mut t = MpTables::<8, 20>::new();
    t.isa_bus_not_pci = true; // boot.c:1124
    t.mp_register_ioapic(&mut io, 0, 0xFEC0_0000, 0).unwrap();
    // The golden MADT five, flags per the live dump: the timer
    // override conforms (0x0), 5/9/10/11 are active-high level
    // (`(3<<2)|1`).
    let flags = [
        (0u8, 2u8, 0x0000u16),
        (5, 5, 0x000d),
        (9, 9, 0x000d),
        (10, 10, 0x000d),
        (11, 11, 0x000d),
    ];
    for (src, gsi, fl) in flags {
        t.mp_register_irq(MpIrq {
            srcbus: MP_ISA_BUS,
            srcbusirq: src,
            dstapic: 0,
            dstirq: gsi,
            irqtype: MP_INT,
            irqflag: fl,
        })
        .unwrap();
    }
    // Two extra sources exercising the RESERVED encodes (io_apic.c
    // warns and defaults to level/low).
    t.mp_register_irq(MpIrq {
        srcbus: MP_ISA_BUS,
        srcbusirq: 12,
        dstapic: 0,
        dstirq: 12,
        irqtype: MP_INT,
        irqflag: MP_IRQTRIG_RESERVED | MP_IRQPOL_ACTIVE_HIGH,
    })
    .unwrap();
    t.mp_register_irq(MpIrq {
        srcbus: MP_ISA_BUS,
        srcbusirq: 13,
        dstapic: 0,
        dstirq: 13,
        irqtype: MP_INT,
        irqflag: MP_IRQTRIG_EDGE | MP_IRQPOL_RESERVED,
    })
    .unwrap();
    t
}

/// `irq_is_level`/`irq_active_low` (io_apic.c:673-757) over the
/// MP encoding, including the DEFAULT (bus-type) leg and the
/// RESERVED warn legs.
#[test]
fn mp_flag_decode_legs() {
    let t = q35_with_overrides();

    // find_irq_entry: the timer override is the first registered
    // entry (mp_INT at ioapic 0 pin 2).
    assert_eq!(t.find_irq_entry(0, 2, MP_INT), 0);
    assert_eq!(t.find_irq_entry(0, 5, MP_INT), 1);
    assert_eq!(t.find_irq_entry(0, 3, MP_INT), -1, "no source → -1");
    assert_eq!(t.find_irq_entry(0, 2, MP_EXTINT), -1);

    // The conforms timer entry on a NOT-PCI ISA bus → edge, high.
    assert_eq!(t.irq_is_level(0), (false, false));
    assert_eq!(t.irq_active_low(0), (false, false));

    // 0x000d = trigger LEVEL, polarity ACTIVE_HIGH.
    for i in 1..=4 {
        assert_eq!(t.irq_is_level(i), (true, false));
        assert_eq!(t.irq_active_low(i), (false, false));
    }

    // RESERVED trigger → level + warn; RESERVED polarity → low + warn.
    assert_eq!(t.irq_is_level(5), (true, true));
    assert_eq!(t.irq_active_low(5), (false, false));
    assert_eq!(t.irq_is_level(6), (false, false));
    assert_eq!(t.irq_active_low(6), (true, true));
}

// ---- spurious dispatch ---------------------------------------------------

struct MockApic {
    isr: [u32; 8],
    eois: Vec<u32>,
}

impl ApicAccess for MockApic {
    fn read(&mut self, reg: u16) -> u32 {
        if (APIC_ISR..APIC_ISR + 0x80).contains(&reg) {
            self.isr[((reg - APIC_ISR) / 0x10) as usize]
        } else {
            0
        }
    }
    fn write(&mut self, _reg: u16, _v: u32) {}
    fn eoi(&mut self) {
        self.eois.push(0);
    }
}

/// `handle_spurious_interrupt` (apic.c:2113-2147): the 0xFF
/// no-acknowledge leg, the ISR-set Acked+EOI leg and the
/// not-pending leg — plus the counter for every leg.
#[test]
fn spurious_interrupt_legs() {
    let mut apic = MockApic {
        isr: [0; 8],
        eois: Vec::new(),
    };
    let mut count = 0u64;
    let mut events: Vec<SpuriousEvent> = Vec::new();

    // Vector 0xFF: print leg, NO EOI (SDM: never acknowledge).
    handle_spurious_interrupt(&mut apic, SPURIOUS_APIC_VECTOR, 0, &mut count, &mut |e| {
        events.push(e)
    });
    assert_eq!(events, vec![SpuriousEvent::SpuriousVector { cpu: 0 }]);
    assert!(apic.eois.is_empty(), "spurious vector is never acked");
    assert_eq!(count, 1);

    // Vector 0xEC with ISR bit set: Acked + EOI. The register
    // offset math: (0xEC & ~0x1f) >> 1 = 0x70 → ISR word 7
    // (0x170), bit 0xC.
    apic.isr[7] = 1 << (0xEC & 0x1f);
    events.clear();
    handle_spurious_interrupt(&mut apic, 0xEC, 0, &mut count, &mut |e| events.push(e));
    assert_eq!(
        events,
        vec![SpuriousEvent::Acked {
            vector: 0xEC,
            cpu: 0
        }]
    );
    assert_eq!(apic.eois.len(), 1, "acked vector gets the EOI");
    assert_eq!(count, 2);

    // Vector 0xED (same word, bit not set): Not pending, no EOI.
    events.clear();
    handle_spurious_interrupt(&mut apic, 0xED, 3, &mut count, &mut |e| events.push(e));
    assert_eq!(
        events,
        vec![SpuriousEvent::NotPending {
            vector: 0xED,
            cpu: 3
        }]
    );
    assert_eq!(apic.eois.len(), 1, "still one EOI total");
    assert_eq!(count, 3);
}
