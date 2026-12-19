// SPDX-License-Identifier: GPL-2.0-only
//! ≙ `arch/x86/pci/direct.c` (pinned v7.3.9; cites line-verified
//! 2026-12-19): the conf1/conf2 raw ops (:20-83/:95-176),
//! `pci_sanity_check` (:197-224), `pci_check_type1` (:226-241),
//! `pci_check_type2` (:243-259), `pci_direct_init` (:264-281) and
//! `pci_direct_probe` (:283-313). The `raw_spin_lock_irqsave` /
//! `local_irq_save` regions are single-CPU boot-ordered (recorded).
//! Upstream calls `dmi_get_bios_year()` inline; the crate cannot
//! scan DMI, so the year travels as a call parameter (the payload
//! scans the real DMI anchor + type-0 record).

use crate::{
    PciIo, PciPrint, PciTable, RawOps, PCIBIOS_DEVICE_NOT_FOUND, PCI_CLASS_BRIDGE_HOST,
    PCI_CLASS_DEVICE, PCI_CLASS_DISPLAY_VGA, PCI_HAS_IO_ECS, PCI_NO_CHECKS, PCI_PROBE_CONF1,
    PCI_PROBE_CONF2, PCI_VENDOR_ID, PCI_VENDOR_ID_COMPAQ, PCI_VENDOR_ID_INTEL,
};

// direct.c:17-18 PCI_CONF1_ADDRESS (devfn split SLOT<<11 | FUNC<<8).
pub const fn conf1_address(bus: u32, devfn: u32, reg: u32) -> u32 {
    0x8000_0000 | ((bus & 0xff) << 16) | ((devfn >> 3) << 11) | ((devfn & 7) << 8) | (reg & 0xfc)
}
// direct.c:93 PCI_CONF2_ADDRESS.
pub const fn conf2_address(dev: u32, reg: u32) -> u16 {
    0xC000 | ((dev & 0x1f) << 8) as u16 | (reg & 0xff) as u16
}

fn io_read(io: &PciIo, port: u16, len: u8) -> u32 {
    (io.rin)(port, len)
}
fn io_write(io: &PciIo, port: u16, len: u8, val: u32) {
    (io.rout)(port, len, val)
}

/// ≙ `pci_conf1_read()` (:20-49). Returns `(rc, value)`; the
/// :24-28 guard fills `!0`.
pub fn conf1_read(io: &PciIo, seg: u32, bus: u32, devfn: u32, reg: u32, len: u8) -> (i32, u32) {
    if seg != 0 || bus > 255 || devfn > 255 || reg > 4095 {
        return (-22, u32::MAX); // -EINVAL; *value = -1
    }
    io_write(io, 0xCF8, 4, conf1_address(bus, devfn, reg));
    let v = match len {
        1 => io_read(io, 0xCFC + (reg & 3) as u16, 1),
        2 => io_read(io, 0xCFC + (reg & 2) as u16, 2),
        _ /* 4 */ => io_read(io, 0xCFC, 4),
    };
    (0, v)
}

/// ≙ `pci_conf1_write()` (:51-83).
pub fn conf1_write(io: &PciIo, seg: u32, bus: u32, devfn: u32, reg: u32, len: u8, val: u32) -> i32 {
    if seg != 0 || bus > 255 || devfn > 255 || reg > 4095 {
        return -22; // -EINVAL
    }
    io_write(io, 0xCF8, 4, conf1_address(bus, devfn, reg));
    match len {
        1 => io_write(io, 0xCFC + (reg & 3) as u16, 1, val),
        2 => io_write(io, 0xCFC + (reg & 2) as u16, 2, val),
        _ => io_write(io, 0xCFC, 4, val),
    }
    0
}

