//! `_OSC` negotiation — the `drivers/acpi/bus.c` platform leg
//! (`acpi_eval_osc`/`acpi_osc_error_check`/`acpi_run_osc`/
//! `acpi_osc_handshake`) and the `drivers/acpi/pci_root.c` host-bridge
//! leg (`acpi_pci_run_osc`/`acpi_pci_query_osc`/
//! `acpi_pci_osc_control_set` + the decode tables), transcribed leg-by-
//! line against the pinned tree and evaluated through `exec.rs` over
//! the LIVE parsed namespace (F.9c-1).
//!
//! Bit/index constants: `include/linux/acpi.h:600-616` (DWORD
//! indexes, query/error bits), `:618-641` (OSC_SB_* support bits),
//! `:643-651` (OSC_PCI_* support), `:653-669` (OSC_PCI_* control,
//! DPC = 0x80). Decode name tables: `pci_root.c:123-140` verbatim.
//! UUIDs: `bus.c:457` (`0811B06E-4A27-44F9-8D60-3CBBC22E7B48`) and
//! `pci_root.c:203` (`33DB4D5B-1FF7-401C-9657-7441C03DD766`).
//!
//! Object semantics follow ACPICA exactly: `acpi_eval_osc` passes the
//! capability buffer as Arg3 BY VALUE (the method mutates a copy);
//! the error check compares the returned DWORD against the INPUT
//! capbuf (so the caller's QUERY_ENABLE flag stays visible while the
//! method's CDW1 carries error bits). `acpi_osc_handshake` then
//! intersects capbuf with the returned ACK bits (bus.c:364-369)
//! before the direct (non-query) second evaluation.
//!
//! no_std; fixed capacity; no unsafe; no allocation.

use super::aml::Namespace;
use super::exec::{self, ArgVal, Val};

// ---- include/linux/acpi.h:600-616 (DWORD layout + DWORD1 bits).
pub const OSC_PCI_CAPABILITY_DWORDS: usize = 3;
pub const OSC_QUERY_DWORD: usize = 0;
pub const OSC_SUPPORT_DWORD: usize = 1;
pub const OSC_CONTROL_DWORD: usize = 2;
pub const OSC_QUERY_ENABLE: u32 = 0x0000_0001;
pub const OSC_REQUEST_ERROR: u32 = 0x0000_0002;
pub const OSC_INVALID_UUID_ERROR: u32 = 0x0000_0004;
pub const OSC_INVALID_REVISION_ERROR: u32 = 0x0000_0008;
pub const OSC_CAPABILITIES_MASK_ERROR: u32 = 0x0000_0010;
/// bus.c:181-184 OSC_ERROR_MASK.
pub const OSC_ERROR_MASK: u32 = OSC_REQUEST_ERROR
    | OSC_INVALID_UUID_ERROR
    | OSC_INVALID_REVISION_ERROR
    | OSC_CAPABILITIES_MASK_ERROR;

// ---- include/linux/acpi.h:618-641 (OSC_SB_* support bits).
pub const OSC_SB_PAD_SUPPORT: u32 = 0x0000_0001;
pub const OSC_SB_PPC_OST_SUPPORT: u32 = 0x0000_0002;
pub const OSC_SB_PR3_SUPPORT: u32 = 0x0000_0004;
pub const OSC_SB_HOTPLUG_OST_SUPPORT: u32 = 0x0000_0008;
pub const OSC_SB_APEI_SUPPORT: u32 = 0x0000_0010;
pub const OSC_SB_CPC_SUPPORT: u32 = 0x0000_0020;
pub const OSC_SB_CPCV2_SUPPORT: u32 = 0x0000_0040;
pub const OSC_SB_PCLPI_SUPPORT: u32 = 0x0000_0080;
pub const OSC_SB_OSLPI_SUPPORT: u32 = 0x0000_0100;
pub const OSC_SB_FAST_THERMAL_SAMPLING_SUPPORT: u32 = 0x0000_0200;
pub const OSC_SB_OVER_16_PSTATES_SUPPORT: u32 = 0x0000_0400;
pub const OSC_SB_GED_SUPPORT: u32 = 0x0000_0800;
pub const OSC_SB_CPC_DIVERSE_HIGH_SUPPORT: u32 = 0x0000_1000;
pub const OSC_SB_IRQ_RESOURCE_SOURCE_SUPPORT: u32 = 0x0000_2000;
pub const OSC_SB_CPC_FLEXIBLE_ADR_SPACE: u32 = 0x0000_4000;
pub const OSC_SB_GENERIC_INITIATOR_SUPPORT: u32 = 0x0002_0000;
pub const OSC_SB_NATIVE_USB4_SUPPORT: u32 = 0x0004_0000;
pub const OSC_SB_BATTERY_CHARGE_LIMITING_SUPPORT: u32 = 0x0008_0000;
pub const OSC_SB_PRM_SUPPORT: u32 = 0x0020_0000;
pub const OSC_SB_FFH_OPR_SUPPORT: u32 = 0x0040_0000;

