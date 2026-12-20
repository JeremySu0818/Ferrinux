//! I2C/SMBus registration subset — the `i801_probe` leg
//! (drivers/i2c/busses/i2c-i801.c, pinned v7.3.9) and the SPD
//! EEPROM probe (`eeprom_probe` in drivers/i2c/i2c-smbus.c:378-460).
//!
//! Scope: the boot-visible probe surface. `i801_probe` enables
//! the device, checks the SMBus BAR, determines FEATURE_IRQ
//! (id-table driver_data + `dev->irq != IRQ_NOTCONNECTED`), and
//! prints `SMBus using PCI interrupt` / `polling`. The SPD probe
//! reads the memory-type byte at I2C addresses 0x50/0x51 via the
//! SMBus byte-read transaction (SMBHSTADD/SMBHSTCNT/SMBHSTDAT0)
//! and prints `Memory type 0x%02x not supported yet, not
//! instantiating SPD` for unknown types (the fixture's QEMU
//! SMBus returns 0x07). The adapter's full transaction engine
//! (block/I2C modes, PEC, host notify) is out of scope.

#![no_std]

/// `-ENODEV` (errno.h).
pub const ENODEV: i32 = -19;
/// `-EINVAL` (errno.h).
pub const EINVAL: i32 = -22;
/// `-ETIMEDOUT` (errno.h).
pub const ETIMEDOUT: i32 = -110;
/// `-EIO` (errno.h).
pub const EIO: i32 = -5;

/// `SMBBAR` (i2c-i801.c:151): the SMBus IO BAR index.
pub const SMBBAR: usize = 4;
/// `SMBBAR_MMIO` (i2c-i801.c:150): the MMIO BAR index.
pub const SMBBAR_MMIO: usize = 0;
/// `PCI_VENDOR_ID_INTEL` (include/linux/pci_ids.h).
pub const PCI_VENDOR_ID_INTEL: u16 = 0x8086;
/// `PCI_COMMAND` register.
pub const PCI_COMMAND: u32 = 0x04;
/// `PCI_COMMAND_IO` (bit 0).
pub const PCI_COMMAND_IO: u32 = 1 << 0;
/// `PCI_COMMAND_MEMORY` (bit 1).
pub const PCI_COMMAND_MEMORY: u32 = 1 << 1;
/// `PCI_INTERRUPT_PIN` register.
pub const PCI_INTERRUPT_PIN: u32 = 0x3d;
/// `PCI_INTERRUPT_LINE` register.
pub const PCI_INTERRUPT_LINE: u32 = 0x3c;
/// `FEATURE_IRQ` (i2c-i801.c:323).
pub const FEATURE_IRQ: u32 = 1 << 4;
/// `FEATURES_ICH5` (i2c-i801.c:999): PEC | BLOCK_BUFFER |
/// BLOCK_PROC | I2C_BLOCK_READ | IRQ.
pub const FEATURES_ICH5: u32 = 0x01 | 0x02 | 0x04 | 0x08 | FEATURE_IRQ;
/// The ICH9 SMBus device ID (0x2930).
pub const ICH9_DEVICE: u16 = 0x2930;

/// SMBus host register offsets (i2c-i801.c:135-138).
pub const SMBHSTSTS: u32 = 0;
pub const SMBHSTCNT: u32 = 2;
pub const SMBHSTADD: u32 = 4;
pub const SMBHSTDAT0: u32 = 5;
/// `SMBHSTCNT_INTREN` (bit 0).
pub const SMBHSTCNT_INTREN: u8 = 1 << 0;
/// `SMBHSTCNT_START` (bit 6).
pub const SMBHSTCNT_START: u8 = 1 << 6;
/// `I801_BYTE` (i2c-i801.c:178): READ bit.
pub const I801_BYTE: u8 = 0x04;
/// `SMBHSTSTS_DONE` (bit 7).
pub const SMBHSTSTS_DONE: u8 = 1 << 7;
/// `SMBHSTSTS_HOST_BUSY` (bit 0).
pub const SMBHSTSTS_HOST_BUSY: u8 = 1 << 0;
/// `SMBHSTSTS_INTR` (bit 1).
pub const SMBHSTSTS_INTR: u8 = 1 << 1;
/// `STATUS_ERROR_FLAGS` (i2c-i801.c:210).
pub const STATUS_ERROR_FLAGS: u8 = (1 << 4) | (1 << 3) | (1 << 2);

/// One `struct pci_device_id` entry (vendor + device + the
/// driver_data feature mask).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciDeviceId {
    pub vendor: u16,
    pub device: u16,
    pub driver_data: u32,
}

/// The i801 id table (i2c-i801.c:999+): the fixture's ICH9
/// entry (FEATURES_ICH5).
pub const I801_ID_TABLE: &[PciDeviceId] = &[PciDeviceId {
    vendor: PCI_VENDOR_ID_INTEL,
    device: ICH9_DEVICE,
    driver_data: FEATURES_ICH5,
}];

