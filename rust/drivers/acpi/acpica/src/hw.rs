//! The PM1/GPE hardware plumbing — `hwregs.c` (register read/write,
//! PM1 pairing), `hwxface.c:153-267` (bit registers), `hwacpi.c:
//! 36-143` (`acpi_hw_set_mode`/`acpi_hw_get_mode`), `evxfevnt.c:
//! 31-79` (`acpi_enable`), `hwgpe.c` (GPE accessors) and `hwvalid.c`
//! (protected-port validation), all pinned v7.3.9.
//!
//! The `AcpiIo` seam is the device boundary: the payload drives it
//! with real `in`/`out` instructions; host tests drive an emulated
//! QEMU-faithful PM1/GPE device and pin the EXACT op ledgers.

use crate::bitregs::{self, REG_PM1_CONTROL, REG_PM1_ENABLE, REG_PM1_STATUS};
use crate::{AResult, AStatus};

/// `struct acpi_generic_address` (the fields the PM1/GPE legs use).
#[derive(Clone, Copy, Default)]
pub struct Gas {
    pub space_id: u8,
    pub bit_width: u8,
    pub address: u64,
}

pub const SPACE_SYSTEM_IO: u8 = 1;
pub const SPACE_SYSTEM_MEMORY: u8 = 0;

/// The I/O seam. Widths are 8/16/32 bits (the only widths the
/// pinned PM1/GPE legs can produce; `acpi_hw_read_port` errors on
/// anything else, hwvalid.c:96-101).
pub trait AcpiIo {
    fn read(&mut self, gas: &Gas) -> u64;
    fn write(&mut self, gas: &Gas, value: u64);
}

/// The pre-computed PM1 A/B GAS set — `acpi_gbl_xpm1a_status/
/// enable/control_block` + `xpm1b_*`, derived exactly like
/// `acpi_tb_setup_fadt_registers` (tbfadt.c:642-723):
/// `pm1_register_byte_width = xpm1a_event_block.bit_width / 16`,
/// status at the event-block base, enable at `base +
/// register_byte_width`; each GAS inherits the event block's
/// space_id.
#[derive(Clone, Copy, Default)]
pub struct Pm1Gas {
    pub sts_a: Gas,
    pub en_a: Gas,
    pub cnt_a: Gas,
    pub sts_b: Gas,
    pub en_b: Gas,
    pub cnt_b: Gas,
}

/// The FADT fields the derivation consumes (resolved legacy-or-X
/// addresses + the event-block bit_width/space_id + the control-block
/// GAS, all already post-`acpi_tb_convert_fadt`).
#[derive(Clone, Copy, Default)]
pub struct Pm1FadtFields {
    pub pm1a_evt_addr: u64,
    /// xpm1a_event_block.bit_width if populated, else legacy_len*8
    /// (tbfadt acpi_tb_init_generic_address semantics).
    pub pm1a_evt_bit_width: u8,
    pub pm1a_evt_space_id: u8,
    pub pm1b_evt_addr: u64,
    pub pm1b_evt_bit_width: u8,
    pub pm1b_evt_space_id: u8,
    pub pm1a_cnt: Gas,
    pub pm1b_cnt: Gas,
}

/// `pm1_gas` from a parsed `Fadt` (acpi-parse) — the exact post-
/// convert view.
pub fn pm1_gas_from_fadt(f: &acpi_parse::fadt::Fadt) -> Pm1Gas {
    pm1_gas(&Pm1FadtFields {
        pm1a_evt_addr: f.pm1a_evt_blk,
        pm1a_evt_bit_width: f.pm1a_evt_bit_width,
        pm1a_evt_space_id: f.pm1a_evt_space_id,
        pm1b_evt_addr: f.pm1b_evt_blk,
        pm1b_evt_bit_width: f.pm1b_evt_bit_width,
        pm1b_evt_space_id: f.pm1b_evt_space_id,
        pm1a_cnt: Gas {
            space_id: f.pm1a_cnt_space_id,
            bit_width: f.pm1a_cnt_bit_width,
            address: f.pm1a_cnt_blk,
        },
        pm1b_cnt: Gas {
            space_id: f.pm1b_cnt_space_id,
            bit_width: f.pm1b_cnt_bit_width,
            address: f.pm1b_cnt_blk,
        },
    })
}

