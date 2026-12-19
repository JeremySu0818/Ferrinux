// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
//! F.7b — the 8259A PIC state the boot legs touch
//! (`arch/x86/kernel/i8259.c`). Crate purity: port I/O and the
//! `udelay` go through the [`PicPortIo`] provider (payload: real
//! `out`/`in` + the PIT-derived wait; host cells: a recorder).
//!
//! The legs landed here are the ones the golden APIC-mode boot
//! actually executes:
//!   * `mask_8259A_irq` (:59-71) — `check_timer`'s `legacy_pic->mask(0)`;
//!   * `init_8259A` (:262-306) — `check_timer`'s `legacy_pic->init(1)`
//!     (the first 8259A programming on an ACPI machine: the
//!     `native_init_IRQ` `setup_8259A()` leg is guarded by
//!     `!acpi_ioapic` (irqinit.c:108-110) and never runs here).
//!
//! `enable_8259A_irq`/`unmask_8259A_irq`/`mask_and_ack_8259A` belong
//! to the live-PIC-era consumers (F.7c+ legs) and are NOT ported
//! here — tracked, not dropped.
//!
//! The cached-mask semantics are reproduced EXACTLY: the C
//! `cached_master_mask`/`cached_slave_mask` names are byte VIEWS
//! into `cached_irq_mask` (asm/i8259.h:11-12 `#define`s), so
//! `mask_8259A_irq`'s OR is visible in the byte it OUTs. In the
//! golden boot `cached_irq_mask` starts at 0xffff and the ORs never
//! clear bits, so every write here lands 0xff — matching the
//! hardware's masked-IMR state (verified by the payload's IMR
//! readback gate).

use apic::apicdef::isa_irq_vector;

/// `PIC_MASTER_CMD` (asm/i8259.h:15).
pub const PIC_MASTER_CMD: u16 = 0x20;
/// `PIC_MASTER_IMR` (asm/i8259.h:16).
pub const PIC_MASTER_IMR: u16 = 0x21;
/// `PIC_SLAVE_CMD` (asm/i8259.h:20).
pub const PIC_SLAVE_CMD: u16 = 0xa0;
/// `PIC_SLAVE_IMR` (asm/i8259.h:21).
pub const PIC_SLAVE_IMR: u16 = 0xa1;
/// `PIC_CASCADE_IR` (asm/i8259.h:26).
pub const PIC_CASCADE_IR: u32 = 2;
/// `MASTER_ICW4_DEFAULT` (asm/i8259.h:27).
pub const MASTER_ICW4_DEFAULT: u8 = 0x01;
/// `SLAVE_ICW4_DEFAULT` (asm/i8259.h:28).
pub const SLAVE_ICW4_DEFAULT: u8 = 0x01;
/// `PIC_ICW4_AEOI` (asm/i8259.h:29).
pub const PIC_ICW4_AEOI: u8 = 2;
/// ICW1: "start initialization sequence + interval of 4 (86/86)"
/// (the C literal `0x11` at i8259.c:275/:288).
pub const ICW1_INIT64: u8 = 0x11;

/// The port-IO + delay provider for the PIC legs.
pub trait PicPortIo {
    /// `outb(v, port)`.
    fn outb(&mut self, port: u16, v: u8);
    /// `inb(port)`.
    fn inb(&mut self, port: u16) -> u8;
    /// `udelay(us)` (init_8259A's 100 µs settle).
    fn udelay(&mut self, us: u32);
}

/// The `unsigned int cached_irq_mask = 0xffff` state (i8259.c:47).
/// The C `cached_master_mask`/`cached_slave_mask` names are NOT
/// variables: `asm/i8259.h:11-12` `#define`s them as byte VIEWS into
/// `cached_irq_mask` (`__byte(0, cached_irq_mask)` /
/// `__byte(1, cached_irq_mask)`) — modelled as accessors here, which
/// is what makes `mask_8259A_irq`'s OR-then-OUT write the updated
/// byte. `i8259A_auto_eoi` (:37) is kept as the recorded flag.
pub struct Pic8259 {
    /// `cached_irq_mask` (both controllers, i8259.c:47).
    pub cached_irq_mask: u32,
    /// `static int i8259A_auto_eoi` (i8259.c:37, set by `init_8259A`).
    pub auto_eoi: bool,
}

impl Default for Pic8259 {
    fn default() -> Self {
        Self::new()
    }
}

impl Pic8259 {
    /// The upstream static initializer (`cached_irq_mask = 0xffff`).
    pub const fn new() -> Self {
        Self {
            cached_irq_mask: 0xffff,
            auto_eoi: false,
        }
    }