// ---- include/linux/acpi.h:643-651 (OSC_PCI_* support bits).
pub const OSC_PCI_EXT_CONFIG_SUPPORT: u32 = 0x0000_0001;
pub const OSC_PCI_ASPM_SUPPORT: u32 = 0x0000_0002;
pub const OSC_PCI_CLOCK_PM_SUPPORT: u32 = 0x0000_0004;
pub const OSC_PCI_SEGMENT_GROUPS_SUPPORT: u32 = 0x0000_0008;
pub const OSC_PCI_MSI_SUPPORT: u32 = 0x0000_0010;
pub const OSC_PCI_EDR_SUPPORT: u32 = 0x0000_0080;
pub const OSC_PCI_HPX_TYPE_3_SUPPORT: u32 = 0x0000_0100;

// ---- include/linux/acpi.h:653-669 (OSC_PCI_* control bits).
pub const OSC_PCI_EXPRESS_NATIVE_HP_CONTROL: u32 = 0x0000_0001;
pub const OSC_PCI_SHPC_NATIVE_HP_CONTROL: u32 = 0x0000_0002;
pub const OSC_PCI_EXPRESS_PME_CONTROL: u32 = 0x0000_0004;
pub const OSC_PCI_EXPRESS_AER_CONTROL: u32 = 0x0000_0008;
pub const OSC_PCI_EXPRESS_CAPABILITY_CONTROL: u32 = 0x0000_0010;
pub const OSC_PCI_EXPRESS_LTR_CONTROL: u32 = 0x0000_0020;
pub const OSC_PCI_EXPRESS_DPC_CONTROL: u32 = 0x0000_0080;

/// The two negotiation UUIDs (bus.c:457, pci_root.c:203).
pub const SB_OSC_UUID: &str = "0811B06E-4A27-44F9-8D60-3CBBC22E7B48";
pub const PCI_OSC_UUID: &str = "33DB4D5B-1FF7-401C-9657-7441C03DD766";

/// `pci_osc_bit_struct` (pci_root.c:117-121) with the verbatim decode
/// tables (:123-131 support, :134-140 control) used by
/// `decode_osc_bits` (:163-177, `"_OSC: %s [%s]\n"` — the payload
/// renderer joins names with single spaces, exactly as the upstream
/// `scnprintf("%s%s", len ? " " : "", desc)` loop).
#[derive(Clone, Copy)]
pub struct OscBit {
    pub bit: u32,
    pub name: &'static str,
}

pub const PCI_OSC_SUPPORT_BITS: &[OscBit] = &[
    OscBit {
        bit: OSC_PCI_EXT_CONFIG_SUPPORT,
        name: "ExtendedConfig",
    },
    OscBit {
        bit: OSC_PCI_ASPM_SUPPORT,
        name: "ASPM",
    },
    OscBit {
        bit: OSC_PCI_CLOCK_PM_SUPPORT,
        name: "ClockPM",
    },
    OscBit {
        bit: OSC_PCI_SEGMENT_GROUPS_SUPPORT,
        name: "Segments",
    },
    OscBit {
        bit: OSC_PCI_MSI_SUPPORT,
        name: "MSI",
    },
    OscBit {
        bit: OSC_PCI_EDR_SUPPORT,
        name: "EDR",
    },
    OscBit {
        bit: OSC_PCI_HPX_TYPE_3_SUPPORT,
        name: "HPX-Type3",
    },
];

