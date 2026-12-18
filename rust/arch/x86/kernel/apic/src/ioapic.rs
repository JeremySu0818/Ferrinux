// SPDX-License-Identifier: GPL-2.0-only
//! F.7b — the IOAPIC substrate: the I/O-APIC register-window access,
//! the MP tables (`mp_ioapics[]` / `mp_irqs[]` / `gsi_top` /
//! `ioapic_i8259`) and the `apic_bsp_setup`/`setup_IO_APIC` boot legs
//! that program real state. Line citations are against the pinned
//! v7.3.9 source (arch/x86/kernel/apic/io_apic.c unless noted).
//!
//! Crate purity: every hardware touch goes through [`IoApicAccess`]
//! (the payload supplies MMIO over the identity-mapped window; the
//! host cells supply a mock device). No globals: the tables are plain
//! caller-owned data (the recorded representation deviation of the
//! F.7 era — upstream's file-static `io_apics[]`/`mp_irqs[]` become
//! methods on [`MpTables`]).

/// `IOAPIC_REG_ID` — register 0 (the unit id; union IO_APIC_reg_00,
/// mpspec_def.h: ID bits 24-31).
pub const IOAPIC_REG_ID: u8 = 0x00;
/// `IOAPIC_REG_VER` — register 1 (union IO_APIC_reg_01
/// mpspec_def.h:71-79: version = bits 0-7, `redirtab_entries - 1` =
/// bits 16-23). Read by `io_apic_get_version` (io_apic.c:2482) and
/// `io_apic_get_redir_entries` (io_apic.c:2342-2348).
pub const IOAPIC_REG_VER: u8 = 0x01;
/// The redirection-table register pair base: pin `p` lives at
/// `0x10 + 2*p` (low word) / `0x11 + 2*p` (high word) —
/// `__ioapic_read_entry` (io_apic.c:289-297).
pub const IOAPIC_RTE_BASE: u8 = 0x10;
/// The EOI-register byte offset inside the MMIO page (`writel(vector,
/// &io_apic->eoi)`, `io_apic_eoi` io_apic.c:265-270; struct io_apic:
/// index @+0x00, data window @+0x10, EOI @+0x20).
pub const IOAPIC_EOI_OFFSET: usize = 0x20;

/// `APIC_DELIVERY_MODE_SMI` (apicdef.h:25) — the RTE delivery-mode
/// field value (bits 8-10) that `clear_IO_APIC_pin` skips
/// (io_apic.c:473-476: "be sure we're not clearing an SMI pin").
pub const APIC_DELIVERY_MODE_SMI: u32 = 2;
/// `APIC_DELIVERY_MODE_EXTINT` (apicdef.h:28) — the mode
/// `enable_IO_APIC` scans for (io_apic.c:1289-1293).
pub const APIC_DELIVERY_MODE_EXTINT: u32 = 7;

/// RTE low-word bit 16: `masked` (struct IO_APIC_route_entry
/// mpspec_def.h: vector bits 0-7, delivery_mode bits 8-10, …, mask
/// bit 16).
pub const RTE_MASKED: u32 = 1 << 16;
/// RTE low-word bits 8-10: the delivery mode field.
pub const RTE_DELIVERY_MODE_SHIFT: u32 = 8;
/// RTE low-word bits 0-7: the vector field.
pub const RTE_VECTOR_MASK: u32 = 0xff;
/// RTE low-word bit 15: `level` (is_level trigger-mode bit).
pub const RTE_LEVEL: u32 = 1 << 15;
/// RTE low-word bit 14: `remote_irr` (`entry.irr`).
pub const RTE_REMOTE_IRR: u32 = 1 << 14;

/// `enum mp_irq_types` head (io_apic.c-side; `mp_INT`/`mp_ExtINT` are
/// the two `find_isa_irq_*` filters used by enable_IO_APIC/check_timer).
pub const MP_INT: u8 = 0;
/// `mp_ExtINT` (the virtual-wire source type; q35 MADTs carry none).
pub const MP_EXTINT: u8 = 1;
/// `mp_NMI` (decoded for table fidelity; the `find_isa_irq_*`
/// type-filter never matches it).
pub const MP_NMI: u8 = 2;

/// The `MP_ISA_BUS` id (asm/mpparse.h `MP_ISA_BUS` = 0) — `boot.c:1124`
/// marks it not-PCI (`set_bit(MP_ISA_BUS, mp_bus_not_pci)`), the
/// `test_bit(lbus, mp_bus_not_pci)` guard inside `find_isa_irq_pin/apic`
/// (io_apic.c:642/:656).
pub const MP_ISA_BUS: u8 = 0;

/// The MMIO window protocol (the `native_io_apic_read`/`io_apic_write`
/// pair, io_apic.c:272-287: `writel(reg, &index); readl/writel(&data)`
/// — index register at +0x00, data window at +0x10; plus the direct
/// EOI write of `io_apic_eoi`).
pub trait IoApicAccess {
    /// `io_apic_read(apic, reg)` (window-mediated).
    fn read_reg(&mut self, reg: u8) -> u32;
    /// `io_apic_write(apic, reg, value)` (window-mediated).
    fn write_reg(&mut self, reg: u8, value: u32);
    /// `io_apic_eoi(apic, vector)` — the direct +0x20 write.
    fn eoi(&mut self, vector: u32);

