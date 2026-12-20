use drivers_ata::*;

/// A register-file ProbeIo mimicking the QEMU AHCI HBA state the
/// golden banner decodes: version 0001.0000, cap => 32 slots,
/// 1.5 Gbps, 64bit+ncq+only flags, 6 ports (mask 0x3f), class
/// SATA, IRQ line 24.
struct FakeIo {
    regs: [u32; 256],
    cfg_cmd: u32,
    cfg_class: u16,
    cfg_irq: u32,
    reset_clears: bool,
    reset_done: bool,
}

impl FakeIo {
    fn ahci() -> Self {
        let mut regs = [0u32; 256];
        regs[HOST_VERSION as usize / 4] = 0x0001_0000;
        regs[HOST_CAP as usize / 4] =
            (1 << 20) | (31 << 8) | HOST_CAP_ONLY | HOST_CAP_NCQ | HOST_CAP_64 | 5;
        regs[HOST_CAP2 as usize / 4] = 0;
        regs[HOST_PORTS_IMPL as usize / 4] = 0x3f;
        FakeIo {
            regs,
            cfg_cmd: 0,
            cfg_class: PCI_CLASS_STORAGE_SATA,
            cfg_irq: 24,
            reset_clears: true,
            reset_done: false,
        }
    }
}

impl ProbeIo for FakeIo {
    fn cfg_read(&mut self, reg: u32, len: u8) -> (i32, u32) {
        match reg {
            PCI_COMMAND if len == 2 => (0, self.cfg_cmd),
            PCI_CLASS if len == 2 => (0, self.cfg_class as u32),
            PCI_INTERRUPT_LINE if len == 1 => (0, self.cfg_irq),
            _ => (0, 0),
        }
    }
    fn cfg_write(&mut self, reg: u32, len: u8, val: u32) -> i32 {
        if reg == PCI_COMMAND && len == 2 {
            self.cfg_cmd = val;
        }
        0
    }
    fn mmio_read(&self, off: u32) -> u32 {
        self.regs.get((off / 4) as usize).copied().unwrap_or(0)
    }
    fn mmio_write(&mut self, off: u32, val: u32) {
        if let Some(slot) = self.regs.get_mut((off / 4) as usize) {
            *slot = val;
        }
        if off == HOST_CTL && self.reset_clears && !self.reset_done && val & HOST_RESET != 0 {
            // The HBA acknowledges the reset on the next read (the
            // bit clears once; HCTRL_IE shares bit 0, so later
            // HCTRL writes must not be cleared).
            if let Some(slot) = self.regs.get_mut((off / 4) as usize) {
                *slot &= !HOST_RESET;
            }
            self.reset_done = true;
        }
    }
}

#[test]
fn ahci_probe_golden_cluster() {
    let mut io = FakeIo::ahci();
    let mut scsi = ScsiHostRegistry::new();
    let out = ahci_probe(
        &mut io,
        0xfebd_5000,
        0x1000,
        IORESOURCE_MEM,
        24,
        &mut scsi,
        100,
    )
    .expect("probe ok");
    assert_eq!(out.hba.n_ports, 6);
    assert_eq!(out.n_hosts, 6);
    assert_eq!(out.irq, 24);
    let owned: Vec<ProbeLine> = (0..out.n_lines).map(|i| out.line(i).unwrap()).collect();
    let lines: Vec<&[u8]> = owned.iter().map(|l| l.as_slice()).collect();
    assert_eq!(
        lines[0],
        b"AHCI vers 0001.0000, 32 command slots, 1.5 Gbps, SATA mode\n"
    );
    assert_eq!(lines[1], b"6/6 ports implemented (port mask 0x3f)\n");
    assert_eq!(lines[2], b"flags: 64bit ncq only \n");
    for i in 0..6 {
        let want = format!("scsi host{i}: ahci\n");
        assert_eq!(lines[3 + i], want.as_bytes());
    }
    for i in 0..6u32 {
        let port_off = 0xfebd_5000 + 0x100 + (i as u64) * 0x80;
        let want = format!(
            "ata{}: SATA max UDMA/133 abar m4096@0xfebd5000 port 0x{port_off:x} irq 24 lpm-pol 1\n",
            i + 1
        );
        assert_eq!(lines[9 + i as usize], want.as_bytes());
    }
    // pci_enable_device wrote PCI_COMMAND IO|MEM.
    assert_eq!(io.cfg_cmd, PCI_COMMAND_IO | PCI_COMMAND_MEMORY);
    // HOST_IRQ_EN set by ahci_init_controller.
    assert!(io.mmio_read(HOST_CTL) & HOST_IRQ_EN != 0);
}

#[test]
fn ahci_reset_timeout() {
    let mut io = FakeIo::ahci();
    io.reset_clears = false;
    io.mmio_write(HOST_CTL, HOST_RESET);
    assert_eq!(ahci_reset_controller(&mut io, 4), Err(ETIMEDOUT));
}

#[test]
fn banner_cap2_flags_and_speed() {
    let hba = AhciHba {
        version: 0x0101_0000,
        cap: (3 << 20) | (7 << 8) | HOST_CAP_64 | HOST_CAP_NCQ | 4,
        cap2: HOST_CAP2_APST | HOST_CAP2_DESO,
        port_map: 0x0f,
        n_ports: 8,
    };
    let lines = ahci_banner_lines(&hba, "RAID");
    assert_eq!(
        lines[0].as_slice(),
        b"AHCI vers 0101.0000, 8 command slots, 6 Gbps, RAID mode\n"
    );
    assert_eq!(
        lines[1].as_slice(),
        b"4/5 ports implemented (port mask 0xf)\n"
    );
    assert_eq!(lines[2].as_slice(), b"flags: 64bit ncq deso apst \n");
}

#[test]
fn ata_mode_string_ladder() {
    assert_eq!(ata_mode_string(1 << 4, 0, 1 << 12), "UDMA/133");
    assert_eq!(ata_mode_string(1 << 4, 0, 1 << 10), "UDMA/66");
    assert_eq!(ata_mode_string(1 << 4, 1 << 1, 0), "MWDMA/33");
    assert_eq!(ata_mode_string(1 << 4, 0, 0), "PIO/4");
}

#[test]
fn small_bar_is_einval() {
    let mut io = FakeIo::ahci();
    let mut scsi = ScsiHostRegistry::new();
    assert_eq!(
        ahci_probe(
            &mut io,
            0xfebd_5000,
            0x800,
            IORESOURCE_MEM,
            24,
            &mut scsi,
            100
        )
        .unwrap_err(),
        EINVAL
    );
}