pub const PCI_OSC_CONTROL_BITS: &[OscBit] = &[
    OscBit {
        bit: OSC_PCI_EXPRESS_NATIVE_HP_CONTROL,
        name: "PCIeHotplug",
    },
    OscBit {
        bit: OSC_PCI_SHPC_NATIVE_HP_CONTROL,
        name: "SHPCHotplug",
    },
    OscBit {
        bit: OSC_PCI_EXPRESS_PME_CONTROL,
        name: "PME",
    },
    OscBit {
        bit: OSC_PCI_EXPRESS_AER_CONTROL,
        name: "AER",
    },
    OscBit {
        bit: OSC_PCI_EXPRESS_CAPABILITY_CONTROL,
        name: "PCIeCapability",
    },
    OscBit {
        bit: OSC_PCI_EXPRESS_LTR_CONTROL,
        name: "LTR",
    },
    OscBit {
        bit: OSC_PCI_EXPRESS_DPC_CONTROL,
        name: "DPC",
    },
];

/// `decode_osc_bits` name selection (table order; the renderer adds
/// the separators).
pub fn decode_names(word: u32, table: &[OscBit], out: &mut [&'static str; 8]) -> usize {
    let mut n = 0usize;
    for e in table {
        if word & e.bit != 0 {
            if n == out.len() {
                break;
            }
            out[n] = e.name;
            n += 1;
        }
    }
    n
}

/// Negotiation failures, ACPICA-status-shaped (the baseline maps each
/// to a distinct `acpi_status`; here the payload only distinguishes
/// "the handshake failed" for its era sentinels).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OscErr {
    /// acpi_eval_osc: evaluation failed / bad return buffer
    /// (AE_ERROR after -ENODATA, bus.c:256-270).
    EvalFailed,
    /// The handle's `_OSC` object is missing (the acpi_evaluate_object
    /// AE_NOT_FOUND path — the q35 `\_SB` case).
    NoMethod,
    /// acpi_osc_error_check / the PCI control-set legs said AE_ERROR
    /// or AE_SUPPORT (bus.c:271-278, pci_root.c:402-406).
    Denied,
}

type OscRes<T> = core::result::Result<T, OscErr>;

fn rd_dword(b: &[u8], idx: usize) -> u32 {
    u32::from_le_bytes([b[idx * 4], b[idx * 4 + 1], b[idx * 4 + 2], b[idx * 4 + 3]])
}

fn wr_dword(b: &mut [u8], idx: usize, v: u32) {
    b[idx * 4..idx * 4 + 4].copy_from_slice(&v.to_le_bytes());
}

/// `guid_parse` (lib/uuid.c, uuid_le layout == QEMU
/// `aml_touuid`'s mixed-endian byte order, verified against
/// `hw/acpi/aml-build.c` field offsets): the first three fields are
/// little-endian, the last two big-endian-order pairs.
pub fn guid_le(s: &str) -> Option<[u8; 16]> {
    let b = s.as_bytes();
    if b.len() != 36 || b[8] != b'-' || b[13] != b'-' || b[18] != b'-' || b[23] != b'-' {
        return None;
    }
    let hex = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let byte = |p: usize| -> Option<u8> { Some(hex(b[p])? << 4 | hex(b[p + 1])?) };
    let mut g = [0u8; 16];
    // data1 (4 bytes) LE: bytes 3..0 at string 6,4,2,0.
    g[0] = byte(6)?;
    g[1] = byte(4)?;
    g[2] = byte(2)?;
    g[3] = byte(0)?;
    // data2 (2) LE, data3 (2) LE.
    g[4] = byte(11)?;
    g[5] = byte(9)?;
    g[6] = byte(16)?;
    g[7] = byte(14)?;
    // data4[8]: string order, skipping the dash at 23 (QEMU
    // aml_touuid offsets 19,21 then 24,26,28,30,32,34).
    for (k, p) in [19usize, 21, 24, 26, 28, 30, 32, 34].iter().enumerate() {
        g[8 + k] = byte(*p)?;
    }
    Some(g)
}