    /// The `io_apic_sync` dummy `readl(&io_apic->data)` (io_apic.c:
    /// 394-400) — a bare data-window read with NO index write
    /// (posting sync after an IOAPIC write).
    fn data_read(&mut self);

    /// `__ioapic_read_entry` (io_apic.c:289-297).
    fn read_entry(&mut self, pin: u8) -> (u32, u32) {
        let lo = self.read_reg(IOAPIC_RTE_BASE + 2 * pin);
        let hi = self.read_reg(IOAPIC_RTE_BASE + 2 * pin + 1);
        (lo, hi)
    }

    /// `__ioapic_write_entry` (io_apic.c:309-313): HIGH word first —
    /// "we need to write the high word first! If the mask bit in the
    /// low word is clear, we will enable the interrupt" (the comment
    /// at io_apic.c:303-308). The order is observable on real parts
    /// and pinned by the host cells.
    fn write_entry(&mut self, pin: u8, lo: u32, hi: u32) {
        self.write_reg(IOAPIC_RTE_BASE + 2 * pin + 1, hi);
        self.write_reg(IOAPIC_RTE_BASE + 2 * pin, lo);
    }
}

/// `struct IO_APIC_route_entry` viewed as its raw `{ w1, w2 }` union
/// (mpspec_def.h) — kept raw because `clear_IO_APIC_pin` compares
/// fields, flips `masked`/`is_level` and rewrites the whole entry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RouteEntry {
    /// Low word (vector, delivery mode, …, mask bit 16).
    pub w1: u32,
    /// High word (destination).
    pub w2: u32,
}

impl RouteEntry {
    /// `entry.masked` (bit 16 of w1).
    pub const fn masked(self) -> bool {
        self.w1 & RTE_MASKED != 0
    }
    /// `entry.delivery_mode` (bits 8-10 of w1).
    pub const fn delivery_mode(self) -> u32 {
        (self.w1 >> RTE_DELIVERY_MODE_SHIFT) & 0x7
    }
    /// `entry.vector` (bits 0-7 of w1).
    pub const fn vector(self) -> u32 {
        self.w1 & RTE_VECTOR_MASK
    }
    /// `entry.is_level` (bit 15 of w1).
    pub const fn is_level(self) -> bool {
        self.w1 & RTE_LEVEL != 0
    }
    /// `entry.irr` — `remote_irr` (bit 14 of w1).
    pub const fn irr(self) -> bool {
        self.w1 & RTE_REMOTE_IRR != 0
    }
    /// The masked-only entry `{ .masked = true }` (the `ioapic_mask_entry`
    /// literal, io_apic.c:322; "When we mask … write the low word
    /// first" is handled by `write_entry`'s high-word-first contract
    /// for full rewrites; the pure-mask write below carries only the
    /// mask bit).
    pub const MASKED_ONLY: RouteEntry = RouteEntry {
        w1: RTE_MASKED,
        w2: 0,
    };

    /// `data->entry.masked = masked` — the struct-bit write of
    /// `io_apic_modify_irq` (io_apic.c:381) carried by every
    /// subsequent entry rewrite.
    pub fn set_masked(&mut self, masked: bool) {
        if masked {
            self.w1 |= RTE_MASKED;
        } else {
            self.w1 &= !RTE_MASKED;
        }
    }
}

/// One registered I/O APIC — the fields of `struct io_apic`
/// (`mp_config` id/address/apicver + the GSI routing) that the boot
/// legs consume.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MpIoapic {
    /// `mp_config.apicid` (`io_apic_unique_id` — the q35 golden has
    /// one unique id 0; the duplicate-id remap leg is out of model).
    pub id: u8,
    /// `mp_config.apicaddr` (MADT entry field).
    pub address: u32,
    /// `gsi_cfg.gsi_base` (MADT entry field).
    pub gsi_base: u32,
    /// `gsi_cfg.gsi_end = gsi_base + entries - 1` (io_apic.c:2716).
    pub gsi_end: u32,
    /// `nr_registers = entries` — `io_apic_get_redir_entries`
    /// (io_apic.c:2342-2352: `((VER >> 16) & 0xff) + 1`).
    pub nr_entries: u32,
    /// `mp_config.apicver` — `io_apic_get_version` (io_apic.c:2482-2490:
    /// `VER & 0xff`; the `>= 0x20` test gates `__eoi_ioapic_pin`).
    pub apicver: u8,
}

/// One MP interrupt entry — `struct mpc_config_interrupt` as built by
/// `mp_register_irq` from the MADT override/NMI sources (srcbus,
/// srcbusirq, dstapic-id, dstirq pin, irqtype).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MpIrq {
    /// `srcbus` (MP_ISA_BUS for every ACPI-sourced entry — boot.c
    /// registers them with `mp_register_irq(..., MP_ISA_BUS, ...)`).
    pub srcbus: u8,
    /// `srcbusirq` — the ISA source line.
    pub srcbusirq: u8,
    /// `dstapic` — the destination IOAPIC **id** (not index).
    pub dstapic: u8,
    /// `dstirq` — the IOAPIC pin (GSI relative to that ioapic's base
    /// for the ACPI leg).
    pub dstirq: u8,
    /// `irqtype` (`MP_INT`/`MP_EXTINT`/`MP_NMI`).
    pub irqtype: u8,
    /// `irqflag` — the MP trigger/polarity encoding (mpspec_def.h:
    /// 131-141: polarity bits 0-1, trigger bits 2-3). The ACPI MADT
    /// override leg builds it as `(trigger << 2) | polarity` from
    /// the raw `inti_flags` (acpi/boot.c:454); QEMU's timer override
    /// carries 0x0000 = `conforms to bus spec` (DEFAULT/DEFAULT).
    pub irqflag: u16,
}

