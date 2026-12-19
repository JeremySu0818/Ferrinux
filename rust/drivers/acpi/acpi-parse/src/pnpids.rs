//! `drivers/acpi/acpi_pnp.c` — the ACPI enumeration of PNP devices
//! (F.10a). `acpi_pnp_device_ids` decides which ACPI devices get the
//! pnp scan handler (`acpi_pnp_attach` -> the device joins the pnp
//! id space) and `acpi_is_pnp_device` (:354-358) gates
//! `pnpacpi_add_device_handler` (pnpacpi/core.c:290).
//!
//! The baseline table (:23-305) carries 256 rows of which 5 are exact
//! duplicates (e.g. `IFX0102` at :23/:27, `PNP0600` at :18/:33 —
//! verified against the frozen tree); `acpi_pnp_match` stops at the
//! FIRST `matching_id` hit, so the deduped 251-row table below is
//! decision-equivalent. `matching_id` (:307-324): equal length, exact
//! (memcmp) first-3 bytes, then per-char toupper equality or the `X`
//! wildcard (the device char must still be a hex digit).

/// `acpi_pnp_device_ids` (acpi_pnp.c:23-305, deduped: see above).
pub const ACPI_PNP_DEVICE_IDS: [&[u8; 7]; 251] = [
    b"PNP0600", b"PNP0700", b"IFX0101", b"IFX0102", b"PNP0C31", b"ATM1200", b"BCM0101", b"BCM0102",
    b"NSC1200", b"ICO0102", b"ASB16fd", b"AZT3001", b"CDC0001", b"CSC0001", b"CSC000f", b"CSC0101",
    b"CTL7001", b"CTL7002", b"CTL7005", b"ENS2020", b"ESS0001", b"ESS0005", b"ESS6880", b"IBM0012",
    b"OPT0001", b"YMH0006", b"YMH0022", b"PNPb02f", b"PNP0300", b"PNP0301", b"PNP0302", b"PNP0303",
    b"PNP0304", b"PNP0305", b"PNP0306", b"PNP0309", b"PNP030a", b"PNP030b", b"PNP0320", b"PNP0343",
    b"PNP0344", b"PNP0345", b"CPQA0D7", b"AUI0200", b"FJC6000", b"FJC6001", b"PNP0f03", b"PNP0f0b",
    b"PNP0f0e", b"PNP0f12", b"PNP0f13", b"PNP0f19", b"PNP0f1c", b"SYN0801", b"AVM0900", b"MSM0c24",
    b"ADS7183", b"MFRad13", b"ENE0100", b"ENE0200", b"ENE0201", b"ENE0202", b"FIT0002", b"ITE8704",
    b"ITE8713", b"ITE8708", b"ITE8709", b"WEC0530", b"NTN0530", b"WEC1022", b"WEC0517", b"WEC0518",
    b"TCM5090", b"TCM5091", b"TCM5094", b"TCM5095", b"TCM5098", b"PNP80f7", b"PNP80f8", b"NSC6001",
    b"HWPC224", b"IBM0071", b"SMCf010", b"PNP0400", b"PNP0401", b"APP000B", b"NIC1900", b"NIC2400",
    b"NIC2500", b"NIC2600", b"NIC2700", b"AAC000F", b"ADC0001", b"ADC0002", b"AEI0250", b"AEI1240",
    b"AKY1021", b"ALI5123", b"AZT4001", b"BDP3336", b"BRI0A49", b"BRI1400", b"BRI3400", b"CPI4050",
    b"CTL3001", b"CTL3011", b"DAV0336", b"DMB1032", b"DMB2001", b"ETT0002", b"FUJ0202", b"FUJ0205",
    b"FUJ0206", b"FUJ0209", b"GVC000F", b"GVC0303", b"HAY0001", b"HAY000C", b"HAY000D", b"HAY5670",
    b"HAY5674", b"HAY5675", b"HAYF000", b"HAYF001", b"IBM0033", b"PNP4972", b"IXDC801", b"IXDC901",
    b"IXDD801", b"IXDD901", b"IXDF401", b"IXDF801", b"IXDF901", b"KOR4522", b"KORF661", b"LAS4040",
    b"LAS4540", b"LAS5440", b"MNP0281", b"MNP0336", b"MNP0339", b"MNP0342", b"MNP0500", b"MNP0501",
    b"MNP0502", b"MOT1105", b"MOT1111", b"MOT1114", b"MOT1115", b"MOT1190", b"MOT1501", b"MOT1502",
    b"MOT1505", b"MOT1509", b"MOT150A", b"MOT150F", b"MOT1510", b"MOT1550", b"MOT1560", b"MOT1580",
    b"MOT15B0", b"MOT15F0", b"MVX00A1", b"MVX00F2", b"nEC8241", b"PMC2430", b"PNP0500", b"PNP0501",
    b"PNPC000", b"PNPC001", b"PNPC031", b"PNPC032", b"PNPC100", b"PNPC101", b"PNPC102", b"PNPC103",
    b"PNPC104", b"PNPC105", b"PNPC106", b"PNPC107", b"PNPC108", b"PNPC109", b"PNPC10A", b"PNPC10B",
    b"PNPC10C", b"PNPC10D", b"PNPC10E", b"PNPC10F", b"PNP2000", b"ROK0030", b"ROK0100", b"ROK4120",
    b"ROK4920", b"RSS00A0", b"RSS0262", b"RSS0250", b"SUP1310", b"SUP1381", b"SUP1421", b"SUP1590",
    b"SUP1620", b"SUP1760", b"SUP2171", b"TEX0011", b"UAC000F", b"USR0000", b"USR0002", b"USR0004",
    b"USR0006", b"USR0007", b"USR0009", b"USR2002", b"USR2070", b"USR2080", b"USR3031", b"USR3050",
    b"USR3070", b"USR3080", b"USR3090", b"USR9100", b"USR9160", b"USR9170", b"USR9180", b"USR9190",
    b"WACFXXX", b"FPI2002", b"FUJ02B2", b"FUJ02B3", b"FUJ02B4", b"FUJ02B6", b"FUJ02B7", b"FUJ02B8",
    b"FUJ02B9", b"FUJ02BC", b"FUJ02E5", b"FUJ02E6", b"FUJ02E7", b"FUJ02E9", b"LTS0001", b"WCI0003",
    b"NSC0800", b"PNPb006", b"CSC0100", b"CSC0103", b"CSC0110", b"CSC0000", b"GIM0100", b"ESS1869",
    b"ESS1879", b"YMH0021", b"NMX2210",
];

/// `matching_id` (acpi_pnp.c:307-324).
pub fn matching_id(idstr: &[u8], list_id: &[u8; 7]) -> bool {
    if idstr.len() != list_id.len() {
        return false;
    }
    if idstr[..3] != list_id[..3] {
        return false;
    }
    for i in 3..7 {
        let c = idstr[i].to_ascii_uppercase();
        if !c.is_ascii_hexdigit() || (list_id[i] != b'X' && c != list_id[i].to_ascii_uppercase()) {
            return false;
        }
    }
    true
}

/// `acpi_pnp_match` (acpi_pnp.c:327-341): first match wins.
pub fn acpi_pnp_match(idstr: &[u8]) -> bool {
    ACPI_PNP_DEVICE_IDS
        .iter()
        .any(|devid| matching_id(idstr, devid))
}

/// `acpi_is_pnp_device` (acpi_pnp.c:354-358): any of the device's
/// ids (the scan-time `device->pnp.ids` list) matches the table.
pub fn acpi_is_pnp_device(ids: &crate::devices::DevIds) -> bool {
    (0..ids.n).any(|k| acpi_pnp_match(ids.id(k)))
}
