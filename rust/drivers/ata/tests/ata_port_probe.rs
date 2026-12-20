use drivers_ata::*;

/// A register-file ProbeIo with port registers at BAR5+0x100
/// (port 0) and the FIS receive buffer modeled by the scratch
/// array (the payload's DMA buffers are identity-mapped).
struct FakePortIo {
    regs: [u32; 1024], // offset/4 indexed
    scratch: *mut [u32; 512],
}

impl FakePortIo {
    fn new() -> Self {
        FakePortIo {
            regs: [0; 1024],
            scratch: std::ptr::null_mut(),
        }
    }
    fn set_reg(&mut self, off: u32, val: u32) {
        self.regs[(off / 4) as usize] = val;
    }
    fn get_reg(&self, off: u32) -> u32 {
        self.regs.get((off / 4) as usize).copied().unwrap_or(0)
    }
}

impl ProbeIo for FakePortIo {
    fn cfg_read(&mut self, _reg: u32, _len: u8) -> (i32, u32) {
        (0, 0)
    }
    fn cfg_write(&mut self, _reg: u32, _len: u8, _val: u32) -> i32 {
        0
    }
    fn mmio_read(&self, off: u32) -> u32 {
        self.get_reg(off)
    }
    fn mmio_write(&mut self, off: u32, val: u32) {
        // PxCI (port 0: 0x100 + 0x38) self-clears when the
        // HBA retires the command — simulate instant
        // completion.
        if off == 0x138 {
            self.set_reg(off, 0);
            return;
        }
        self.set_reg(off, val);
    }
}

#[test]
fn link_status_lines() {
    // Down: SStatus 0, SControl 0x300.
    let line = sata_print_link_status_line(1, 0x0, 0x300);
    assert_eq!(
        line.as_slice(),
        b"ata2: SATA link down (SStatus 0 SControl 300)"
    );
    // Up: SStatus 0x113 (DET 3, SPD 1, IPM 1), SControl 0x300.
    let line = sata_print_link_status_line(2, 0x113, 0x300);
    assert_eq!(
        line.as_slice(),
        b"ata3: SATA link up 1.5 Gbps (SStatus 113 SControl 300)"
    );
    assert!(ata_sstatus_online(0x113));
    assert!(!ata_sstatus_online(0x0));
    assert!(!ata_sstatus_online(0x310)); // IPM 3 (slumber) -> not online
}

#[test]
fn parse_identify_golden() {
    let mut data = [0u8; 512];
    let mut word = |i: usize, v: u16| {
        data[2 * i] = (v & 0xff) as u8;
        data[2 * i + 1] = (v >> 8) as u8;
    };
    word(0, 0x0080); // ATAPI class
                     // Model "QEMU DVD-ROM" (byte-swapped pairs, space-padded
                     // to the full 40-byte field like real IDENTIFY data).
    let mut model_full = [b' '; 40];
    model_full[..12].copy_from_slice(b"QEMU DVD-ROM");
    for (k, pair) in model_full.chunks(2).enumerate() {
        word(27 + k, ((pair[0] as u16) << 8) | (pair[1] as u16));
    }
    // Firmware rev "2.5+" (space-padded to 8 bytes).
    word(23, ((b'2' as u16) << 8) | b'.' as u16);
    word(24, ((b'5' as u16) << 8) | b'+' as u16);
    word(25, ((b' ' as u16) << 8) | b' ' as u16);
    word(26, ((b' ' as u16) << 8) | b' ' as u16);
    word(53, 0b110); // word 64 (PIO) + word 88 (UDMA) valid
    word(64, 0); // PIO modes 0 -> pio_mask 7
    word(88, 1 << 5); // UDMA/100 support
    let id = parse_identify(&data);
    assert!(id.is_atapi);
    assert_eq!(&id.model[..id.model_len], b"QEMU DVD-ROM");
    assert_eq!(&id.fw_rev[..id.fw_len], b"2.5+");
    assert_eq!(ata_xfer_mode_string(id.xfer_mask), "UDMA/100");
    assert_eq!(ata_xfer_mode_string(id.configured_mask), "UDMA/100");
    assert!(id.knobble); // word 93/80 zero -> non-SATA
    let lines = ata_dev_info_lines(2, &id);
    assert_eq!(
        lines[0].as_slice(),
        b"ata3.00: ATAPI: QEMU DVD-ROM, 2.5+, max UDMA/100"
    );
    assert_eq!(lines[1].as_slice(), b"ata3.00: applying bridge limits");
    assert_eq!(lines[2].as_slice(), b"ata3.00: configured for UDMA/100");
}

#[test]
fn identify_programs_prdt() {
    let mut io = FakePortIo::new();
    let mut scratch = [0u32; 512];
    // FakePortIo PxCI reads 0: immediate completion; the
    // data buffer stays zeroed but the programming is
    // observable in the header/FIS/PRDT.
    assert_eq!(
        ata_identify_device(&mut io, 0, 0, 0x100000, &mut scratch, 10),
        Ok([0u8; 512])
    );
    assert_eq!(scratch[0], 5 | (1 << 16));
    assert_eq!(scratch[2], 0x100000 + 1280);
    assert_eq!(scratch[320], 0x00a18027); // FIS type + cmd bit + byte2 0xA1
    assert_eq!(scratch[321], 0xa0000000); // device byte 0xA0
                                          // PRDT entry 0 at command-table offset 0x80:
                                          // addr, addr_hi, reserved, flags_size (byte count - 1).
    assert_eq!(scratch[352], 0x100000 + 1536);
    assert_eq!(scratch[354], 0);
    assert_eq!(scratch[355], 511);
}

