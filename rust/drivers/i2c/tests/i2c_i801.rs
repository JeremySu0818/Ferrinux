use drivers_i2c::*;

/// A register-file ProbeIo mimicking the QEMU ICH9 SMBus host:
/// SMBHSTCNT writes complete the transaction on the next poll.
struct FakeIo {
    cmd: u32,
    regs: [u8; 8],
    done_after: u32,
    polls: u32,
    data: u8,
}

impl FakeIo {
    fn new(data: u8) -> Self {
        FakeIo {
            cmd: 0,
            regs: [0; 8],
            done_after: 1,
            polls: 0,
            data,
        }
    }
}

impl ProbeIo for FakeIo {
    fn cfg_read(&mut self, reg: u32, len: u8) -> (i32, u32) {
        if reg == PCI_COMMAND && len == 2 {
            (0, self.cmd)
        } else {
            (0, 0)
        }
    }
    fn cfg_write(&mut self, reg: u32, len: u8, val: u32) -> i32 {
        if reg == PCI_COMMAND && len == 2 {
            self.cmd = val;
        }
        0
    }
    fn smb_read(&self, off: u32) -> u8 {
        if off == SMBHSTSTS {
            // Completion model: INTR set, BUSY clear (the
            // i801_wait_intr success condition).
            if self.polls >= 1 {
                SMBHSTSTS_INTR
            } else {
                SMBHSTSTS_HOST_BUSY
            }
        } else if off == SMBHSTDAT0 {
            self.data
        } else {
            self.regs.get(off as usize).copied().unwrap_or(0)
        }
    }
    fn smb_write(&mut self, off: u32, val: u8) {
        if off == SMBHSTCNT && val & SMBHSTCNT_START != 0 {
            self.polls += 1;
        }
        if let Some(slot) = self.regs.get_mut(off as usize) {
            *slot = val;
        }
    }
}

#[test]
fn i801_probe_irq_and_polling() {
    let mut io = FakeIo::new(0);
    assert_eq!(
        i801_probe(&mut io, PCI_VENDOR_ID_INTEL, ICH9_DEVICE, 0x2900, 17),
        Ok("SMBus using PCI interrupt")
    );
    assert_eq!(
        i801_probe(&mut io, PCI_VENDOR_ID_INTEL, ICH9_DEVICE, 0x2900, 0),
        Ok("SMBus using polling")
    );
    assert_eq!(
        i801_probe(&mut io, PCI_VENDOR_ID_INTEL, 0x9999, 0x2900, 17),
        Err(ENODEV)
    );
    assert_eq!(
        i801_probe(&mut io, PCI_VENDOR_ID_INTEL, ICH9_DEVICE, 0, 17),
        Err(ENODEV)
    );
}

#[test]
fn smbus_byte_read_returns_data() {
    let mut io = FakeIo::new(0x07);
    assert_eq!(i801_read_byte(&mut io, 0x50, 10), Ok(0x07));
    assert_eq!(io.regs[SMBHSTADD as usize], (0x50 << 1) | 1);
}

#[test]
fn spd_mem_type_switch() {
    assert_eq!(spd_mem_type_line(0x18), None); // DDR3
    assert_eq!(spd_mem_type_line(0x1a), None); // DDR4
    assert_eq!(spd_mem_type_line(0x22), None); // DDR5
    assert_eq!(spd_mem_type_line(0x07), Some("not-supported"));
    assert_eq!(spd_mem_type_line(0xff), Some("not-supported"));
}