/// `acpi_eval_osc` (bus.c:199-238): in_params [guid Buffer(16), rev,
/// n-dwords, cap Buffer], evaluate `_OSC` at `path`, and validate the
/// returned Buffer (type + exact length). The method's mutations land
/// on `ret` (the copy-in object); `cap` is never aliased.
fn eval_osc(
    ns: &Namespace<'_>,
    path: &str,
    guid: &[u8; 16],
    rev: u64,
    cap: &[u8],
    ret: &mut [u8],
) -> OscRes<()> {
    if cap.len() < 8 || ret.len() < cap.len() || !cap.len().is_multiple_of(4) {
        return Err(OscErr::EvalFailed); // acpi_run_osc's AE_BAD_PARAMETER guard
    }
    let m = ns.find(path).ok_or(OscErr::NoMethod)?; // acpi_evaluate_object AE_NOT_FOUND
    let (flags, _) = m.method().ok_or(OscErr::EvalFailed)?;
    if flags & 7 != 4 {
        return Err(OscErr::EvalFailed); // _OSC is a 4-arg method
    }
    ret[..cap.len()].copy_from_slice(cap); // ACPICA buffer arg copy-in
    let mut g = *guid;
    let mut args = [
        ArgVal::Buf(&mut g[..]),
        ArgVal::Int(rev),
        ArgVal::Int((cap.len() / 4) as u64),
        ArgVal::Buf(&mut ret[..cap.len()]),
    ];
    let out = exec::eval_method(m, &mut args).map_err(|_| OscErr::EvalFailed)?;
    // The template returns Arg3; acpi_eval_osc checks
    // `out_obj->type == ACPI_TYPE_BUFFER && buffer.length ==
    // cap->length` — our ArgVal slot carries the exact length.
    match out {
        Val::ArgBuf(3) => {}
        _ => return Err(OscErr::EvalFailed),
    }
    Ok(())
}

/// `acpi_osc_error_check` (bus.c:241-279): defined error bits only;
/// the "capabilities masked" bit is informational while
/// OSC_QUERY_ENABLE is set (unacknowledged features are expected in
/// a query); INVALID_UUID always fails.
pub fn osc_error_check(cap: &[u8], ret: &[u8]) -> bool {
    let cdq = rd_dword(cap, OSC_QUERY_DWORD);
    let mut errors = rd_dword(ret, OSC_QUERY_DWORD) & OSC_ERROR_MASK;
    if cdq & OSC_QUERY_ENABLE != 0 {
        errors &= !OSC_CAPABILITIES_MASK_ERROR;
    }
    if errors == 0 {
        return false;
    }
    let mut fail = cdq & OSC_QUERY_ENABLE != 0;
    if errors & OSC_INVALID_UUID_ERROR != 0 {
        fail = true;
    }
    fail
}

/// `acpi_osc_handshake` (bus.c:328-420): QUERY evaluation, ACK
/// intersection (capbuf[i] &= retbuf[i]), then the direct (query
/// clear) second evaluation when any feature was acknowledged. On
/// success `cap` carries the acknowledged feature mask; a returned
/// `Ok(true)` flags the unexpected-error diagnostic leg (bus.c:411-
/// 416 — upstream still SUCCEEDS there, only printing the two
/// `acpi_handle_err` lines; the payload renders/era-gates them).
pub fn osc_handshake(
    ns: &Namespace<'_>,
    path: &str,
    uuid: &str,
    rev: u64,
    cap: &mut [u8],
) -> OscRes<bool> {
    if cap.len() < 8 || !cap.len().is_multiple_of(4) {
        return Err(OscErr::EvalFailed); // -EINVAL
    }
    let guid = guid_le(uuid).ok_or(OscErr::EvalFailed)?;
    wr_dword(cap, OSC_QUERY_DWORD, OSC_QUERY_ENABLE);
    let n = cap.len() / 4;
    let mut ret = [0u8; 16];
    eval_osc(ns, path, &guid, rev, cap, &mut ret)?;
    if osc_error_check(cap, &ret) {
        return Err(OscErr::Denied); // ret = -ENODATA
    }
    let mut test = 0u32;
    for i in (OSC_QUERY_DWORD + 1)..n {
        let r = rd_dword(&ret, i);
        let c = rd_dword(cap, i) & r;
        wr_dword(cap, i, c);
        wr_dword(&mut ret, i, 0); // bus.c:368 clears the return buffer
        test |= c;
    }
    if test == 0 {
        return Ok(false); // nothing acknowledged: capbuf is all zeros
    }
    wr_dword(cap, OSC_QUERY_DWORD, 0);
    let mut ret2 = [0u8; 16];
    eval_osc(ns, path, &guid, rev, cap, &mut ret2).map_err(|_| OscErr::EvalFailed)?;
    for i in (OSC_QUERY_DWORD + 1)..n {
        let _ = rd_dword(cap, i) & !rd_dword(&ret2, i); // `test` for the complaint leg
        let r = rd_dword(&ret2, i);
        let c = rd_dword(cap, i) & r;
        wr_dword(cap, i, c);
    }
    let errors = rd_dword(&ret2, OSC_QUERY_DWORD) & OSC_ERROR_MASK;
    Ok(errors != 0)
}