/// ≙ `pci_conf2_read()` (:95-137). The C `WARN_ON(seg)` (:102) is a
/// stack-dump leg — recorded absent (result unaffected). The
/// `dev & 0x10` leg (:115-116) returns `PCIBIOS_DEVICE_NOT_FOUND`
/// with `*value` untouched in C — modelled as the rc with value 0
/// (callers ignore the value on rc != 0; the sanity loop `continue`s).
pub fn conf2_read(io: &PciIo, seg: u32, bus: u32, devfn: u32, reg: u32, len: u8) -> (i32, u32) {
    let _ = seg; // WARN_ON(seg) — recorded
    if bus > 255 || devfn > 255 || reg > 255 {
        return (-22, u32::MAX); // :103-106
    }
    let dev = devfn >> 3;
    let fn_ = devfn & 7;
    if dev & 0x10 != 0 {
        return (PCIBIOS_DEVICE_NOT_FOUND, 0); // :115-116
    }
    io_write(io, 0xCF8, 1, 0xF0 | (fn_ << 1)); // :119
    io_write(io, 0xCFA, 1, bus); // :120
    let v = io_read(io, conf2_address(dev, reg), len); // :122-131
    io_write(io, 0xCF8, 1, 0); // :133
    (0, v)
}

/// ≙ `pci_conf2_write()` (:139-176).
pub fn conf2_write(io: &PciIo, seg: u32, bus: u32, devfn: u32, reg: u32, len: u8, val: u32) -> i32 {
    let _ = seg; // WARN_ON(seg) — recorded
    if bus > 255 || devfn > 255 || reg > 255 {
        return -22; // :151-152
    }
    let dev = devfn >> 3;
    let fn_ = devfn & 7;
    if dev & 0x10 != 0 {
        return PCIBIOS_DEVICE_NOT_FOUND; // :155-156
    }
    io_write(io, 0xCF8, 1, 0xF0 | (fn_ << 1)); // :159
    io_write(io, 0xCFA, 1, bus); // :160
    io_write(io, conf2_address(dev, reg), len, val); // :162-171
    io_write(io, 0xCF8, 1, 0); // :173
    0
}

/// ≙ `pci_sanity_check()` (:197-224) — over the given ops flavour.
/// `DBG(KERN_WARNING ...)` (:221) is compile-time silent
/// (`DBG` in pci_x86.h:14-20 is the `if (0) printk` form — the
/// "if (0)" skeleton was line-checked in the header).
pub fn pci_sanity_check(t: &PciTable, io: &PciIo, conf2: bool, bios_year: i32) -> bool {
    if t.pci_probe & PCI_NO_CHECKS != 0 {
        return true; // :200-201
    }
    if bios_year >= 2001 {
        return true; // :204-205 "Assume Type 1 works for newer systems."
    }
    for devfn in 0..0x100u32 {
        let (rc, x) = if conf2 {
            conf2_read(io, 0, 0, devfn, PCI_CLASS_DEVICE as u32, 2)
        } else {
            conf1_read(io, 0, 0, devfn, PCI_CLASS_DEVICE as u32, 2)
        };
        if rc != 0 {
            continue; // :208-209
        }
        if x == PCI_CLASS_BRIDGE_HOST || x == PCI_CLASS_DISPLAY_VGA {
            return true; // :210-212
        }
        let (rc, x) = if conf2 {
            conf2_read(io, 0, 0, devfn, PCI_VENDOR_ID as u32, 2)
        } else {
            conf1_read(io, 0, 0, devfn, PCI_VENDOR_ID as u32, 2)
        };
        if rc != 0 {
            continue; // :214-215
        }
        if x == PCI_VENDOR_ID_INTEL || x == PCI_VENDOR_ID_COMPAQ {
            return true; // :216-218
        }
    }
    false // :222-223 (DBG silent)
}

/// ≙ `pci_check_type1()` (:226-241): the CF1B/CF8 port dance.
pub fn pci_check_type1(t: &PciTable, io: &PciIo, bios_year: i32) -> bool {
    io_write(io, 0xCFB, 1, 0x01); // :232
    let tmp = io_read(io, 0xCF8, 4); // :233
    io_write(io, 0xCF8, 4, 0x8000_0000); // :234
    let works = io_read(io, 0xCF8, 4) == 0x8000_0000 && pci_sanity_check(t, io, false, bios_year); // :235
    io_write(io, 0xCF8, 4, tmp); // :238
    works
}