    /// `i8259A_irq_pending(irq)` (i8259.c:98-110): the REAL IRR poll
    /// — `inb(PIC_MASTER_CMD) & (1 << irq)` on the command port
    /// (`PIC_SLAVE_CMD` shifted for irqs 8-15), not a cached value.
    /// The `raw_spin_lock_irqsave(&i8259A_lock, …)` bracket is
    /// structural at this pin (single boot thread, callers at IF=0).
    /// This leg is reached from `startup_ioapic_irq`
    /// (io_apic.c:1564-1577) on later enable paths — NOT on the
    /// F.7c boot slice (docs/design/f7c-first-live-irq-notes.md
    /// step 3 correction: `irq_startup` for IRQ0 ran the chip
    /// callbacks — corrected in the F.7b-live-2 era-2 analysis to the
    /// no_irq→XT-PIC→IO-APIC timeline, i.e. the XT-PIC `irq_unmask`
    /// on the `irq_enable` leg, not `irq_startup`); ported +
    /// host-tested for completeness of the `legacy_pic` object.
    pub fn irq_pending<P: PicPortIo + ?Sized>(&self, pic: &mut P, irq: u32) -> bool {
        // Upstream text literally: `unsigned int mask = 1<<irq;`
        // then the slave half masks `mask >> 8` (i.e. `1<<(irq-8)`).
        let mask = 1u32 << irq;
        if irq < 8 {
            u32::from(pic.inb(PIC_MASTER_CMD)) & mask != 0
        } else {
            u32::from(pic.inb(PIC_SLAVE_CMD)) & (mask >> 8) != 0
        }
    }

    /// `cached_master_mask` = `__byte(0, cached_irq_mask)`
    /// (i8259.h:11).
    pub const fn cached_master_mask(&self) -> u8 {
        self.cached_irq_mask as u8
    }

    /// `cached_slave_mask` = `__byte(1, cached_irq_mask)`
    /// (i8259.h:12).
    pub const fn cached_slave_mask(&self) -> u8 {
        (self.cached_irq_mask >> 8) as u8
    }

    /// `mask_8259A_irq(irq)` (i8259.c:59-71) — reproduced literally,
    /// including the cached-byte-OUT quirk documented in the module
    /// header.
    pub fn mask_irq<P: PicPortIo + ?Sized>(&mut self, pic: &mut P, irq: u32) {
        let mask = 1u32 << irq;
        self.cached_irq_mask |= mask;
        if irq & 8 != 0 {
            pic.outb(PIC_SLAVE_IMR, self.cached_slave_mask());
        } else {
            pic.outb(PIC_MASTER_IMR, self.cached_master_mask());
        }
    }

    /// `unmask_8259A_irq(irq)` (i8259.c:78-88) — the AND-NOT cached
    /// update and the same cached-byte-OUT write. Reached from the
    /// `i8259A_chip.irq_unmask` (`enable_8259A_irq`, i8259.c:92-95)
    /// chip callback on the F.7b-live-2 startup leg: `init_ISA_irqs`
    /// (irqinit.c:54-74) binds XT-PIC to every legacy desc BEFORE
    /// `setup_default_timer_irq`'s `request_irq(0, …)` →
    /// `irq_startup` → `irq_enable` → `unmask_irq` runs it for
    /// IRQ0 (the corrected no_irq→XT-PIC→IO-APIC chip timeline).
    pub fn unmask_irq<P: PicPortIo + ?Sized>(&mut self, pic: &mut P, irq: u32) {
        let mask = !(1u32 << irq);
        self.cached_irq_mask &= mask;
        if irq & 8 != 0 {
            pic.outb(PIC_SLAVE_IMR, self.cached_slave_mask());
        } else {
            pic.outb(PIC_MASTER_IMR, self.cached_master_mask());
        }
    }

    /// `init_8259A(auto_eoi)` (i8259.c:262-306): the full master +
    /// slave ICW sequence (ICW2 vectors `ISA_IRQ_VECTOR(0)`/
    /// `ISA_IRQ_VECTOR(8)`, master cascade bit `1 << PIC_CASCADE_IR`,
    /// the AEOI arm for `auto_eoi`), the 100 µs settle, and the
    /// cached-mask restores.
    pub fn init_8259a<P: PicPortIo + ?Sized>(&mut self, pic: &mut P, auto_eoi: bool) {
        self.auto_eoi = auto_eoi;

        pic.outb(PIC_MASTER_IMR, 0xff); // "mask all of 8259A-1"

        // outb_pic — "this has to work on a wide range of PC
        // hardware".
        pic.outb(PIC_MASTER_CMD, ICW1_INIT64); // ICW1: master init
        pic.outb(PIC_MASTER_IMR, isa_irq_vector(0) as u8); // ICW2: 0x20
        pic.outb(PIC_MASTER_IMR, 1u8 << PIC_CASCADE_IR); // ICW3: slave on IR2
        pic.outb(
            PIC_MASTER_IMR,
            if auto_eoi {
                MASTER_ICW4_DEFAULT | PIC_ICW4_AEOI // ICW4: master AEOI
            } else {
                MASTER_ICW4_DEFAULT
            },
        );

        pic.outb(PIC_SLAVE_CMD, ICW1_INIT64); // ICW1: slave init
        pic.outb(PIC_SLAVE_IMR, isa_irq_vector(8) as u8); // ICW2: 0x28
        pic.outb(PIC_SLAVE_IMR, PIC_CASCADE_IR as u8); // ICW3: cascade
        pic.outb(PIC_SLAVE_IMR, SLAVE_ICW4_DEFAULT); // ICW4

        // "wait for 8259A to initialize" (the
        // i8259A_chip.irq_mask_ack arm switch is the irqchip object's
        // concern — not modeled here, the payload has no irqchip).
        pic.udelay(100);

        pic.outb(PIC_MASTER_IMR, self.cached_master_mask()); // restore
        pic.outb(PIC_SLAVE_IMR, self.cached_slave_mask()); // restore
    }
}