#[test]
fn inquiry_scsi_add_lun_golden() {
    let mut data = [0u8; 96];
    data[0] = 0x05; // type 5 (CD/DVD), PQ 0
    data[1] = 0x80; // removable
    data[2] = 0x05; // ANSI 5
    data[3] = 0x00; // no CCS
    data[8..16].copy_from_slice(b"QEMU    ");
    data[16..32].copy_from_slice(b"QEMU DVD-ROM    ");
    data[32..36].copy_from_slice(b"2.5+");
    let inq = parse_inquiry(&data).unwrap();
    assert_eq!(inq.dev_type, 5);
    assert_eq!(inq.pq, 0);
    assert_eq!(inq.ansi, 5);
    assert!(!inq.ccs);
    let line = scsi_add_lun_line(2, 0, 0, 0, &inq);
    assert_eq!(
        line.as_slice(),
        b"scsi 2:0:0:0: CD-ROM            QEMU     QEMU DVD-ROM     2.5+ PQ: 0 ANSI: 5"
    );
    assert_eq!(scsi_device_type(5), b"CD-ROM           ");
    assert!(parse_inquiry(&data[..20]).is_err());
}

#[test]
fn mode_sense_sr_golden() {
    // MODE SENSE (10) response (QEMU cmd_mode_sense page 0x2a):
    // be16 length 28 (30-byte reply), header 8, block
    // descriptor length 0, page at n=8: n+2 cd/rw (0x3b),
    // n+4 xa/form2 (0x71), n+6 loadmech tray (0x21 >> 5 = 1),
    // n+8 read speed be16 704, n+14 write speed be16 704.
    let mut data = [0u8; 128];
    data[0] = 0;
    data[1] = 28;
    data[6] = 0;
    data[7] = 0;
    data[8 + 2] = 0x3b;
    data[8 + 4] = 0x71;
    data[8 + 6] = 0x21;
    data[8 + 8] = 0x02;
    data[8 + 9] = 0xc0; // 704 = 4 * 176
    data[8 + 14] = 0x02;
    data[8 + 15] = 0xc0;
    let line = sr_drive_status_line(2, 0, 0, 0, &data).unwrap();
    assert_eq!(
        line.as_slice(),
        b"sr 2:0:0:0: [sr0] scsi3-mmc drive: 4x/4x cd/rw xa/form2 tray"
    );
    assert_eq!(
        cdrom_banner_line().as_slice(),
        b"cdrom: Uniform CD-ROM driver Revision: 3.20"
    );
    assert_eq!(
        sg_attached_line(2, 0, 0, 0, 0, 5).as_slice(),
        b"sr 2:0:0:0: Attached scsi generic sg0 type 5"
    );
}

#[test]
fn atapi_programs_cdb_at_0x40() {
    let mut io = FakePortIo::new();
    let mut scratch = [0u32; 512];
    let mut cdb = [0u8; 12];
    cdb[0] = 0x12; // INQUIRY
    cdb[4] = 96; // allocation length
    assert_eq!(
        ata_atapi_command(&mut io, 0, 0, 0x100000, &mut scratch, &cdb, 96, 10),
        Ok([0u8; 256])
    );
    // Header: cfl 5 | n_elem 1<<16 | ATAPI | PREFETCH.
    assert_eq!(scratch[0], 5 | (1 << 16) | (1 << 5) | (1 << 7));
    assert_eq!(scratch[320], 0x01a08027); // PACKET + ATAPI_PKT_DMA feature bit
    assert_eq!(scratch[321], 0xa0006000); // device 0xA0, BCL 96
                                          // CDB at command-table offset 0x40 -> word index (1280+64)/4 = 336.
    assert_eq!(scratch[336], 0x12);
    assert_eq!(scratch[337], 96); // cdb[4] is byte 0 of word 337
    assert_eq!(scratch[352], 0x100000 + 1536); // PRDT addr
    assert_eq!(scratch[355], 95); // 96-byte PRDT (allocation length - 1)
}

#[test]
fn hardreset_polls_to_online() {
    let mut io = FakePortIo::new();
    let base = port_base(0, 0);
    io.set_reg(base as u32 + PORT_SCTL, PORT_SCTL_DET_COMRESET);
    // Simulate the device coming online on the second poll.
    io.set_reg(base as u32 + PORT_SSTS, 0x113);
    assert_eq!(ahci_hardreset(&mut io, 0, 0, 10), Ok(()));
    // SControl restored: DET=0, IPM=active -> 0x300.
    assert_eq!(io.get_reg(base as u32 + PORT_SCTL), 0x300);
}

#[test]
fn port_start_programs_registers() {
    let mut io = FakePortIo::new();
    let mut scratch = [0u32; 512];
    io.scratch = &mut scratch;
    let cap = HOST_CAP_64 | HOST_CAP_NCQ | HOST_CAP_ONLY | (31 << 8) | (1 << 20) | 5;
    assert_eq!(
        ahci_port_start(&mut io, 0, 0, cap, 0x100000, &mut scratch, 10),
        Ok(())
    );
    let base = port_base(0, 0) as u32;
    assert_eq!(io.get_reg(base + PORT_LST_ADDR), 0x100000);
    assert_eq!(io.get_reg(base + PORT_FIS_ADDR), 0x100000 + 1024);
    assert!(io.get_reg(base + PORT_CMD) & PORT_CMD_FRE != 0);
    assert!(io.get_reg(base + PORT_CMD) & PORT_CMD_ST != 0);
    assert!(io.get_reg(base + PORT_CMD) & PORT_CMD_ICC_ACTIVE != 0);
}
