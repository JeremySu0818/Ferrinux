fn mb47f_dbg_dump() {
    let ns: &aml::Namespace<'static> = unsafe { &*core::ptr::addr_of!(MB36F_NS) };
    let root = acpi_root();
    let fadt_addr = acpi_find_table(&root, b"FACP");
    if fadt_addr == 0 {
        record(|co| {
            co.bytes(b"FERRINUX-DEBUG47: NOFACP");
        });
        return;
    }
    let rev = unsafe { rd8(rd32(fadt_addr + 36) as usize + 8) };
    // (1) link devices in namespace order: PNP0C0F.
    let mut link_idx = 0u32;
    for e in ns.iter() {
        if e.kind != aml::Kind::Device {
            continue;
        }
        let path = e.path_str();
        let hid = mb38f_child(ns, path, "_HID");
        let is_link = match hid {
            Some(h) if h.kind == aml::Kind::Int => match h.int() {
                Some(v) => mb42f_eisa_id_str(v as u32) == *b"PNP0C0F",
                _ => false,
            },
            _ => false,
        };
        if !is_link {
            continue;
        }
        let uid = mb38f_child(ns, path, "_UID");
        record(|co| {
            co.bytes(b"FERRINUX-DEBUG47-LINK: idx=");
            co.dec_width(link_idx as u64, 0);
            co.byte(b' ');
            co.bytes(path.as_bytes());
            co.bytes(b" uid=");
            match uid {
                Some(u) if u.kind == aml::Kind::Int => match u.int() {
                    Some(v) => co.dec_width(v, 0),
                    None => co.bytes(b"?"),
                },
                _ => co.bytes(b"-"),
            }
            co.byte(b' ');
            match mb38f_child(ns, path, "_CRS") {
                Some(x) if x.kind == aml::Kind::Buf => {
                    match x.buf().and_then(|b| mb42f_walk_crs(b).ok()) {
                        Some(crs) => {
                            for d in &crs.v[..crs.n] {
                                match *d {
                                    Mb42fDesc::Io(s, e2) => {
                                        co.bytes(b" crs-io=");
                                        co.hex(s, 4);
                                        co.byte(b'-');
                                        co.hex(e2, 4);
                                    }
                                    Mb42fDesc::Irq(g, t, pol, sh) => {
                                        co.bytes(b" crs-irq=");
                                        co.dec_width(g, 0);
                                        co.bytes(b"/t");
                                        co.dec_width(t as u64, 0);
                                        co.bytes(b"/p");
                                        co.dec_width(pol as u64, 0);
                                        co.bytes(b"/s");
                                        co.dec_width(sh as u64, 0);
                                    }
                                    Mb42fDesc::Mem(s, e2) => {
                                        co.bytes(b" crs-mem=");
                                        co.hex(s, 8);
                                        co.byte(b'-');
                                        co.hex(e2, 8);
                                    }
                                    Mb42fDesc::Bus(s, e2) => {
                                        co.bytes(b" bus=");
                                        co.hex(s, 2);
                                        co.byte(b'-');
                                        co.hex(e2, 2);
                                    }
                                }
                            }
                        }
                        None => co.bytes(b" crs-walk-ERR"),
                    }
                }
                Some(x) if x.kind == aml::Kind::Method => {
                    co.bytes(b" crs=METHOD");
                }
                _ => co.bytes(b" crs=-"),
            }
            match mb38f_child(ns, path, "_PRS") {
                None => co.bytes(b" prs=-"),
                Some(x) if x.kind == aml::Kind::Buf => {
                    match x.buf().and_then(|b| mb42f_walk_crs(b).ok()) {
                        Some(crs) => {
                            for d in &crs.v[..crs.n] {
                                if let Mb42fDesc::Irq(g, _, _, _) = *d {
                                    co.bytes(b" prs-irq=");
                                    co.dec_width(g, 0);
                                }
                            }
                        }
                        None => co.bytes(b" prs-walk-ERR"),
                    }
                }
                Some(x) if x.kind == aml::Kind::Method => {
                    // dump the method body raw for offline decode.
                    co.bytes(b" prs=METHOD len=");
                    co.dec_width(x.raw.len() as u64, 0);
                    co.byte(b' ');
                    for k in 0..core::cmp::min(x.raw.len(), 48) {
                        const HEX: &[u8; 16] = b"0123456789abcdef";
                        co.byte(HEX[(x.raw[k] >> 4) as usize]);
                        co.byte(HEX[(x.raw[k] & 0xf) as usize]);
                    }
                }
                Some(_) => co.bytes(b" prs=OTHER"),
            }
            let has_srs = mb38f_child(ns, path, "_SRS").is_some();
            co.bytes(if has_srs { b" srs=y" } else { b" srs=n" });
        });
        link_idx += 1;
    }
    // (2) PCI0._PRT
    if let Some(prt) = mb38f_child(ns, "_SB_.PCI0", "_PRT") {
        if prt.kind == aml::Kind::Pkg {
            if let Some(pk) = prt.pkg() {
                record(|co| {
                    co.bytes(b"FERRINUX-DEBUG47-PRT: n=");
                    co.dec_width(pk.len() as u64, 0);
                });
                let mut k = 0usize;
                for el in pk.elements(rev) {
                    if let Ok(aml::Elem::Int(v)) = el {
                        record(|co| {
                            co.bytes(b"FERRINUX-DEBUG47-PRT: e");
                            co.dec_width(k as u64, 0);
                            co.byte(b'=');
                            co.hex(v, 8);
                        });
                    }
                    k += 1;
                }
            }
        } else {
            record(|co| {
                co.bytes(b"FERRINUX-DEBUG47-PRT: NOTPKG");
            });
        }
    } else {
        record(|co| {
            co.bytes(b"FERRINUX-DEBUG47-PRT: NONE");
        });
    }
    // (3) bus-0 device inventory + ahci regs.
    for devfn in 0u16..=255 {
        let ven = unsafe { cfg_l(0, devfn as u8, 0) };
        if ven == 0xffff_ffff || ven == 0 {
            continue;
        }
        let dev = ven >> 16;
        let cls = unsafe { cfg_l(0, devfn as u8, 8) } >> 8; // class23:8
        let pin = (unsafe { cfg_l(0, devfn as u8, 0x3c) } >> 8) & 0xff;
        let bar4 = unsafe { cfg_l(0, devfn as u8, 0x10 + 4 * 4) };
        let bar5 = unsafe { cfg_l(0, devfn as u8, 0x10 + 5 * 4) };
        record(|co| {
            co.bytes(b"FERRINUX-DEBUG47-PCI: ");
            co.hex(((devfn >> 3) as u64) << 8 | ((devfn & 7) as u64), 4);
            co.byte(b' ');
            co.hex(ven as u64 & 0xffff, 4);
            co.byte(b':');
            co.hex(dev as u64 & 0xffff, 4);
            co.byte(b' ');
            co.hex(cls as u64, 6);
            co.bytes(b" pin=");
            co.dec_width(pin as u64, 0);
            co.bytes(b" bar4=");
            co.hex(bar4 as u64, 8);
            co.bytes(b" bar5=");
            co.hex(bar5 as u64, 8);
        });
        if cls >> 8 == 0x0106 {
            let base = (bar5 as usize) & !0xf;
            // BAR5 sizing (probe with all-1s write, then restore).
            unsafe {
                cfg_l_w(0, devfn as u8, 0x10 + 5 * 4, 0xffff_ffff);
                let sz = cfg_l(0, devfn as u8, 0x10 + 5 * 4);
                cfg_l_w(0, devfn as u8, 0x10 + 5 * 4, bar5);
                let mask = !sz & 0xffff_fff0;
                let mut size = 0x10u64;
                let mut m = mask;
                while m & 1 == 0 {
                    size <<= 1;
                    m >>= 1;
                }
                record(|co| {
                    co.bytes(b"FERRINUX-DEBUG47-AHCI: base=");
                    co.hex(base as u64, 8);
                    co.bytes(b" size=");
                    co.dec_width(size, 0);
                    co.bytes(b" cap=");
                    co.hex(rd32(base) as u64, 8);
                    co.bytes(b" ver=");
                    co.hex(rd32(base + 0x10) as u64, 8);
                    co.bytes(b" cap2=");
                    co.hex(rd32(base + 0x24) as u64, 8);
                    co.bytes(b" impl=");
                    co.hex(rd32(base + 0x2c) as u64, 8);
                    co.bytes(b" p0cmd=");
                    co.hex(rd32(base + 0x100) as u64, 8);
                });
            }
        }
    }
}