/// `MP_IRQPOL_MASK` (mpspec_def.h:135).
pub const MP_IRQPOL_MASK: u16 = 0x3;
/// `MP_IRQPOL_DEFAULT` (mpspec_def.h:131).
pub const MP_IRQPOL_DEFAULT: u16 = 0x0;
/// `MP_IRQPOL_ACTIVE_HIGH` (mpspec_def.h:132).
pub const MP_IRQPOL_ACTIVE_HIGH: u16 = 0x1;
/// `MP_IRQPOL_RESERVED` (mpspec_def.h:133).
pub const MP_IRQPOL_RESERVED: u16 = 0x2;
/// `MP_IRQPOL_ACTIVE_LOW` (mpspec_def.h:134).
pub const MP_IRQPOL_ACTIVE_LOW: u16 = 0x3;

/// `MP_IRQTRIG_MASK` (mpspec_def.h:141).
pub const MP_IRQTRIG_MASK: u16 = 0xc;
/// `MP_IRQTRIG_DEFAULT` (mpspec_def.h:137).
pub const MP_IRQTRIG_DEFAULT: u16 = 0x0;
/// `MP_IRQTRIG_EDGE` (mpspec_def.h:138).
pub const MP_IRQTRIG_EDGE: u16 = 0x4;
/// `MP_IRQTRIG_RESERVED` (mpspec_def.h:139).
pub const MP_IRQTRIG_RESERVED: u16 = 0x8;
/// `MP_IRQTRIG_LEVEL` (mpspec_def.h:140).
pub const MP_IRQTRIG_LEVEL: u16 = 0xc;

/// The failure modes of the IOAPIC boot legs (each one an explicit
/// out-of-model boundary for the payload — never a masked success).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IoApicError {
    /// `MAX_IO_APICS` exhausted (`mp_register_ioapic` :2685-2687
    /// returns -ENOSPC; q35 registers exactly one).
    TooManyIoApics,
    /// `bad_ioapic_register` (io_apic.c:2637-2652): regs 0/1/2 all
    /// ones — a dead IOAPIC decode.
    DeadRegister,
    /// The GSI-range overlap check inside `mp_register_ioapic`
    /// (io_apic.c:2717-2731 — pr_warn + the range is refused).
    GsiRangeOverlap,
    /// `clear_IO_APIC_pin`'s final read-back still shows `irr`
    /// (io_apic.c:505-509 pr_err "Unable to reset IRR").
    IrrStuck,
}

/// The `enable_IO_APIC` i8259-discovery outcome beyond the golden
/// `{ -1, -1 }`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum I8259Discovery {
    /// Nothing found in hardware, nothing in the MP table — the q35
    /// golden (`ioapic_i8259 = { -1, -1 }` stays).
    None,
    /// A pin found UNMASKED in ExtINT mode in hardware
    /// (io_apic.c:1289-1293) — the virtual-wire legs that consume it
    /// are a different boot model; out of scope at this pin.
    HardwareExtint { pin: i32, apic: i32 },
    /// The MP table reports an ExtINT source the hardware does not
    /// have — upstream's pr_warn "ExtINT not setup in hardware but
    /// reported by MP table" (io_apic.c:1307-1311).
    MpTableExtint { pin: i32, apic: i32 },
    /// Hardware and MP table disagree — upstream's
    /// "MP-table and IO APIC disagree about the i8259 connection"
    /// pr_warn (io_apic.c:1313-1316).
    Disagree,
}

/// The MP tables of the golden single-IOAPIC family (the caller's
/// slot counts bound the arrays; `mp_register_ioapic`'s MAX_IO_APICS
/// leg is the `TooManyIoApics` error, and MAX_IRQ_SOURCES the
/// `mp_irq_entries` capacity — out-of-model overflow errors, never
/// silent drops).
#[derive(Clone)]
pub struct MpTables<const NIO: usize, const NIR: usize> {
    /// `io_apics[]` (slot order = registration order; upstream indexes
    /// by ioapic INDEX and stores the id inside).
    pub ioapics: [MpIoapic; NIO],
    /// `nr_ioapics`.
    pub nr_ioapics: usize,
    /// `u32 gsi_top` (io_apic.c:163; raised at :2749-2750).
    pub gsi_top: u32,
    /// `mp_irqs[]` + `mp_irq_entries`.
    pub mp_irqs: [MpIrq; NIR],
    /// `mp_irq_entries`.
    pub mp_irq_entries: usize,
    /// `test_bit(MP_ISA_BUS, mp_bus_not_pci)` — set once by the ACPI
    /// MADT walk (boot.c:1124).
    pub isa_bus_not_pci: bool,
    /// `static struct { int pin, apic; } ioapic_i8259 = { -1, -1 }`
    /// (io_apic.c:1270).
    pub ioapic_i8259_pin: i32,
    /// (the `.apic` half — the IOAPIC INDEX, not id).
    pub ioapic_i8259_apic: i32,
}

