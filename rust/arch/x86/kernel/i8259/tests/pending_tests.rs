//! F.7c cell for `i8259A_irq_pending` (i8259.c:98-110): the REAL
//! in-service/IRR poll on the COMMAND ports (0x20/0xA0 — not the
//! IMR data ports), master/slave decode. Ported for the
//! `startup_ioapic_irq` era (docs/design/f7c-first-live-irq-notes.md
//! step 3: NOT on the F.7c boot slice, where IRQ0 started against
//! the `no_irq_chip`).

use i8259::Pic8259;
use i8259::{PicPortIo, PIC_MASTER_CMD, PIC_SLAVE_CMD};

struct MockPic {
    /// canned `inb` results per port.
    master_cmd: u8,
    slave_cmd: u8,
    master_imr: u8,
    slave_imr: u8,
    reads: Vec<u16>,
}

impl MockPic {
    fn new(master_cmd: u8, slave_cmd: u8) -> Self {
        Self {
            master_cmd,
            slave_cmd,
            master_imr: 0xFF,
            slave_imr: 0xFF,
            reads: Vec::new(),
        }
    }
}

impl PicPortIo for MockPic {
    fn outb(&mut self, _port: u16, _v: u8) {}
    fn inb(&mut self, port: u16) -> u8 {
        self.reads.push(port);
        match port {
            PIC_MASTER_CMD => self.master_cmd,
            PIC_SLAVE_CMD => self.slave_cmd,
            0x21 => self.master_imr,
            0xA1 => self.slave_imr,
            _ => 0,
        }
    }
    fn udelay(&mut self, _us: u32) {}
}

#[test]
fn irq_pending_master_legs() {
    let pic = Pic8259::new();

    // IRQ3 pending on the master: bit 3 of the 0x20 command-port
    // read.
    let mut io = MockPic::new(0x08, 0xFF);
    assert!(pic.irq_pending(&mut io, 3));
    assert_eq!(io.reads, vec![PIC_MASTER_CMD], "polls the CMD port");

    // A different bit set is NOT this irq pending (exact mask
    // compare, upstream `mask = 1<<irq`).
    let mut io = MockPic::new(0x07, 0xFF);
    assert!(!pic.irq_pending(&mut io, 3));

    // IRQ0 / IRQ7 boundaries.
    let mut io = MockPic::new(0x01, 0xFF);
    assert!(pic.irq_pending(&mut io, 0));
    let mut io = MockPic::new(0x80, 0xFF);
    assert!(pic.irq_pending(&mut io, 7));
    let mut io = MockPic::new(0x00, 0xFF);
    assert!(!pic.irq_pending(&mut io, 7));
}

#[test]
fn irq_pending_slave_legs() {
    let pic = Pic8259::new();

    // IRQ9 = slave bit 1 (mask 1<<9 shifted by 8).
    let mut io = MockPic::new(0xFF, 0x02);
    assert!(pic.irq_pending(&mut io, 9));
    assert_eq!(io.reads, vec![PIC_SLAVE_CMD], "slave irqs read 0xA0");

    // The master cascade bit (bit 2) is irrelevant for irq 9.
    let mut io = MockPic::new(0x04, 0x00);
    assert!(!pic.irq_pending(&mut io, 9));

    // IRQ15 = slave bit 7; IRQ8 = slave bit 0.
    let mut io = MockPic::new(0xFF, 0x80);
    assert!(pic.irq_pending(&mut io, 15));
    let mut io = MockPic::new(0xFF, 0x01);
    assert!(pic.irq_pending(&mut io, 8));
    let mut io = MockPic::new(0xFF, 0xFE);
    assert!(!pic.irq_pending(&mut io, 8));
}