/// `acpi_pci_root.osc_support_set`/`osc_control_set` (the granted
/// state carried across calls).
#[derive(Clone, Copy, Default)]
pub struct PciRootOsc {
    pub support_set: u32,
    pub control_set: u32,
}

/// Events the host-bridge leg emits for the golden stream (each maps
/// to a `decode_osc_*` print in `negotiate_os_control` /
/// `acpi_pci_osc_control_set`; the payload renders
/// `"_OSC: <msg> [<names>]"` with the tables above).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OscEvent {
    /// `decode_osc_control(root, "platform does not support",
    /// pci_missing)` (pci_root.c:387-388).
    PlatformDoesNotSupport(u32),
    /// `decode_osc_control(root, "not requesting control; platform
    /// does not support", req & ~ctrl)` (pci_root.c:402-404).
    NotRequestingControl(u32),
}

/// `acpi_pci_query_osc` (pci_root.c:243-284, non-CXL legs only —
/// `is_cxl(root)` is false on the pinned q35 firmware; a CXL-shaped
/// call is out of model upstream at `root->bridge_type`) + the
/// query loop, req gate and final set of
/// `acpi_pci_osc_control_set` (pci_root.c:345-422).
///
/// Returns the new granted control mask (the value
/// `negotiate_os_control` prints as "OS now controls" and
/// `acpi_pci_root_create` decodes into the host-bridge `native_*`
/// bits).
pub fn pci_osc_control_set(
    ns: &Namespace<'_>,
    osc_path: &str,
    root: &mut PciRootOsc,
    support: u32,
    mask_in: u32,
    ev: &mut dyn FnMut(OscEvent),
) -> OscRes<u32> {
    // acpi_pci_find_root is the payload's already-pinned root bridge
    // (the caller resolved `osc_path` from the same `_HID` match).
    let req = OSC_PCI_EXPRESS_CAPABILITY_CONTROL;
    let guid = guid_le(PCI_OSC_UUID).ok_or(OscErr::EvalFailed)?;
    let mut ctrl = mask_in;
    let mut mask = mask_in | root.control_set;
    let mut ret = [0u8; 16];

    // "Need to check the available controls bits before requesting
    // them." — the do-while query loop.
    loop {
        let support_all = support | root.support_set;
        let mut cap = [0u8; OSC_PCI_CAPABILITY_DWORDS * 4];
        wr_dword(&mut cap, OSC_QUERY_DWORD, OSC_QUERY_ENABLE);
        wr_dword(&mut cap, OSC_SUPPORT_DWORD, support_all);
        wr_dword(&mut cap, OSC_CONTROL_DWORD, mask | root.control_set);
        eval_osc(ns, osc_path, &guid, 1, &cap, &mut ret)?;
        if osc_error_check(&cap, &ret) {
            return Err(OscErr::Denied);
        }
        root.support_set = support_all;
        mask = rd_dword(&ret, OSC_CONTROL_DWORD);
        if ctrl == mask {
            break;
        }
        let missing = ctrl & !mask;
        if missing != 0 {
            ev(OscEvent::PlatformDoesNotSupport(missing));
        }
        ctrl = mask;
        if mask == 0 {
            break; // `while (*mask)` (CXL mask is 0 in this leg)
        }
    }

    // "No need to request _OSC if the control was already granted."
    if root.control_set & ctrl == ctrl {
        return Ok(ctrl);
    }
    if ctrl & req != req {
        ev(OscEvent::NotRequestingControl(req & !ctrl));
        return Err(OscErr::Denied); // AE_SUPPORT
    }

    // The direct (non-query) request.
    let mut cap = [0u8; OSC_PCI_CAPABILITY_DWORDS * 4];
    wr_dword(&mut cap, OSC_QUERY_DWORD, 0);
    wr_dword(&mut cap, OSC_SUPPORT_DWORD, root.support_set);
    wr_dword(&mut cap, OSC_CONTROL_DWORD, ctrl);
    eval_osc(ns, osc_path, &guid, 1, &cap, &mut ret)?;
    if osc_error_check(&cap, &ret) {
        return Err(OscErr::Denied);
    }
    let granted = rd_dword(&ret, OSC_CONTROL_DWORD);
    root.control_set = granted;
    Ok(granted)
}