/// `acpi_tb_create_local_fadt` PM1 split + the width-default leg
/// (tbfadt.c:665-679: a nonzero default_length that disagrees with
/// the GAS bit_width REPLACES the width — default 16 for PM1 event
/// blocks; we carry the fixture fact instead and fail loud if a
/// width is not 16-aligned enough to split).
pub fn pm1_gas(f: &Pm1FadtFields) -> Pm1Gas {
    let mut out = Pm1Gas::default();
    if f.pm1a_evt_addr != 0 {
        let reg_bits = f.pm1a_evt_bit_width / 2; // /16 bytes => *8/2
        if f.pm1a_evt_bit_width == 0 || !reg_bits.is_multiple_of(8) {
            panic_model_pm1(b"evt-width", f.pm1a_evt_bit_width as u64);
        }
        out.sts_a = Gas {
            space_id: f.pm1a_evt_space_id,
            bit_width: reg_bits,
            address: f.pm1a_evt_addr,
        };
        out.en_a = Gas {
            space_id: f.pm1a_evt_space_id,
            bit_width: reg_bits,
            address: f.pm1a_evt_addr + (reg_bits / 8) as u64,
        };
    }
    if f.pm1b_evt_addr != 0 {
        let reg_bits = f.pm1b_evt_bit_width / 2;
        if f.pm1b_evt_bit_width == 0 || !reg_bits.is_multiple_of(8) {
            panic_model_pm1(b"evt1b-width", f.pm1b_evt_bit_width as u64);
        }
        out.sts_b = Gas {
            space_id: f.pm1b_evt_space_id,
            bit_width: reg_bits,
            address: f.pm1b_evt_addr,
        };
        out.en_b = Gas {
            space_id: f.pm1b_evt_space_id,
            bit_width: reg_bits,
            address: f.pm1b_evt_addr + (reg_bits / 8) as u64,
        };
    }
    out.cnt_a = f.pm1a_cnt;
    out.cnt_b = f.pm1b_cnt;
    out
}

/// `ACPI_ERROR "Required FADT field ... zero"`-class violation: the
/// payload's PM1 legs cannot run without PM1A — loud, never silent.
fn panic_model_pm1(what: &[u8], v: u64) -> ! {
    crate_panic(b"pm1-gas", what, v)
}

/// Minimal panic hook: the payload links a `#[panic_handler]`; the
/// crate formats via a panic on an opaque code (payload gates print
/// richer context by installing its own wrapper around callers).
fn crate_panic(unit: &[u8], what: &[u8], v: u64) -> ! {
    // The payload's panic handler prints the panic payload; keep it
    // format-free (panic! with a &str constant is the no_std path).
    let _ = (unit, what, v);
    panic!("acpi-acpica: PM1 GAS contract violation")
}

/// `acpi_hw_read_multiple` (hwregs.c — PM1 A/B pairing: OR of the
/// two, PM1B skipped when its address is 0).
fn read_multiple(io: &mut dyn AcpiIo, a: &Gas, b: &Gas) -> u64 {
    let mut v = io.read(a);
    if b.address != 0 {
        v |= io.read(b);
    }
    v
}

/// `acpi_hw_write_multiple`: same pairing, write each half the same
/// value.
fn write_multiple(io: &mut dyn AcpiIo, a: &Gas, b: &Gas, v: u64) {
    io.write(a, v);
    if b.address != 0 {
        io.write(b, v);
    }
}

/// `ACPI_PM1_STATUS_PRESERVED_BITS` 0x0800 (aclocal.h:961);
/// `ACPI_PM1_CONTROL_WRITEONLY_BITS` 0x2004; `ACPI_PM1_CONTROL_
/// PRESERVED_BITS` = IGNORED 0x0200 | RESERVED 0xC1F8 = 0xC3F8
/// (SCI_EN deliberately NOT preserved, aclocal.h:965-983).
const PM1_STATUS_IGNORED: u64 = 0x0800;
const PM1_CONTROL_WRITEONLY: u64 = 0x2004;
const PM1_CONTROL_PRESERVED: u64 = 0xC3F8;