/// `SMBHSTCFG` (i2c-i801.c:152): the host configuration register
/// (PCI config offset).
pub const SMBHSTCFG: u32 = 0x40;
/// `SMBHSTCFG_HST_EN` (i2c-i801.c:160): host enable.
pub const SMBHSTCFG_HST_EN: u32 = 1 << 0;

/// The i801 probe's IO surface (config space + SMBus MMIO/IO).
pub trait ProbeIo {
    /// `pci_read_config_*` (dword, byte, word).
    fn cfg_read(&mut self, reg: u32, len: u8) -> (i32, u32);
    /// `pci_write_config_*`.
    fn cfg_write(&mut self, reg: u32, len: u8, val: u32) -> i32;
    /// `ioread8`/`inb` at the SMBus base (BAR4 IO or BAR5 MMIO).
    fn smb_read(&self, off: u32) -> u8;
    /// `iowrite8`/`outb` at the SMBus base.
    fn smb_write(&mut self, off: u32, val: u8);
}

/// `i801_set_hstadd` (i2c-i801.c:757): write the slave address
/// with the read/write bit.
pub fn i801_set_hstadd(io: &mut dyn ProbeIo, addr: u8, read_write: u8) {
    io.smb_write(SMBHSTADD, (addr << 1) | (read_write & 0x01));
}

/// SMBus byte read (i801_simple_transaction, I2C_SMBUS_BYTE):
/// set the address, start the transaction (SMBHSTCNT =
/// I801_BYTE | INTREN | START), then wait like `i801_wait_intr`
/// (i2c-i801.c: the interrupt path completes when HOST_BUSY is
/// clear and the INTR/error status is set), then read
/// SMBHSTDAT0.
pub fn i801_read_byte(io: &mut dyn ProbeIo, addr: u8, max_polls: u32) -> Result<u8, i32> {
    i801_set_hstadd(io, addr, 1); // I2C_SMBUS_READ
    io.smb_write(SMBHSTCNT, I801_BYTE | SMBHSTCNT_INTREN | SMBHSTCNT_START);
    for _ in 0..max_polls {
        // The host needs bus time; spin briefly between polls.
        for _ in 0..1000 {
            core::hint::spin_loop();
        }
        let status = io.smb_read(SMBHSTSTS);
        let busy = status & SMBHSTSTS_HOST_BUSY != 0;
        let masked = status & (STATUS_ERROR_FLAGS | SMBHSTSTS_INTR);
        if !busy && masked != 0 {
            return if masked & STATUS_ERROR_FLAGS != 0 {
                Err(EIO)
            } else {
                Ok(io.smb_read(SMBHSTDAT0))
            };
        }
    }
    Err(ETIMEDOUT)
}

/// The SPD memory-type switch (i2c-smbus.c:425-447): the known
/// types instantiate a driver; anything else prints the
/// "not supported yet" line. Returns the print line or None.
pub fn spd_mem_type_line(mem_type: u8) -> Option<&'static str> {
    match mem_type {
        0x12 | 0x13 | 0x18 | 0x1b | 0x1c | 0x1d => None, // DDR..LPDDR3 -> "spd"
        0x1a | 0x1e => None,                             // DDR4/LPDDR4 -> "ee1004"
        0x22 | 0x23 => None,                             // DDR5/LPDDR5 -> "spd5118"
        _ => Some("not-supported"),
    }
}

/// `i801_probe` at the registration level: enable the device,
/// require the SMBBAR resource, determine FEATURE_IRQ (id-table
/// mask AND `dev->irq != IRQ_NOTCONNECTED` (0)), and render the
/// `SMBus using %s` line.
pub fn i801_probe(
    io: &mut dyn ProbeIo,
    vendor: u16,
    device: u16,
    bar4_start: u64,
    irq: u32,
) -> Result<&'static str, i32> {
    let entry = I801_ID_TABLE
        .iter()
        .find(|id| id.vendor == vendor && id.device == device)
        .ok_or(ENODEV)?;
    let (rc, cmd) = io.cfg_read(PCI_COMMAND, 2);
    if rc != 0 {
        return Err(EIO);
    }
    if io.cfg_write(PCI_COMMAND, 2, cmd | PCI_COMMAND_IO | PCI_COMMAND_MEMORY) != 0 {
        return Err(EIO);
    }
    if bar4_start == 0 {
        return Err(ENODEV);
    }
    // Enable the SMBus host (i801_probe :1527-1528).
    let (rc, hstcfg) = io.cfg_read(SMBHSTCFG, 1);
    if rc != 0 {
        return Err(EIO);
    }
    if io.cfg_write(SMBHSTCFG, 1, hstcfg | SMBHSTCFG_HST_EN) != 0 {
        return Err(EIO);
    }
    let mut features = entry.driver_data;
    if irq == 0 {
        features &= !FEATURE_IRQ;
    }
    Ok(if features & FEATURE_IRQ != 0 {
        "SMBus using PCI interrupt"
    } else {
        "SMBus using polling"
    })
}