impl<const NIO: usize, const NIR: usize> Default for MpTables<NIO, NIR> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const NIO: usize, const NIR: usize> MpTables<NIO, NIR> {
    /// The empty tables: `ioapic_i8259 = { -1, -1 }` is upstream's
    /// initializer.
    pub const fn new() -> Self {
        Self {
            ioapics: [MpIoapic {
                id: 0,
                address: 0,
                gsi_base: 0,
                gsi_end: 0,
                nr_entries: 0,
                apicver: 0,
            }; NIO],
            nr_ioapics: 0,
            gsi_top: 0,
            mp_irqs: [MpIrq {
                srcbus: 0,
                srcbusirq: 0,
                dstapic: 0,
                dstirq: 0,
                irqtype: 0,
                irqflag: 0,
            }; NIR],
            mp_irq_entries: 0,
            isa_bus_not_pci: false,
            ioapic_i8259_pin: -1,
            ioapic_i8259_apic: -1,
        }
    }

    /// The ioapic INDEX whose id is `id` (the `for_each_ioapic` +
    /// `mpc_ioapic_id` scans), or `None`.
    pub fn ioapic_index_by_id(&self, id: u8) -> Option<usize> {
        (0..self.nr_ioapics).find(|&i| self.ioapics[i].id == id)
    }

    /// `mp_register_ioapic` (io_apic.c:2672-2758) minus the fixmap and
    /// irqdomain legs: the `bad_ioapic_register` probe (:2703, body
    /// :2637-2652), the VER decode (:2709/:2715 →
    /// io_apic_get_version/get_redir_entries), the GSI-range overlap
    /// check (:2717-2731) and the `gsi_top`/`nr_ioapics` updates
    /// (:2749-2752).
    pub fn mp_register_ioapic<A: IoApicAccess + ?Sized>(
        &mut self,
        io: &mut A,
        id: u8,
        address: u32,
        gsi_base: u32,
    ) -> Result<usize, IoApicError> {
        // :2685-2687 — `idx = nr_ioapics; if (idx >= MAX_IO_APICS)
        // return -ENOSPC;`
        let idx = self.nr_ioapics;
        if idx >= NIO {
            return Err(IoApicError::TooManyIoApics);
        }

        // bad_ioapic_register (io_apic.c:2637-2652): the dead-decode
        // probe reads regs 0, 1 and 2.
        let r0 = io.read_reg(IOAPIC_REG_ID);
        let r1 = io.read_reg(IOAPIC_REG_VER);
        let r2 = io.read_reg(0x02);
        if r0 == u32::MAX && r1 == u32::MAX && r2 == u32::MAX {
            return Err(IoApicError::DeadRegister);
        }

        // io_apic_get_version (:2482-2490) + io_apic_get_redir_entries
        // (:2342-2352).
        let apicver = (r1 & 0xff) as u8;
        let entries = ((r1 >> 16) & 0xff) + 1;
        let gsi_end = gsi_base + entries - 1;

        // The GSI-range overlap check (:2717-2731) against every
        // already-registered ioapic.
        for prev in &self.ioapics[..self.nr_ioapics] {
            let overlap = (gsi_base >= prev.gsi_base && gsi_base <= prev.gsi_end)
                || (gsi_end >= prev.gsi_base && gsi_end <= prev.gsi_end);
            if overlap {
                return Err(IoApicError::GsiRangeOverlap);
            }
        }

        self.ioapics[idx] = MpIoapic {
            id,
            address,
            gsi_base,
            gsi_end,
            nr_entries: entries,
            apicver,
        };
        if gsi_end >= self.gsi_top {
            self.gsi_top = gsi_end + 1; // :2749-2750
        }
        self.nr_ioapics = idx + 1; // :2751-2752
        Ok(idx)
    }

    /// `mp_register_irq` — the `mp_irqs[mp_irq_entries++]` append
    /// (the boot.c legs call it once per MADT override/NMI entry;
    /// the identity `source==gsi==2` skip is boot.c's own
    /// `acpi_parse_int_src_ovr` filter applied by the caller).
    pub fn mp_register_irq(&mut self, irq: MpIrq) -> Result<(), IoApicError> {
        if self.mp_irq_entries >= NIR {
            // MAX_IRQ_SOURCES (mp_register_irq refuses; the payload
            // boundary sentinel).
            return Err(IoApicError::TooManyIoApics);
        }
        self.mp_irqs[self.mp_irq_entries] = irq;
        self.mp_irq_entries += 1;
        Ok(())
    }

    /// `find_isa_irq_pin` (io_apic.c:635-647): the first `mp_irqs`
    /// entry on a not-PCI bus with `irqtype == ty` and
    /// `srcbusirq == irq` → its `dstirq`; else -1.
    pub fn find_isa_irq_pin(&self, irq: u8, ty: u8) -> i32 {
        for i in 0..self.mp_irq_entries {
            let e = self.mp_irqs[i];
            if e.srcbus == MP_ISA_BUS
                && self.isa_bus_not_pci
                && e.irqtype == ty
                && e.srcbusirq == irq
            {
                return e.dstirq as i32;
            }
        }
        -1
    }

