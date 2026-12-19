//! Shared test device: a QEMU-faithful PM1/GPE0/SMI emulator (q35
//! PIIX4 semantics: PM1 STS W1C, plain EN/CNT registers, port 0xB2
//! `smi_cmd` setting/clearing SCI_EN on the FADT enable/disable
//! values — piix4.c `pm_smi_write`), recording the EXACT I/O ledger
//! the `acpi-acpica` legs must produce.
//!
//! Included by the other test files via
//! `#[path = "emu.rs"] mod emu;`.

// Shared between test binaries; each uses a subset.
#![allow(dead_code)]

use acpi_acpica::hw::{AcpiIo, Gas};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Op {
    pub write: bool,
    pub port: u16,
    /// 8 or 16 (the GAS bit_widths the legs can produce here).
    pub width: u8,
    pub val: u64,
}

pub const PM1A_STS: u16 = 0x600;
pub const PM1A_EN: u16 = 0x602;
pub const PM1A_CNT: u16 = 0x604;
pub const GPE_STS0: u16 = 0x620;
pub const GPE_EN0: u16 = 0x628;
pub const GPE_NREG: usize = 8;

pub struct EmuDev {
    pub pm1_sts: u16,
    pub pm1_en: u16,
    pub pm1_cnt: u16,
    pub gpe_sts: [u8; GPE_NREG],
    pub gpe_en: [u8; GPE_NREG],
    /// The FADT values the 0xB2 SMI port understands.
    pub acpi_enable: u8,
    pub acpi_disable: u8,
    pub smi_port: u16,
    /// Test-only knob for the `TransitionedSlow` leg: the SMI write
    /// only lands after this many PM1_CNT READS (0 = QEMU-faithful
    /// immediate).
    pub smi_pending_reads: u32,
    pub smi_seen: bool,
    pub pm1b_evt_port: Option<u16>,
    pub pm1b_sts: u16,
    pub pm1b_en: u16,
    pub ledger: Vec<Op>,
}

/// The LIVE q35 fixture ports/seed (probe capture):
/// STS=0x0001, EN=0, CNT=0 (SCI_EN off ⇒ the transition leg runs),
/// GPE bytes 0.
pub fn live_fixture() -> EmuDev {
    EmuDev {
        pm1_sts: 0x0001,
        pm1_en: 0x0000,
        pm1_cnt: 0x0000,
        gpe_sts: [0; GPE_NREG],
        gpe_en: [0; GPE_NREG],
        acpi_enable: 0x02,
        acpi_disable: 0x03,
        smi_port: 0x00B2,
        smi_pending_reads: 0,
        smi_seen: false,
        pm1b_evt_port: None,
        pm1b_sts: 0,
        pm1b_en: 0,
        ledger: Vec::new(),
    }
}

pub fn r16(port: u16, val: u16) -> Op {
    Op {
        write: false,
        port,
        width: 16,
        val: val as u64,
    }
}
pub fn w16(port: u16, val: u16) -> Op {
    Op {
        write: true,
        port,
        width: 16,
        val: val as u64,
    }
}
pub fn r8(port: u16, val: u8) -> Op {
    Op {
        write: false,
        port,
        width: 8,
        val: val as u64,
    }
}
pub fn w8(port: u16, val: u8) -> Op {
    Op {
        write: true,
        port,
        width: 8,
        val: val as u64,
    }
}

impl EmuDev {
    fn log(&mut self, op: Op) {
        self.ledger.push(op);
    }
    fn gpe_idx(&self, port: u16, enable: bool) -> Option<usize> {
        let base = if enable { GPE_EN0 } else { GPE_STS0 };
        if port >= base && (port - base) < GPE_NREG as u16 {
            Some((port - base) as usize)
        } else {
            None
        }
    }
}

impl AcpiIo for EmuDev {
    fn read(&mut self, gas: &Gas) -> u64 {
        assert_eq!(
            gas.space_id,
            acpi_acpica::hw::SPACE_SYSTEM_IO,
            "fixture is SystemIO"
        );
        let port = gas.address as u16;
        let width = gas.bit_width;
        assert!(width == 8 || width == 16, "emulated widths");
        let v: u64 = if width == 16 {
            match port {
                PM1A_STS => self.pm1_sts as u64,
                PM1A_EN => self.pm1_en as u64,
                PM1A_CNT => {
                    if self.smi_seen && self.smi_pending_reads > 0 {
                        self.smi_pending_reads -= 1;
                        if self.smi_pending_reads == 0 {
                            self.pm1_cnt |= 1; // SMI lands late (slow-mode knob)
                        }
                    }
                    self.pm1_cnt as u64
                }
                p if self.pm1b_evt_port == Some(p) => self.pm1b_sts as u64,
                p if self.pm1b_evt_port == Some(p.wrapping_sub(2)) => self.pm1b_en as u64,
                _ => panic!("emulator: unexpected PM1 read port {port:#x}"),
            }
        } else {
            match port {
                p if self.gpe_idx(p, false).is_some() => {
                    self.gpe_sts[self.gpe_idx(p, false).unwrap()] as u64
                }
                p if self.gpe_idx(p, true).is_some() => {
                    self.gpe_en[self.gpe_idx(p, true).unwrap()] as u64
                }
                _ => panic!("emulator: unexpected byte read port {port:#x}"),
            }
        };
        self.log(Op {
            write: false,
            port,
            width,
            val: v,
        });
        v
    }

    fn write(&mut self, gas: &Gas, value: u64) {
        assert_eq!(
            gas.space_id,
            acpi_acpica::hw::SPACE_SYSTEM_IO,
            "fixture is SystemIO"
        );
        let port = gas.address as u16;
        let width = gas.bit_width;
        assert!(width == 8 || width == 16, "emulated widths");
        let v = value as u32;
        if width == 16 {
            match port {
                PM1A_STS => self.pm1_sts &= !(v as u16), // W1C
                PM1A_EN => self.pm1_en = v as u16,
                PM1A_CNT => self.pm1_cnt = v as u16,
                p if self.pm1b_evt_port == Some(p) => self.pm1b_sts &= !(v as u16),
                p if self.pm1b_evt_port == Some(p.wrapping_sub(2)) => self.pm1b_en = v as u16,
                _ => panic!("emulator: unexpected PM1 write port {port:#x}"),
            }
        } else if port == self.smi_port {
            // piix4 pm_smi_write: the FADT enable/disable values.
            if v as u8 == self.acpi_enable {
                if self.smi_pending_reads == 0 {
                    self.pm1_cnt |= 1;
                }
                self.smi_seen = true;
            } else if v as u8 == self.acpi_disable {
                self.pm1_cnt &= !1;
                self.smi_seen = true;
            }
        } else if let Some(i) = self.gpe_idx(port, false) {
            self.gpe_sts[i] &= !(v as u8); // W1C
        } else if let Some(i) = self.gpe_idx(port, true) {
            self.gpe_en[i] = v as u8;
        } else {
            panic!("emulator: unexpected byte write port {port:#x}");
        }
        self.log(Op {
            write: true,
            port,
            width,
            val: value,
        });
    }
}