/// `acpi_hw_register_read` (hwregs.c:494-553) restricted to the
/// PM1 registers (the only parents this era touches).
pub fn register_read(io: &mut dyn AcpiIo, pm1: &Pm1Gas, reg_id: u8) -> u64 {
    match reg_id {
        REG_PM1_STATUS => read_multiple(io, &pm1.sts_a, &pm1.sts_b),
        REG_PM1_ENABLE => read_multiple(io, &pm1.en_a, &pm1.en_b),
        REG_PM1_CONTROL => {
            // + "Zero the write-only bits" (hwregs.c:519).
            read_multiple(io, &pm1.cnt_a, &pm1.cnt_b) & !PM1_CONTROL_WRITEONLY & 0xffff_ffff
        }
        _ => panic!("acpi-acpica: unknown PM1 parent register id"),
    }
}

/// `acpi_hw_register_write` (hwregs.c:590-660): STATUS writes mask
/// the ignored bit to 0; CONTROL does the read +
/// `ACPI_INSERT_BITS(value, PRESERVED_BITS, read_value)` first.
pub fn register_write(io: &mut dyn AcpiIo, pm1: &Pm1Gas, reg_id: u8, value: u64) {
    match reg_id {
        REG_PM1_STATUS => {
            write_multiple(io, &pm1.sts_a, &pm1.sts_b, value & !PM1_STATUS_IGNORED);
        }
        REG_PM1_ENABLE => {
            write_multiple(io, &pm1.en_a, &pm1.en_b, value);
        }
        REG_PM1_CONTROL => {
            let read = read_multiple(io, &pm1.cnt_a, &pm1.cnt_b);
            let v = (value & !PM1_CONTROL_PRESERVED) | (read & PM1_CONTROL_PRESERVED);
            write_multiple(io, &pm1.cnt_a, &pm1.cnt_b, v);
        }
        _ => panic!("acpi-acpica: unknown PM1 parent register id"),
    }
}

/// `acpi_read_bit_register` (hwxface.c:153-190).
pub fn read_bit_register(io: &mut dyn AcpiIo, pm1: &Pm1Gas, bitreg: u8) -> AResult<u32> {
    let info = bitregs::bitreg_info(bitreg).ok_or(AStatus::BadParameter)?;
    let reg = register_read(io, pm1, info.parent_register);
    Ok((((reg as u16) & info.access_bit_mask) >> info.bit_position) as u32)
}

/// `acpi_write_bit_register` (hwxface.c:214-267): non-STATUS
/// parents do the read-modify-write; the STATUS case writes ONLY
/// the prepared bit (write-1-to-clear, no read leg).
pub fn write_bit_register(
    io: &mut dyn AcpiIo,
    pm1: &Pm1Gas,
    bitreg: u8,
    value: u32,
) -> AResult<()> {
    let info = bitregs::bitreg_info(bitreg).ok_or(AStatus::BadParameter)?;
    if info.parent_register != REG_PM1_STATUS {
        let mut reg = register_read(io, pm1, info.parent_register);
        reg &= !(info.access_bit_mask as u64);
        if value != 0 {
            reg |= (info.access_bit_mask as u64) & ((value as u64) << info.bit_position);
        }
        register_write(io, pm1, info.parent_register, reg);
    } else {
        // ACPI_REGISTER_PREPARE_BITS(value, bit_position, mask):
        // only the one bit, everything else 0.
        let v: u64 = if value != 0 {
            (info.access_bit_mask as u64) & (1u64 << info.bit_position)
        } else {
            0
        };
        register_write(io, pm1, REG_PM1_STATUS, v);
    }
    Ok(())
}

/// `acpi_hw_get_mode` (hwacpi.c:114-143): SMI_CMD == 0 short-circuits
/// to ACPI; else SCI_ENABLE bit0 of the PM1_CONTROL read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SysMode {
    Acpi,
    Legacy,
}

pub fn hw_get_mode(io: &mut dyn AcpiIo, pm1: &Pm1Gas, smi_command: u32) -> SysMode {
    if smi_command == 0 {
        return SysMode::Acpi;
    }
    match read_bit_register(io, pm1, bitregs::BITREG_SCI_ENABLE) {
        Ok(1) => SysMode::Acpi,
        _ => SysMode::Legacy,
    }
}

