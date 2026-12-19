// SPDX-License-Identifier: GPL-2.0-only
//! F.7b — host cells for the 8259A legs (golden byte-for-byte port
//! write ORDER, derived from the frozen i8259.c sequences, vectors
//! from asm/irq_vectors.h ISA_IRQ_VECTOR).

use i8259::*;

struct Recorder {
    ops: Vec<Op>,
}

#[derive(Debug, PartialEq, Eq)]
enum Op {
    Out(u16, u8),
    Delay(u32),
}

impl PicPortIo for Recorder {
    fn outb(&mut self, port: u16, v: u8) {
        self.ops.push(Op::Out(port, v));
    }
    fn inb(&mut self, _port: u16) -> u8 {
        0
    }
    fn udelay(&mut self, us: u32) {
        self.ops.push(Op::Delay(us));
    }
}

#[test]
fn mask_irq_writes_cached_master_byte() {
    let mut pic = Pic8259::new();
    let mut rec = Recorder { ops: Vec::new() };
    pic.mask_irq(&mut rec, 0); // check_timer's legacy_pic->mask(0)
    assert_eq!(rec.ops, vec![Op::Out(0x21, 0xff)]);
    assert_eq!(pic.cached_irq_mask, 0xffff); // the bit was already set
    assert_eq!(pic.cached_master_mask(), 0xff);

    // A slave irq routes to the slave IMR (state shape fidelity; not
    // executed by the golden boot).
    let mut rec = Recorder { ops: Vec::new() };
    pic.mask_irq(&mut rec, 13);
    assert_eq!(rec.ops, vec![Op::Out(0xa1, 0xff)]);
}

#[test]
fn init_8259a_auto_eoi_golden_sequence() {
    // The check_timer leg: legacy_pic->init(1).
    let mut pic = Pic8259::new();
    let mut rec = Recorder { ops: Vec::new() };
    pic.init_8259a(&mut rec, true);
    assert!(pic.auto_eoi);
    assert_eq!(
        rec.ops,
        vec![
            Op::Out(0x21, 0xff), // mask all of 8259A-1
            Op::Out(0x20, 0x11), // master ICW1
            Op::Out(0x21, 0x30), // master ICW2 = ISA_IRQ_VECTOR(0) (0x30 in this baseline)
            Op::Out(0x21, 0x04), // master ICW3 = 1 << PIC_CASCADE_IR
            Op::Out(0x21, 0x03), // master ICW4 = 0x01 | PIC_ICW4_AEOI
            Op::Out(0xa0, 0x11), // slave ICW1
            Op::Out(0xa1, 0x38), // slave ICW2 = ISA_IRQ_VECTOR(8) (0x38)
            Op::Out(0xa1, 0x02), // slave ICW3 = PIC_CASCADE_IR
            Op::Out(0xa1, 0x01), // slave ICW4
            Op::Delay(100),      // udelay(100)
            Op::Out(0x21, 0xff), // restore master
            Op::Out(0xa1, 0xff), // restore slave
        ]
    );
}

#[test]
fn init_8259a_normal_eoi_sequence() {
    // The native_init_IRQ-era leg shape (init(0) — NOT executed on
    // this ACPI boot, guarded by !acpi_ioapic; pinned for the
    // arm-difference the model keeps).
    let mut pic = Pic8259::new();
    let mut rec = Recorder { ops: Vec::new() };
    pic.init_8259a(&mut rec, false);
    assert!(!pic.auto_eoi);
    assert_eq!(rec.ops[4], Op::Out(0x21, 0x01)); // ICW4 without AEOI
    assert_eq!(rec.ops.len(), 12);
}

#[test]
fn imr_readback_semantics_match_the_view() {
    // __byte(1, cached_irq_mask) = 0xff for the boot state.
    let pic = Pic8259::new();
    assert_eq!(pic.cached_master_mask(), 0xff);
    assert_eq!(pic.cached_slave_mask(), 0xff);
}

/// `unmask_8259A_irq(0)` (i8259.c:78-88) — the F.7b-live-2 startup
/// leg: `init_ISA_irqs` (irqinit.c:54-74) binds the XT-PIC to the
/// legacy descs BEFORE `setup_default_timer_irq`'s
/// `request_irq(0, …)`, so `irq_startup` → `irq_enable` →
/// `unmask_irq` → `enable_8259A_irq(0)` runs a REAL PIC unmask
/// (chip.c:443-453 → i8259.c:92-95): the cached AND-NOT and the
/// cached-byte OUT — master IMR 0xff → 0xfe, cached 0xffff →
/// 0xfffe (the payload's `pic-unmask-irq0` gate values).
#[test]
fn unmask_irq_clears_cached_bit_and_writes_imr() {
    let mut pic = Pic8259::new();
    let mut rec = Recorder { ops: Vec::new() };
    pic.unmask_irq(&mut rec, 0); // the timer startup leg
    assert_eq!(rec.ops, vec![Op::Out(0x21, 0xfe)]);
    assert_eq!(pic.cached_irq_mask, 0xfffe);
    assert_eq!(pic.cached_master_mask(), 0xfe);

    // Round-trip with mask (the check_timer prologue mask(0) shape):
    // masking re-sets the cached bit and re-writes 0xff.
    pic.mask_irq(&mut rec, 0);
    assert_eq!(rec.ops, vec![Op::Out(0x21, 0xfe), Op::Out(0x21, 0xff)]);
    assert_eq!(pic.cached_irq_mask, 0xffff);

    // A slave irq routes to the slave IMR (state-shape fidelity;
    // the golden startup only unmasks 0).
    let mut rec = Recorder { ops: Vec::new() };
    pic.unmask_irq(&mut rec, 13);
    assert_eq!(rec.ops, vec![Op::Out(0xa1, 0xdf)]);
    assert_eq!(pic.cached_irq_mask, 0xdfff);
}
