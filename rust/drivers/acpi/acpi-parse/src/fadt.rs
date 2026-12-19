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
/// struct acpi_table_fadt.SMI_cmd (u32): the `acpi_hw_set_mode`
/// port; 0 = "no mode transition" (hwacpi.c:48).
pub const SMI_CMD: usize = 0x30;
/// struct acpi_table_fadt.acpi_enable (u8): the value written to
/// SMI_cmd to enter ACPI mode (hwacpi.c:112).
pub const ACPI_ENABLE: usize = 0x34;
/// struct acpi_table_fadt.acpi_disable (u8).
pub const ACPI_DISABLE: usize = 0x35;
pub const PM1A_EVT_BLK: usize = 0x38;
pub const PM1B_EVT_BLK: usize = 0x3C;
pub const PM1A_CNT_BLK: usize = 0x40;
pub const PM1B_CNT_BLK: usize = 0x44;
pub const PMTMR_BLK: usize = 0x4C;
pub const GPE0_BLK: usize = 0x50;
pub const GPE1_BLK: usize = 0x54;
pub const PM1_EVT_LEN: usize = 0x58;
pub const PM1_CNT_LEN: usize = 0x59;
pub const PMTMR_LEN: usize = 0x5B;
pub const GPE0_BLK_LEN: usize = 0x5C;
pub const GPE1_BLK_LEN: usize = 0x5D;
/// struct acpi_table_fadt.gpe1_base (u8): the GPE number offset of
/// block 1 (evgpeinit.c:151 passes it as gpe_block_base_number).
pub const GPE1_BASE: usize = 0x5E;
/// `struct acpi_table_fadt.day_alarm/month_alarm/century` (u8s,
/// actbl.h) — the rtc_cmos era's inputs (rtc-cmos.c:884-897: the
/// day/mon alarm flags + the century CMOS register ADDRESS; the
/// LIVE q35 fixture carries century = 50 = its CMOS_CENTURY
/// register index, which the golden's `y3k` print leg proves).
pub const DAY_ALARM: usize = 0x6A;
pub const MONTH_ALARM: usize = 0x6B;
pub const CENTURY: usize = 0x6C;
pub const BOOT_FLAGS: usize = 0x6D;
pub const FLAGS: usize = 0x70;
pub const XFACTS: usize = 0x84;
pub const XDSDT: usize = 0x8C;
pub const XPM1A_EVT: usize = 0x94;
pub const XPM1B_EVT: usize = 0xA0;
pub const XPM1A_CNT: usize = 0xAC;
pub const XPM1B_CNT: usize = 0xB8;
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

    // ---- F.14 rtc_cmos-era fields (acpi_cmos_wake_setup inputs,
    // rtc-cmos.c:884-897).
    /// `.day_alarm` / `.month_alarm` (u8 @0x6A/0x6B): nonzero =
    /// alarm supports day/month rollover (clamped >=128→0 in the
    /// probe). LIVE q35 fixture: both 0 → "alarms up to one day".
    pub day_alarm: u8,
    pub month_alarm: u8,
    /// `acpi_gbl_FADT.century` (RAW length-gated copy, ACPICA
    /// semantics). The consumers add their own gates:
    /// `acpi_cmos_wake_setup` uses it directly (rtc-cmos.c:890);
    /// `mc146818_get_time` only under `tbl->revision >=
    /// FADT2_REVISION_ID` (rtc-mc146818-lib.c:131). LIVE q35
    /// fixture: revision 0x42, byte 50 (QEMU's CMOS_CENTURY
    /// register) — the golden `y3k` leg proves nonzero.
    pub century: u8,

    // ---- F.13 event-subsystem fields (post acpi_tb_convert_fadt /
    // acpi_tb_setup_fadt_registers semantics, tbfadt.c).
    /// `acpi_gbl_FADT.sci_interrupt` (u16 @0x2E, verbatim copy).
    pub sci_interrupt: u16,
    /// `acpi_gbl_FADT.smi_command` (u32 @0x30).
    pub smi_command: u32,
    /// `acpi_gbl_FADT.acpi_enable` / `.acpi_disable` (u8 @0x34/0x35).
    pub acpi_enable: u8,
    pub acpi_disable: u8,
    /// Resolved `xpm1a_event_block.bit_width` AFTER the
    /// `use_default_register_widths` fixup (default 32 =
    /// ACPI_PM1_REGISTER_WIDTH*2, tbfadt.c:48-54).
    pub pm1a_evt_bit_width: u8,
    /// Resolved `xpm1b_event_block` (address + bit_width, default 32).
    pub pm1b_evt_blk: u64,
    pub pm1b_evt_bit_width: u8,
    /// Resolved `xpm1a_control_block.bit_width` (default 16 =
    /// ACPI_PM1_REGISTER_WIDTH, tbfadt.c:56-61).
    pub pm1a_cnt_bit_width: u8,
    /// Resolved `xpm1b_control_block` (default 16).
    pub pm1b_cnt_blk: u64,
    pub pm1b_cnt_bit_width: u8,
    /// Resolved `xgpe0_block.space_id` (IO for the legacy path,
    /// verbatim for the X path).
    pub gpe0_space_id: u8,
    /// GAS space_ids of the four PM1 blocks (SystemIO unless the X
    /// GAS says otherwise).
    pub pm1a_evt_space_id: u8,
    pub pm1b_evt_space_id: u8,
    pub pm1a_cnt_space_id: u8,
    pub pm1b_cnt_space_id: u8,
    /// GPE block 1 (all zero on the q35 fixture): resolved address,
    /// byte length, base GPE number and space_id.
    pub gpe1_blk: u64,
    pub gpe1_blk_len: u8,
    pub gpe1_base: u8,
    pub gpe1_space_id: u8,
    /// The `use_default_register_widths` fixup REPLACED a nonzero
    /// GAS width for one of the PM1 blocks
    /// ("Invalid length for FADT/%s" BIOS warning — ABSENT in the
    /// golden, so the payload gate asserts `false`).
    pub pm_width_fixed_up: bool,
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
        // The tbfadt.c PM1 pair resolution: acpi_tb_select_address
        // (64-bit X GAS wins when non-zero, else legacy byte length
        // * 8) + the `use_default_register_widths` fixup
        // (tbfadt.c:653-681, default widths from fadt_info_table).
        let pm_gas = |legacy_off: usize,
                      gas_off: usize,
                      legacy_len_off: usize,
                      default_len: u8|
         -> AcpiResult<(u64, u8, bool)> {
            let a32 = le32(fadt, legacy_off)? as u64;
            let in_tbl = gas_off + 12 <= table_len as usize;
            let a64 = if in_tbl { gas_addr(fadt, gas_off)? } else { 0 };
            let bw64 = if in_tbl {
                gas_bitwidth(fadt, gas_off)?
            } else {
                0
            };
            let len8 = fadt[legacy_len_off].wrapping_mul(8); // C u8 truncation
            let (addr, raw_bw) = if a64 != 0 { (a64, bw64) } else { (a32, len8) };
            let fixed = addr != 0 && default_len > 0 && raw_bw != default_len;
            Ok((addr, if fixed { default_len } else { raw_bw }, fixed))
        };
        // ACPI_PM1_REGISTER_WIDTH * 2 = 32 for the EVENT blocks,
        // ACPI_PM1_REGISTER_WIDTH = 16 for the CONTROL blocks
        // (tbfadt.c:48-69; ACPI_PM1_REGISTER_WIDTH = 16, hwregs.h).
        let (pm1a_evt_bw, pm1a_evt_fixed) = {
            let (_, bw, f) = pm_gas(PM1A_EVT_BLK, XPM1A_EVT, PM1_EVT_LEN, 32)?;
            (bw, f)
        };
        let (pm1b_evt_blk, pm1b_evt_bw, pm1b_evt_fixed) =
            pm_gas(PM1B_EVT_BLK, XPM1B_EVT, PM1_EVT_LEN, 32)?;
        let (pm1a_cnt_bw, pm1a_cnt_fixed) = {
            let (_, bw, f) = pm_gas(PM1A_CNT_BLK, XPM1A_CNT, PM1_CNT_LEN, 16)?;
            (bw, f)
        };
        let (pm1b_cnt_blk, pm1b_cnt_bw, pm1b_cnt_fixed) =
            pm_gas(PM1B_CNT_BLK, XPM1B_CNT, PM1_CNT_LEN, 16)?;
        // GPE block 1 (SEPARATE_LENGTH, default 0 — no width fixup).
        let gpe1_blk = sel(GPE1_BLK, XGPE1, true)?;
        let gpe1_blk_len = {
            let legacy = fadt[GPE1_BLK_LEN];
            let bw = if XGPE1 + 8 <= table_len as usize {
                gas_bitwidth(fadt, XGPE1)?
            } else {
                0
            };
            if bw >= 8 {
                bw / 8
            } else {
                legacy
            }
        };
        let gas_space = |gas_off: usize| -> AcpiResult<u8> {
            if gas_off + 12 <= table_len as usize && gas_addr(fadt, gas_off)? != 0 {
                Ok(fadt[gas_off]) // GAS .space_id at +0
            } else {
                Ok(1) // legacy path: ACPI_ADR_SPACE_SYSTEM_IO
            }
        };
        let scalar = |off: usize| -> u32 {
            if off < table_len as usize && off < fadt.len() {
                fadt[off] as u32
            } else {
                0
            }
        };
        Ok(Fadt {
            sci_interrupt: if SCI_INTERRUPT + 2 <= table_len as usize {
                le16(fadt, SCI_INTERRUPT)?
            } else {
                0
            },
            smi_command: if SMI_CMD + 4 <= table_len as usize {
                le32(fadt, SMI_CMD)?
            } else {
                0
            },
            acpi_enable: scalar(ACPI_ENABLE) as u8,
            acpi_disable: scalar(ACPI_DISABLE) as u8,
            pm1a_evt_bit_width: pm1a_evt_bw,
            pm1b_evt_blk,
            pm1b_evt_bit_width: pm1b_evt_bw,
            pm1a_cnt_bit_width: pm1a_cnt_bw,
            pm1b_cnt_blk,
            pm1b_cnt_bit_width: pm1b_cnt_bw,
            gpe0_space_id: gas_space(XGPE0)?,
            pm1a_evt_space_id: gas_space(XPM1A_EVT)?,
            pm1b_evt_space_id: gas_space(XPM1B_EVT)?,
            pm1a_cnt_space_id: gas_space(XPM1A_CNT)?,
            pm1b_cnt_space_id: gas_space(XPM1B_CNT)?,
            gpe1_blk,
            gpe1_blk_len,
            gpe1_base: if GPE1_BASE < table_len as usize {
                fadt[GPE1_BASE]
            } else {
                0
            },
            gpe1_space_id: gas_space(XGPE1)?,
            pm_width_fixed_up: pm1a_evt_fixed || pm1b_evt_fixed || pm1a_cnt_fixed || pm1b_cnt_fixed,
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
            day_alarm: if DAY_ALARM < table_len as usize {
                fadt[DAY_ALARM]
            } else {
                0
            },
            month_alarm: if MONTH_ALARM < table_len as usize {
                fadt[MONTH_ALARM]
            } else {
                0
            },
            century: if CENTURY < table_len as usize {
                fadt[CENTURY]
            } else {
                0
            },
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