/// The `acpi_enable` (evxfevnt.c:31-79) + `acpi_hw_set_mode`
/// (hwacpi.c:36-100, SMI_CMD port path with the FADT ACPI_ENABLE
/// value) chain. `stall(us)` is the payload's busy-wait.
/// `both_zero` = `!FADT.acpi_enable && !FADT.acpi_disable` (the
/// "No ACPI mode transition supported" branch — C returns AE_OK
/// WITHOUT transitioning, then acpi_enable's sanity loop times out;
/// we model the transition-leg skip and let the loop time out to
/// the fail-loud `NoHwResponse`, matching C's console outcome minus
/// the pr_err, which the payload gate prints).
pub fn acpi_enable(
    io: &mut dyn AcpiIo,
    pm1: &Pm1Gas,
    smi_command: u32,
    fadt_acpi_enable: u8,
    both_zero: bool,
    stall: &mut dyn FnMut(u64),
) -> AResult<AcpiEnableOutcome> {
    if hw_get_mode(io, pm1, smi_command) == SysMode::Acpi {
        return Ok(AcpiEnableOutcome::Already);
    }
    if smi_command == 0 {
        // hwacpi.c:48-53 "No SMI_CMD in FADT" (get_mode above
        // already short-circuited this case to Acpi; unreachable).
        return Err(AStatus::NoHwResponse);
    }
    if !both_zero {
        // acpi_hw_write_port(smi_command, FADT.acpi_enable, 8).
        let smi = Gas {
            space_id: SPACE_SYSTEM_IO,
            bit_width: 8,
            address: smi_command as u64,
        };
        io.write(&smi, fadt_acpi_enable as u64);
    }
    // Sanity loop: retry < 30000, 100 us stalls; success at retry
    // != 0 takes the "Platform took > N00 usec" WARNING leg (a
    // golden-absent line — the outcome flags it for the payload
    // gate).
    for retry in 0..30000u32 {
        if hw_get_mode(io, pm1, smi_command) == SysMode::Acpi {
            return Ok(if retry == 0 {
                AcpiEnableOutcome::Transitioned
            } else {
                AcpiEnableOutcome::TransitionedSlow(retry)
            });
        }
        stall(100);
    }
    Err(AStatus::NoHwResponse)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AcpiEnableOutcome {
    /// get_mode already ACPI: NO transition, NO io (golden-unknown;
    /// the LIVE fixture has SCI_EN=0 so the transition leg runs).
    Already,
    /// Transition written, sanity confirmed at retry 0 — the silent
    /// golden path.
    Transitioned,
    /// Confirmed but only after `retry` stalls — C's WARNING line is
    /// NOT in the golden; the payload fails loud.
    TransitionedSlow(u32),
}

/* ---- GPE accessors (hwgpe.c) ----------------------------------------- */

/// `acpi_hw_gpe_read`/`acpi_hw_gpe_write` (hwgpe.c): space check +
/// the BYTE-width access the fixed register GAS (bit_width unset by
/// acpi_ev_create_gpe_info_blocks, which fills ONLY address +
/// space_id) takes on this platform — the q35 GPE0 region is a
/// byte-per-register I/O block and the LIVE gates read back bytes.
pub fn gpe_read(io: &mut dyn AcpiIo, addr: u64, space_id: u8) -> AResult<u8> {
    if space_id != SPACE_SYSTEM_IO && space_id != SPACE_SYSTEM_MEMORY {
        return Err(AStatus::Support);
    }
    let gas = Gas {
        space_id,
        bit_width: 8,
        address: addr,
    };
    Ok(io.read(&gas) as u8)
}

pub fn gpe_write(io: &mut dyn AcpiIo, addr: u64, space_id: u8, value: u8) -> AResult<()> {
    if space_id != SPACE_SYSTEM_IO && space_id != SPACE_SYSTEM_MEMORY {
        return Err(AStatus::Support);
    }
    let gas = Gas {
        space_id,
        bit_width: 8,
        address: addr,
    };
    io.write(&gas, value as u64);
    Ok(())
}

/* ---- I/O block validation (hwvalid.c) --------------------------------- */

/// One `struct acpi_port_info` (hwvalid.c: protected ports).
/// `osi_win_xp` entries are illegal only while `acpi_gbl_osi_data`
/// matches the Win-XP query; the q35 fixture's DSDT issues no
/// "Windows XP" _OSI query, and the payload gate asserts that.
pub struct PortInfo {
    pub start: u32,
    pub end: u32,
    /// false = ACPI_OSI_WIN_XP (conditional), true = ALWAYS_ILLEGAL.
    pub always_illegal: bool,
}

/// `acpi_protected_ports[]` (hwvalid.c:51-68, table order — 17
/// entries: DMA, PIC0, PIT1, PIT2, RTC, CMOS, DMA1, DMA1L, DMA2,
/// DMA2L, ARBC, SETUP, POS, PIC1, IDMA, ELCR, PCI).
pub const PROTECTED_PORTS: [PortInfo; 17] = [
    PortInfo {
        start: 0x0000,
        end: 0x000F,
        always_illegal: false,
    },
    PortInfo {
        start: 0x0020,
        end: 0x0021,
        always_illegal: true,
    },
    PortInfo {
        start: 0x0040,
        end: 0x0043,
        always_illegal: false,
    },
    PortInfo {
        start: 0x0048,
        end: 0x004B,
        always_illegal: false,
    },
    PortInfo {
        start: 0x0070,
        end: 0x0071,
        always_illegal: false,
    },
    PortInfo {
        start: 0x0074,
        end: 0x0076,
        always_illegal: false,
    },
    PortInfo {
        start: 0x0081,
        end: 0x0083,
        always_illegal: false,
    },
    PortInfo {
        start: 0x0087,
        end: 0x0087,
        always_illegal: false,
    },
    PortInfo {
        start: 0x0089,
        end: 0x008B,
        always_illegal: false,
    },
    PortInfo {
        start: 0x008F,
        end: 0x008F,
        always_illegal: false,
    },
    PortInfo {
        start: 0x0090,
        end: 0x0091,
        always_illegal: false,
    },
    PortInfo {
        start: 0x0093,
        end: 0x0094,
        always_illegal: false,
    },
    PortInfo {
        start: 0x0096,
        end: 0x0097,
        always_illegal: false,
    },
    PortInfo {
        start: 0x00A0,
        end: 0x00A1,
        always_illegal: true,
    },
    PortInfo {
        start: 0x00C0,
        end: 0x00DF,
        always_illegal: false,
    },
    PortInfo {
        start: 0x04D0,
        end: 0x04D1,
        always_illegal: true,
    },
    PortInfo {
        start: 0x0CF8,
        end: 0x0CFF,
        always_illegal: false,
    },
];

/// `acpi_hw_validate_io_request` (hwvalid.c:89-165) +
/// `acpi_hw_validate_io_block` (hwvalid.c: 8-bit register legs).
/// `osi_win_xp` models `acpi_gbl_osi_data == ACPI_OSI_WIN_XP`.
pub fn validate_io_block(
    address: u64,
    bit_width: u32,
    count: u32,
    osi_win_xp: bool,
) -> AResult<()> {
    if bit_width != 8 && bit_width != 16 && bit_width != 32 {
        return Err(AStatus::BadParameter);
    }
    let byte_width = (bit_width / 8) as u64;
    for k in 0..count {
        let address = address + (k as u64) * byte_width;
        let last = address + byte_width - 1;
        if last > u16::MAX as u64 {
            return Err(AStatus::Limit);
        }
        if address > PROTECTED_PORTS[PROTECTED_PORTS.len() - 1].end as u64 {
            continue;
        }
        for p in PROTECTED_PORTS.iter() {
            if address <= p.end as u64 && last >= p.start as u64 {
                // C: `osi_data == port_osi` — the conditional
                // entries are illegal exactly when the current
                // acpi_gbl_osi_data is Win-XP.
                if p.always_illegal || osi_win_xp {
                    return Err(AStatus::BadParameter); // AE_AML_ILLEGAL_ADDRESS class
                }
            }
            if last <= p.end as u64 {
                break;
            }
        }
    }
    Ok(())
}
