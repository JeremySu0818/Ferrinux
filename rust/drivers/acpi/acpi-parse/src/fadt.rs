//! FADT (FACP) access with tbfadt.c::acpi_tb_convert_fadt semantics.
//!
//! The baseline copies the BIOS FADT into a common internal
//! `acpi_gbl_FADT` and converts it: `acpi_tb_select_address` prefers a
//! non-zero 64-bit X_* field, else expands the legacy 32-bit field
//! (space_id = SystemIO, bit_width = legacy_length * 8); later code
//! uses ONLY the X fields. GAS bit_width carries the register-block
//! length in bits (byte length = bit_width / 8 — the value ACPICA
//! keeps as `length` for the GPE block math).
//!
//! All offsets verified by compiling the frozen tree's own
//! include/acpi/actbl.h `struct acpi_table_fadt` and printing
//! offsetof() — see tests (offset pins) — not from memory.

use super::{le16, le32, le64, AcpiErr, AcpiResult};

// struct acpi_table_fadt offsets (frozen tree actbl.h, verified).
pub const FACS_ADDR: usize = 0x24;
pub const DSDT: usize = 0x28;
/// struct acpi_table_fadt.sci_interrupt (u16): offset pinned from the
/// frozen tree's `struct acpi_table_fadt` field order (header 36 +
/// facs 4 + dsdt 4 + model 1 + preferred_profile 1 = 46 = 0x2E), same
/// verification as every other offset here.
pub const SCI_INTERRUPT: usize = 0x2E;
pub const PM1A_EVT_BLK: usize = 0x38;
pub const PM1A_CNT_BLK: usize = 0x40;
pub const PMTMR_BLK: usize = 0x4C;
pub const GPE0_BLK: usize = 0x50;
pub const GPE1_BLK: usize = 0x54;
pub const PM1_EVT_LEN: usize = 0x58;
pub const PM1_CNT_LEN: usize = 0x59;
pub const PMTMR_LEN: usize = 0x5B;
pub const GPE0_BLK_LEN: usize = 0x5C;
pub const GPE1_BLK_LEN: usize = 0x5D;
pub const BOOT_FLAGS: usize = 0x6D;
pub const FLAGS: usize = 0x70;
pub const XFACTS: usize = 0x84;
pub const XDSDT: usize = 0x8C;
pub const XPM1A_EVT: usize = 0x94;
pub const XPM1A_CNT: usize = 0xAC;
pub const XPMTMR: usize = 0xD0;
pub const XGPE0: usize = 0xDC;
pub const XGPE1: usize = 0xE8;
pub const SLEEP_CONTROL: usize = 0xF4;

/// GAS layout (struct acpi_generic_address, verified: bit_width +1,
/// address +4, total 12).
const GAS_ADDRESS: usize = 4;
const GAS_BITWIDTH: usize = 1;

fn gas_addr(t: &[u8], at: usize) -> AcpiResult<u64> {
    le64(t, at + GAS_ADDRESS)
}

fn gas_bitwidth(t: &[u8], at: usize) -> AcpiResult<u8> {
    if at + GAS_BITWIDTH >= t.len() {
        return Err(AcpiErr::TableTruncated);
    }
    Ok(t[at + GAS_BITWIDTH])
}

/// A converted (post-`acpi_tb_convert_fadt`) FADT view: every address
/// is the final 64-bit value the baseline uses, every block length is
/// the final byte length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fadt {
    pub revision: u8,
    pub table_len: u32,
    pub header_checksum_ok: bool,
    /// acpi_gbl_FADT.Xdsdt after acpi_tb_select_address.
    pub dsdt_address: u64,
    pub flags: u32,
    pub boot_flags: u16,
    pub pm1a_evt_blk: u64,
    pub pm1a_evt_len: u8,
    pub pm1a_cnt_blk: u64,
    pub pm_timer_blk: u64,
    pub gpe0_blk: u64,
    /// Byte length of the GPE0 register block (X GAS bit_width / 8
    /// when populated, else the legacy byte length).
    pub gpe0_blk_len: u8,
    /// `ACPI_FADT_HW_REDUCED` = `(1<<20)` (actbl.h:296).
    pub reduced_hardware: bool,
    /// FADT carries a usable sleep_control GAS (drives the modern
    /// sleep path; absence selects the legacy PM1_CNT path).
    pub has_sleep_control: bool,
}