/// ≙ `pci_check_type2()` (:243-259).
pub fn pci_check_type2(t: &PciTable, io: &PciIo, bios_year: i32) -> bool {
    io_write(io, 0xCFB, 1, 0); // :249
    io_write(io, 0xCF8, 1, 0); // :250
    io_write(io, 0xCFA, 1, 0); // :251
    io_read(io, 0xCF8, 1) == 0
        && io_read(io, 0xCFA, 1) == 0
        && pci_sanity_check(t, io, true, bios_year) // :252-255
}

/// ≙ `pci_direct_init()` (:264-281).
pub fn pci_direct_init(t: &mut PciTable, typ: i32) {
    if typ == 0 {
        return; // :266
    }
    t.push_print(PciPrint::DirectInitType(typ as u8)); // :267-268
    if typ == 1 {
        t.raw_pci_ops = RawOps::Conf1; // :270
        if t.raw_pci_ext_ops != RawOps::None {
            return; // :271-273 (ECAM already owns extended access)
        }
        if t.pci_probe & PCI_HAS_IO_ECS == 0 {
            return; // :274-276 — default pci_probe (common.c:24) lacks it: no second line
        }
        t.push_print(PciPrint::DirectInitExtType); // :277-278
        t.raw_pci_ext_ops = RawOps::Conf1; // :279
        return; // :280 `return` — the Conf2 assignment below is unreachable for type 1
    }
    t.raw_pci_ops = RawOps::Conf2; // :281
}

/// ≙ `pci_direct_probe()` (:283-313) — with the REAL
/// `request_region`/`release_region` on the LIVE ioport_resource.
pub fn pci_direct_probe(
    t: &mut PciTable,
    io: &PciIo,
    ioport_root: resource::Rid,
    tree: &mut resource::ResourceTree,
    bios_year: i32,
) -> i32 {
    if t.pci_probe & PCI_PROBE_CONF1 == 0 {
        return probe_type2(t, io, ioport_root, tree, bios_year); // :285-286 `goto type2`
    }
    if tree.__request_region(ioport_root, 0xCF8, 8, b"PCI conf1", 0) == resource::NIL {
        return probe_type2(t, io, ioport_root, tree, bios_year); // :287-288
    }
    if pci_check_type1(t, io, bios_year) {
        t.raw_pci_ops = RawOps::Conf1; // :291
        t.port_cf9_safe = true; // :292
        return 1; // :293
    }
    tree.__release_region(ioport_root, 0xCF8, 8); // :295
    probe_type2(t, io, ioport_root, tree, bios_year)
}

fn probe_type2(
    t: &mut PciTable,
    io: &PciIo,
    ioport_root: resource::Rid,
    tree: &mut resource::ResourceTree,
    bios_year: i32,
) -> i32 {
    if t.pci_probe & PCI_PROBE_CONF2 == 0 {
        return 0; // :298-299
    }
    if tree.__request_region(ioport_root, 0xCF8, 4, b"PCI conf2", 0) == resource::NIL {
        return 0; // :300-301
    }
    if tree.__request_region(ioport_root, 0xC000, 0x1000, b"PCI conf2", 0) == resource::NIL {
        tree.__release_region(ioport_root, 0xCF8, 4); // :303 `goto fail2`
        return 0; // :303-304
    }
    if pci_check_type2(t, io, bios_year) {
        t.raw_pci_ops = RawOps::Conf2; // :306-308
        t.port_cf9_safe = true; // :308
        return 2; // :309
    }
    tree.__release_region(ioport_root, 0xC000, 0x1000); // :311
    tree.__release_region(ioport_root, 0xCF8, 4); // :312 `fail2:`
    0
}