    /// `find_isa_irq_apic` (io_apic.c:649-670): the matching entry's
    /// `dstapic` id resolved through the `for_each_ioapic` +
    /// `mpc_ioapic_id` scan → the ioapic INDEX; else -1.
    pub fn find_isa_irq_apic(&self, irq: u8, ty: u8) -> i32 {
        let mut found = None;
        for i in 0..self.mp_irq_entries {
            let e = self.mp_irqs[i];
            if e.srcbus == MP_ISA_BUS
                && self.isa_bus_not_pci
                && e.irqtype == ty
                && e.srcbusirq == irq
            {
                found = Some(e);
                break;
            }
        }
        match found {
            Some(e) => match self.ioapic_index_by_id(e.dstapic) {
                Some(idx) => idx as i32,
                None => -1,
            },
            None => -1,
        }
    }

    /// `find_irq_entry(apic, pin, type)` — the `dstapic`-id +
    /// `dstirq == pin` + type scan (io_apic.c-side helper; the
    /// entry INDEX, else -1).
    pub fn find_irq_entry(&self, apic_idx: usize, pin: u8, ty: u8) -> i32 {
        if apic_idx >= self.nr_ioapics {
            return -1;
        }
        let id = self.ioapics[apic_idx].id;
        for i in 0..self.mp_irq_entries {
            let e = self.mp_irqs[i];
            if e.dstapic == id && e.dstirq == pin && e.irqtype == ty {
                return i as i32;
            }
        }
        -1
    }

    /// `irq_active_low(idx)` (io_apic.c:673-697): the
    /// `MP_IRQPOL_MASK` decode over `mp_irqs[idx].irqflag`; the
    /// DEFAULT leg is `!test_bit(bus, mp_bus_not_pci)` (PCI defaults
    /// low-active, [E]ISA high-active). The RESERVED leg's pr_warn
    /// "IOAPIC: Invalid polarity: 2, defaulting to low\n" surfaces
    /// through the returned warning flag (the payload formats it).
    ///
    /// Returns `(active_low, warn_reserved_polarity)`.
    #[must_use]
    pub fn irq_active_low(&self, idx: usize) -> (bool, bool) {
        let e = self.mp_irqs[idx];
        let bus_pci = !(e.srcbus == MP_ISA_BUS && self.isa_bus_not_pci);
        match e.irqflag & MP_IRQPOL_MASK {
            // "Conforms to spec, ie. bus-type dependent polarity."
            MP_IRQPOL_DEFAULT => (bus_pci, false),
            MP_IRQPOL_ACTIVE_HIGH => (false, false),
            // RESERVED falls through to ACTIVE_LOW (upstream
            // fallthrough) with the warning.
            MP_IRQPOL_RESERVED => (true, true),
            _ => (true, false),
        }
    }

    /// `irq_is_level(idx)` (io_apic.c:737-757): the
    /// `MP_IRQTRIG_MASK` decode; the DEFAULT leg is
    /// `!test_bit(bus, mp_bus_not_pci)` + `eisa_irq_is_level` —
    /// `CONFIG_EISA` is NOT set in the pinned config, so the stub
    /// (io_apic.c:731-735, "return level") is the exact leg here.
    /// The RESERVED leg's pr_warn "IOAPIC: Invalid trigger mode 2
    /// defaulting to level\n" surfaces through the warning flag.
    ///
    /// Returns `(is_level, warn_reserved_trigger)`.
    #[must_use]
    pub fn irq_is_level(&self, idx: usize) -> (bool, bool) {
        let e = self.mp_irqs[idx];
        let bus_pci = !(e.srcbus == MP_ISA_BUS && self.isa_bus_not_pci);
        match e.irqflag & MP_IRQTRIG_MASK {
            MP_IRQTRIG_DEFAULT => (bus_pci, false),
            MP_IRQTRIG_EDGE => (false, false),
            MP_IRQTRIG_RESERVED => (true, true),
            _ => (true, false),
        }
    }

    /// `enable_IO_APIC` (io_apic.c:1272-1320) up to (and including)
    /// `clear_IO_APIC`: the ExtINT RTE scan over every pin of every
    /// ioapic, the MP-table fallback + the two disagree legs, then the
    /// mask-all sweep. The golden q35 outcome is
    /// `I8259Discovery::None` + `ioapic_i8259 = { -1, -1 }` (BIOS
    /// leaves every RTE masked, and the MADT has no ExtINT source).
    pub fn enable_io_apic<A: IoApicAccess + ?Sized>(
        &mut self,
        io: &mut A,
    ) -> Result<I8259Discovery, IoApicError> {
        // :1276-1279: `if (ioapic_is_disabled) nr_ioapics = 0;` +
        // `if (!nr_legacy_irqs() || !nr_ioapics) return;` — both
        // legs are out of model here (noapic/acpi_noirq); the caller
        // (payload) pins nr_legacy_irqs()==16 and gates nr_ioapics.

        // :1281-1296 the for_each_ioapic_pin ExtINT scan (the first
        // unmasked ExtINT RTE wins; `break`s out of both loops).
        let mut hw: Option<(i32, i32)> = None;
        'scan: for apic in 0..self.nr_ioapics {
            for pin in 0..self.ioapics[apic].nr_entries {
                let (lo, hi) = io.read_entry(pin as u8);
                let e = RouteEntry { w1: lo, w2: hi };
                if !e.masked() && e.delivery_mode() == APIC_DELIVERY_MODE_EXTINT {
                    self.ioapic_i8259_apic = apic as i32;
                    self.ioapic_i8259_pin = pin as i32;
                    hw = Some((pin as i32, apic as i32));
                    break 'scan;
                }
            }
        }