impl Fadt {
    /// `fadt` = the full FACP table bytes (length from the root walk).
    pub fn parse(fadt: &[u8]) -> AcpiResult<Fadt> {
        if fadt.len() < 0x74 || &fadt[..4] != b"FACP" {
            return Err(AcpiErr::TableTruncated);
        }
        let table_len = le32(fadt, 4)?;
        if (table_len as usize) > fadt.len() {
            return Err(AcpiErr::TableTruncated);
        }
        let revision = fadt[8];
        // acpi_tb_select_address(name, addr32, gas): gas non-zero
        // wins, else expand legacy (32-bit). Fields the M-B.36-F
        // consumers use: DSDT + GPE0 block (X GAS may be absent when
        // the table predates it — QEMU rev-3 FADT is exactly 0xF4
        // bytes, so only GASes through xgpe1 fit, and each read is
        // gated on the DECLARED length like the baseline's copy-into-
        // common-struct, which only copies min(length, sizeof)).
        let sel = |legacy_off: usize, x_off: usize, x_is_gas: bool| -> AcpiResult<u64> {
            let a32 = le32(fadt, legacy_off)? as u64;
            let a64 = if x_off + 8 <= table_len as usize {
                // GAS fields carry .address at +4; Xfacs/Xdsdt are
                // plain u64.
                le64(fadt, x_off + if x_is_gas { GAS_ADDRESS } else { 0 })?
            } else {
                0
            };
            Ok(if a64 != 0 { a64 } else { a32 })
        };
        let gpe0_len = {
            let legacy = fadt[GPE0_BLK_LEN];
            let bw = if XGPE0 + 8 <= table_len as usize {
                gas_bitwidth(fadt, XGPE0)?
            } else {
                0
            };
            // GAS bit_width populated -> authoritative (ACPI spec:
            // 64-bit supersedes); else legacy byte length.
            if bw >= 8 {
                bw / 8
            } else {
                legacy
            }
        };
        Ok(Fadt {
            revision,
            table_len,
            header_checksum_ok: super::checksum_ok(fadt),
            dsdt_address: sel(DSDT, XDSDT, false)?,
            flags: le32(fadt, FLAGS)?,
            boot_flags: le16(fadt, BOOT_FLAGS)?,
            pm1a_evt_blk: sel(PM1A_EVT_BLK, XPM1A_EVT, true)?,
            pm1a_evt_len: fadt[PM1_EVT_LEN],
            pm1a_cnt_blk: sel(PM1A_CNT_BLK, XPM1A_CNT, true)?,
            pm_timer_blk: sel(PMTMR_BLK, XPMTMR, true)?,
            gpe0_blk: sel(GPE0_BLK, XGPE0, true)?,
            gpe0_blk_len: gpe0_len,
            // ACPI_FADT_HW_REDUCED = (1<<20) (actbl.h:296).
            reduced_hardware: le32(fadt, FLAGS)? & (1 << 20) != 0,
            has_sleep_control: SLEEP_CONTROL + 8 <= table_len as usize
                && gas_addr(fadt, SLEEP_CONTROL)? != 0,
        })
    }

    /// GPE0 register-block GPE count per ACPICA
    /// (evgpe.c::acpi_ev_create_gpe_block: register_count =
    /// byte_length / 2 — status+enable pairs — and each register
    /// covers 8 GPE numbers). 16 bytes => 64 GPEs => the golden
    /// "block 00 to 3F".
    pub fn gpe0_count(&self) -> usize {
        (self.gpe0_blk_len as usize / 2) * 8
    }
}

/// `ACPI_FADT_POWER_BUTTON` (actbl.h:280): set = power button is
/// handled as a CONTROL METHOD device — `acpi_bus_scan_fixed`
/// (scan.c:2871) creates the fixed POWER_BUTTON object only when
/// CLEAR. QEMU q35 family: the live fixture carries 0x84A5 (bit
/// CLEAR ⇒ fixed object created — the golden's "PWRF" pair).
pub const FADT_POWER_BUTTON: u32 = 1 << 4;
/// `ACPI_FADT_SLEEP_BUTTON` (actbl.h:281): set = sleep button is
/// handled as a control method device — `acpi_bus_scan_fixed`
/// (scan.c:2874) creates the fixed SLEEP_BUTTON object only when
/// CLEAR. QEMU q35 family: bit SET in the live 0x84A5 ⇒ NO sleep
/// object (see docs/design/f10b-button-input.md §1 — the earlier
/// "0x801" reading was the reset_register bytes at offset 116, not
/// the flags word at 112).
pub const FADT_SLEEP_BUTTON: u32 = 1 << 5;
