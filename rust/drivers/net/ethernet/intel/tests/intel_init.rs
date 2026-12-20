use drivers_net_intel::*;

/// A register-file ProbeIo mimicking the QEMU 82575 (00:02.0):
/// PCIe cap at 0x70, Link Status width x1 (2.5GT/s), RAR0 MAC
/// 52:54:00:12:34:56.
struct FakeIo {
    caps: [u8; 256],
    regs: [u32; 8192],
}

impl FakeIo {
    fn e1000e() -> Self {
        let mut caps = [0u8; 256];
        // Capabilities list head at 0x34 -> 0x70 (PCIe cap).
        caps[0x34] = 0x70;
        caps[0x70] = PCI_CAP_ID_EXP; // cap ID
        caps[0x71] = 0x00; // next = none
        caps[0x72] = 0x00; // cap version 1
        caps[0x73] = 0x00; // device/port type endpoint
                           // Link Status (cap + 0x12): negotiated width 1 (bits 7:0).
        caps[0x70 + 0x12] = 0x01;
        caps[0x70 + 0x13] = 0x00;
        let mut regs = [0u32; 8192];
        regs[E1000_RAL as usize / 4] = 0x12005452;
        regs[E1000_RAH as usize / 4] = 0x00005634;
        FakeIo { caps, regs }
    }
}

impl ProbeIo for FakeIo {
    fn cfg_read(&mut self, reg: u32, len: u8) -> (i32, u32) {
        match len {
            1 => (0, self.caps.get(reg as usize).copied().unwrap_or(0) as u32),
            2 => {
                let lo = self.caps.get(reg as usize).copied().unwrap_or(0) as u32;
                let hi = self.caps.get(reg as usize + 1).copied().unwrap_or(0) as u32;
                (0, lo | (hi << 8))
            }
            4 => {
                let mut v = 0u32;
                for i in 0..4 {
                    v |= (self.caps.get(reg as usize + i).copied().unwrap_or(0) as u32) << (i * 8);
                }
                (0, v)
            }
            _ => (0, 0),
        }
    }
    fn cfg_write(&mut self, _reg: u32, _len: u8, _val: u32) -> i32 {
        0
    }
    fn mmio_read(&self, off: u32) -> u32 {
        self.regs.get((off / 4) as usize).copied().unwrap_or(0)
    }
    fn mmio_write(&mut self, off: u32, val: u32) {
        if off == E1000_CTRL && val & E1000_CTRL_RST != 0 {
            // QEMU self-clears RST on the next read.
            if let Some(slot) = self.regs.get_mut((off / 4) as usize) {
                *slot &= !E1000_CTRL_RST;
            }
        }
    }
}

#[test]
fn banners_register_all_three() {
    let mut reg = PciDriverRegistry::new();
    let e100 = e100_init_module(&mut reg).unwrap();
    assert_eq!(e100[0].as_slice(), b"Intel(R) PRO/100 Network Driver");
    assert_eq!(
        e100[1].as_slice(),
        b"Copyright(c) 1999-2006 Intel Corporation"
    );
    let e1000 = e1000_init_module(&mut reg).unwrap();
    assert_eq!(e1000[0].as_slice(), b"Intel(R) PRO/1000 Network Driver");
    assert_eq!(
        e1000[1].as_slice(),
        b"Copyright (c) 1999-2006 Intel Corporation."
    );
    let e1000e = e1000e_init_module(&mut reg).unwrap();
    assert_eq!(e1000e[0].as_slice(), b"Intel(R) PRO/1000 Network Driver");
    assert_eq!(
        e1000e[1].as_slice(),
        b"Copyright(c) 1999 - 2015 Intel Corporation."
    );
    assert_eq!(reg.count, 3);
    // e100/e1000 match no fixture device; e1000e matches 0x10d3.
    let d = reg
        .drivers
        .iter()
        .flatten()
        .find(|d| d.name == "e100")
        .unwrap();
    assert!(!PciDriverRegistry::matches(d, PCI_VENDOR_ID_INTEL, 0x10d3));
    let d = reg
        .drivers
        .iter()
        .flatten()
        .find(|d| d.name == "e1000e")
        .unwrap();
    assert!(PciDriverRegistry::matches(d, PCI_VENDOR_ID_INTEL, 0x10d3));
    assert!(!PciDriverRegistry::matches(d, PCI_VENDOR_ID_INTEL, 0x2449));
}

#[test]
fn e1000e_probe_golden_cluster() {
    let mut io = FakeIo::e1000e();
    let lines = e1000e_probe_lines(&mut io, PCI_VENDOR_ID_INTEL, 0x10d3, "0000:00:02.0").unwrap();
    assert_eq!(
        lines[0].as_slice(),
        b"e1000e 0000:00:02.0: Interrupt Throttling Rate (ints/sec) set to dynamic conservative mode"
    );
    assert_eq!(
        lines[1].as_slice(),
        b"e1000e 0000:00:02.0 0000:00:02.0 (uninitialized): registered PHC clock"
    );
    assert_eq!(
        lines[2].as_slice(),
        b"e1000e 0000:00:02.0 eth0: (PCI Express:2.5GT/s:Width x1) 52:54:00:12:34:56"
    );
    assert_eq!(
        lines[3].as_slice(),
        b"e1000e 0000:00:02.0 eth0: Intel(R) PRO/1000 Network Connection"
    );
    assert_eq!(
        lines[4].as_slice(),
        b"e1000e 0000:00:02.0 eth0: MAC: 3, PHY: 8, PBA No: 000000-000"
    );
}

#[test]
fn e1000e_probe_rejects_non_hwts() {
    let mut io = FakeIo::e1000e();
    assert_eq!(
        e1000e_probe_lines(&mut io, PCI_VENDOR_ID_INTEL, 0x2449, "0000:00:02.0"),
        Err(ENODEV)
    );
    assert_eq!(
        e1000e_probe_lines(&mut io, 0x1234, 0x10d3, "0000:00:02.0"),
        Err(ENODEV)
    );
}