        // :1304-1311 the MP-table ExtINT lookup + the "trust the MP
        // table if nothing is setup in the hardware" fallback (whose
        // upstream leg ALSO pr_warns — the payload treats any
        // discovery beyond `None` as an explicit out-of-model leg,
        // since the RTE programming that consumes it lands with the
        // vector-programming era).
        let i8259_pin = self.find_isa_irq_pin(0, MP_EXTINT);
        let i8259_apic = self.find_isa_irq_apic(0, MP_EXTINT);

        // :1313-1316 the hardware-vs-MP-table disagreement leg.
        let disagree = (self.ioapic_i8259_apic != i8259_apic || self.ioapic_i8259_pin != i8259_pin)
            && i8259_pin >= 0
            && self.ioapic_i8259_pin >= 0;

        // :1318 — clear_IO_APIC() runs unconditionally after the
        // discovery.
        self.clear_io_apic(io)?;

        if disagree {
            return Ok(I8259Discovery::Disagree);
        }
        if let Some((pin, apic)) = hw {
            return Ok(I8259Discovery::HardwareExtint { pin, apic });
        }
        if self.ioapic_i8259_pin == -1 && i8259_pin >= 0 {
            // The :1307-1311 fallback branch: upstream ADOPTS the
            // MP-table values; the payload surfaces the leg (and the
            // pr_warn it carries) as an explicit boundary instead of
            // adopting it at this pin.
            return Ok(I8259Discovery::MpTableExtint {
                pin: i8259_pin,
                apic: i8259_apic,
            });
        }
        Ok(I8259Discovery::None)
    }

    /// `clear_IO_APIC` (io_apic.c:513-519): every pin of every
    /// ioapic through `clear_IO_APIC_pin` (:468-509).
    pub fn clear_io_apic<A: IoApicAccess + ?Sized>(
        &mut self,
        io: &mut A,
    ) -> Result<(), IoApicError> {
        for apic in 0..self.nr_ioapics {
            for pin in 0..self.ioapics[apic].nr_entries {
                self.clear_io_apic_pin(io, apic, pin as u8)?;
            }
        }
        Ok(())
    }

    /// `clear_IO_APIC_pin` (io_apic.c:468-509) — SMI-pin skip,
    /// the un-mask-then-remask leg with re-read, the remote-IRR EOI
    /// leg (`__eoi_ioapic_pin`: `mpc_ioapic_ver >= 0x20` → the direct
    /// EOI write, else the mask/edge/restore dance), then the final
    /// `ioapic_mask_entry` (:322-326: `{ .masked = true }`, high word
    /// first) + read-back gate.
    pub fn clear_io_apic_pin<A: IoApicAccess + ?Sized>(
        &mut self,
        io: &mut A,
        apic: usize,
        pin: u8,
    ) -> Result<(), IoApicError> {
        let (lo, hi) = io.read_entry(pin);
        let mut entry = RouteEntry { w1: lo, w2: hi };

        // :473-476 — never clear an SMI pin.
        if entry.delivery_mode() == APIC_DELIVERY_MODE_SMI {
            return Ok(());
        }

        // :481-485 — force the mask, then re-read (the re-read feeds
        // the irr/level checks below).
        if !entry.masked() {
            entry.w1 |= RTE_MASKED;
            io.write_entry(pin, entry.w1, entry.w2);
            let (lo, hi) = io.read_entry(pin);
            entry = RouteEntry { w1: lo, w2: hi };
        }

        // :487-498 — remote IRR pending: force level, then EOI the
        // pin. The q35 golden pins irr == 0 so neither leg runs;
        // both are implemented for fidelity.
        if entry.irr() {
            let ver = self.ioapics[apic].apicver;
            if !entry.is_level() {
                entry.w1 |= RTE_LEVEL;
                io.write_entry(pin, entry.w1, entry.w2);
            }
            if ver >= 0x20 {
                io.eoi(entry.vector());
            } else {
                // __eoi_ioapic_pin's pre-0x20 leg: mask+edge, then
                // restore the previous (level) entry.
                let masked_edge = RouteEntry {
                    w1: (entry.w1 | RTE_MASKED) & !RTE_LEVEL,
                    w2: entry.w2,
                };
                io.write_entry(pin, masked_edge.w1, masked_edge.w2);
                io.write_entry(pin, entry.w1, entry.w2);
            }
        }

        // :500-509 — clear everything but the mask bit; read back;
        // a stuck irr is an error (upstream pr_err).
        io.write_entry(pin, RouteEntry::MASKED_ONLY.w1, RouteEntry::MASKED_ONLY.w2);
        let (lo, hi) = io.read_entry(pin);
        let rb = RouteEntry { w1: lo, w2: hi };
        if rb.irr() {
            return Err(IoApicError::IrrStuck);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// F.7c: the `mp_chip_data` object + the activate/deactivate RTE legs
// (io_apic.c:93-100, 2843-2951) — the minimal domain-driver slice the
// check_timer de/activate pair consumes (docs/design/
// f7c-first-live-irq-notes.md step 4/5; the full irq_domain machinery
// stays the recorded F.7b-live-2 obligation).
// ---------------------------------------------------------------------------

/// `entry.dest_mode_logical` (bit 11 of w1, io_apic.h:63).
pub const RTE_DEST_MODE_LOGICAL: u32 = 1 << 11;
/// `entry.active_low` (bit 13 of w1, io_apic.h:65).
pub const RTE_ACTIVE_LOW: u32 = 1 << 13;
/// `destid_0_7` — the destination in bits 24-31 of w2 (io_apic.h:72,
/// the physical `dest` field of the high word).
pub const RTE_DEST_SHIFT: u32 = 24;

impl RouteEntry {
    /// `entry.dest_mode_logical`.
    #[must_use]
    pub const fn dest_mode_logical(self) -> bool {
        self.w1 & RTE_DEST_MODE_LOGICAL != 0
    }
    /// `entry.active_low`.
    #[must_use]
    pub const fn active_low(self) -> bool {
        self.w1 & RTE_ACTIVE_LOW != 0
    }
    /// `destid_0_7` (w2 bits 24-31).
    #[must_use]
    pub const fn dest(self) -> u32 {
        (self.w2 >> RTE_DEST_SHIFT) & 0xff
    }
    /// Assemble the `{ vector, delivery_mode, dest_mode_logical,
    /// active_low, is_level, masked, dest }` entry (`w1`/`w2`
    /// encoding per io_apic.h:58-73; every other field is
    /// zero/reserved at these write sites).
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub const fn assemble(
        vector: u32,
        delivery_mode: u32,
        dest_mode_logical: bool,
        active_low: bool,
        is_level: bool,
        masked: bool,
        dest: u32,
    ) -> Self {
        let mut w1 = vector & RTE_VECTOR_MASK;
        w1 |= (delivery_mode & 0x7) << RTE_DELIVERY_MODE_SHIFT;
        if dest_mode_logical {
            w1 |= RTE_DEST_MODE_LOGICAL;
        }
        if active_low {
            w1 |= RTE_ACTIVE_LOW;
        }
        if is_level {
            w1 |= RTE_LEVEL;
        }
        if masked {
            w1 |= RTE_MASKED;
        }
        Self {
            w1,
            w2: (dest & 0xff) << RTE_DEST_SHIFT,
        }
    }
}

/// `struct mp_chip_data` (io_apic.c:93-100). The `irq_2_pin` list is
/// the fixed-slot mirror (`add_pin_to_irq_node` appends; the
/// MAX-4-slot bound per chip data is a loud boundary — a QEMU pin
/// count never exceeds it and duplicates are rejected like
/// upstream's "Don't allow duplicates" :343-347).
#[derive(Clone, Copy, Debug)]
pub struct MpChipData {
    /// `entry` — the pre-configured RTE (`mp_preconfigure_entry`),
    /// then the routing fields (`ioapic_setup_msg_from_msi`).
    pub entry: RouteEntry,
    /// `is_level`.
    pub is_level: bool,
    /// `active_low`.
    pub active_low: bool,
    /// `isa_irq`.
    pub isa_irq: bool,
    /// `count`.
    pub count: u32,
    /// `irq_2_pin` entries as `{ ioapic INDEX, pin }` pairs.
    pub pins: [(usize, u8); 4],
    /// `irq_2_pin` length.
    pub n_pins: usize,
}

/// `add_pin_to_irq_node` (io_apic.c:339-368) reduced: append the
/// `{ apic, pin }`, rejecting duplicates (upstream's "Don't allow
/// duplicates") and reporting the fixed-slot bound as the `false`
/// out-of-model boundary.
impl MpChipData {
    /// Fresh chip data for an ISA pin (the virq0/pin2 shape).
    #[must_use]
    pub const fn new(isa_irq: bool) -> Self {
        Self {
            entry: RouteEntry { w1: 0, w2: 0 },
            is_level: false,
            active_low: false,
            isa_irq,
            count: 0,
            pins: [(0, 0); 4],
            n_pins: 0,
        }
    }

    /// `add_pin_to_irq_node` (+ the `data->count++` of the
    /// `mp_map_pin_to_irq` alloc leg happens at the CALLER,
    /// io_apic.c:867-868, where the alloc bookkeeping lives).
    pub fn add_pin(&mut self, apic: usize, pin: u8) -> bool {
        for &(a, p) in &self.pins[..self.n_pins] {
            if a == apic && p == pin {
                return true; // "Don't allow duplicates" — upstream
                             // returns the existing entry (true).
            }
        }
        if self.n_pins >= self.pins.len() {
            return false; // loud slot bound
        }
        self.pins[self.n_pins] = (apic, pin);
        self.n_pins += 1;
        true
    }

    /// `mp_irqdomain_get_attr` (io_apic.c:2818-2833, the
    /// `info->ioapic.valid` leg — the MP-table/ACPI override attrs
    /// resolved by the caller through `__acpi_get_override_irq`).
    pub fn set_attr(&mut self, is_level: bool, active_low: bool) {
        self.is_level = is_level;
        self.active_low = active_low;
    }

    /// `mp_preconfigure_entry` (io_apic.c:2843-2856): zero the entry,
    /// copy the trigger/polarity bits and set
    /// `masked = is_level` — "Mask level triggered irqs. Edge
    /// triggered irqs are masked by the irq core code in case they
    /// fire." The entry is NOT written here ("just preconfigured …
    /// This happens later during activation").
    pub fn preconfigure_entry(&mut self) {
        self.entry = RouteEntry::assemble(
            0,
            0,
            false,
            self.active_low,
            self.is_level,
            self.is_level,
            0,
        );
    }

    /// `ioapic_setup_msg_from_msi` (io_apic.c:2046-2082) for the
    /// x86 vector-domain parent: `irq_chip_compose_msi_msg` yields
    /// the `{ vector, delivery_mode, dest_mode_logical, ir bits,
    /// dest }` routing from the `irq_cfg` — the legacy fixed
    /// assignment supplies these directly (vector from the reserved
    /// cfg, Fixed delivery, physical, dest 0).
    pub fn setup_msg_routing(&mut self, vector: u32, dest: u32) {
        // "Real vector / Delivery mode (for DMAR/IR all 0)" — fixed
        // delivery mode 0; "Destination mode or DMAR/IR index bit
        // 15" — physical (0); "DMAR/IR: 1, 0 for all other modes" —
        // 0; `ir_index_0_14` = 0 in the virtual (non-IR) mode.
        let e = &mut self.entry;
        // Rewrite w1's routing bits while KEEPING the preconfigured
        // is_level/active_low/masked bits (the C writes the fields
        // individually into the same entry).
        let keep = e.w1 & (RTE_LEVEL | RTE_ACTIVE_LOW | RTE_MASKED);
        e.w1 = (e.w1 & !0xffff) | (vector & RTE_VECTOR_MASK) | keep;
        e.w2 = (dest & 0xff) << RTE_DEST_SHIFT;
    }
}

/// `mp_irqdomain_activate` (io_apic.c:2933-2937, the
/// `guard(raw_spinlock_irqsave)(&ioapic_lock)` is structural) →
/// `ioapic_configure_entry` (io_apic.c:2084-2093): write the chip
/// data's full entry to EVERY irq_2_pin pin via
/// `__ioapic_write_entry` (HIGH word first — the `write_entry`
/// contract). Returns `false` only via the fixed-slot boundary
/// (never in the golden family).
pub fn mp_irqdomain_activate<A: IoApicAccess + ?Sized>(io: &mut A, data: &MpChipData) -> bool {
    for &(apic, pin) in &data.pins[..data.n_pins] {
        let _ = apic; // single-ioapic window: the caller's `A` is the
                      // pin's ioapic accessor (q35 golden: one).
        io.write_entry(pin, data.entry.w1, data.entry.w2);
    }
    true
}

/// `mp_irqdomain_deactivate` (io_apic.c:2940-2945) →
/// `ioapic_mask_entry` (io_apic.c:321-331): the masked-only entry,
/// LOW word FIRST ("When we mask an IO APIC routing entry, we need
/// to write the low word first, in order to set the mask bit before
/// we change the high bits!").
pub fn mp_irqdomain_deactivate<A: IoApicAccess + ?Sized>(io: &mut A, data: &MpChipData) {
    for &(apic, pin) in &data.pins[..data.n_pins] {
        let _ = apic;
        io.write_reg(IOAPIC_RTE_BASE + 2 * pin, RTE_MASKED);
        io.write_reg(IOAPIC_RTE_BASE + 2 * pin + 1, 0);
    }
}

/// `io_apic_modify_irq(data, masked, final)` (io_apic.c:376-390):
/// set `data->entry.masked` (the software entry carries the bit into
/// every later rewrite), then per `irq_2_pin` entry write the LOW
/// word straight through the window (`io_apic_write(apic,
/// 0x10 + 2*pin, data->entry.w1)` — single write, no high word, no
/// read-modify-write), then run the `final` leg per pin
/// (`io_apic_sync`: the dummy data-port read, io_apic.c:394-400).
/// `mask_ioapic_irq`/`unmask_ioapic_irq` run with the sync
/// (`io_apic_sync`); `__unmask_ioapic` — the `startup_ioapic_irq`
/// leg — passes NULL (no sync).
pub fn io_apic_modify_irq<A: IoApicAccess + ?Sized>(
    io: &mut A,
    data: &mut MpChipData,
    masked: bool,
    sync: bool,
) {
    data.entry.set_masked(masked);
    for &(apic, pin) in &data.pins[..data.n_pins] {
        let _ = apic; // single-ioapic window: the caller's `A` is the
                      // pin's ioapic accessor (q35 golden: one).
        io.write_reg(IOAPIC_RTE_BASE + 2 * pin, data.entry.w1);
        if sync {
            io.data_read();
        }
    }
}
