//! `drivers/acpi/acpica/hwxface.c` — the sleep-type-data accessor
//! `acpi_get_sleep_type_data` (hwxface.c:335-444), F.13c's slice of
//! the file. The module's other upstream siblings (`acpi_reset`
//! :31-72, `acpi_read`/`acpi_write` :74-296) belong to the reboot
//! and sleep-ENTRY runtimes: NO boot caller exists in the pinned
//! configuration, so they are explicitly out of model (recorded,
//! not stubbed — nothing here pretends to provide them).

use crate::{AResult, AStatus};
use acpi_parse::aml::{Elem, Namespace};

/// `acpi_gbl_sleep_state_names` (utglobal.c:25-33): the `\_Sx_`
/// root namestrings indexed by `ACPI_STATE_Sx`
/// (`ACPI_S_STATES_MAX` = `ACPI_STATE_S5` = 5, actypes.h:587-588).
/// The payload's flat namespace records root-scope paths WITHOUT
/// the leading backslash, so these lookup keys drop the `\` — the
/// `acpi_ns_evaluate` root lookup is the same node either way.
pub const SLEEP_STATE_NAMES: [&str; ACPI_S_STATE_COUNT] =
    ["_S0_", "_S1_", "_S2_", "_S3_", "_S4_", "_S5_"];

/// `ACPI_S_STATE_COUNT` (actypes.h:588).
pub const ACPI_S_STATE_COUNT: usize = 6;

/// `acpi_get_sleep_type_data` (hwxface.c:335-444) over the LIVE
/// flat namespace. C calls `acpi_ns_evaluate` on a NAME object,
/// which returns the stored object without executing anything —
/// the flat-namespace entry IS that object, so no interpreter is
/// involved on this path.
///
/// `Ok((slp_type_a, slp_type_b))` only for a valid `\_Sx_`
/// Package; the error codes mirror C and every caller treats ALL
/// failures as "state not supported" (`acpi_sleep_state_supported`
/// sleep.c:87-95 just tests `ACPI_SUCCESS`):
/// - `BadParameter`: `sleep_state > ACPI_S_STATES_MAX`
///   (hwxface.c:343-345; the sleep-init loops never reach it —
///   tripwire).
/// - `NotExist`: AE_NOT_FOUND — `\_Sx_` absent. C: "The _Sx states
///   are optional, ignore NOT_FOUND" (:366-372) — the status is
///   still RETURNED (the cleanup falls through to
///   `return_ACPI_STATUS(status)`), so the caller sees failure.
/// - `Limit`: `AE_AML_PACKAGE_LIMIT` — package count 0 (:401-404).
/// - `OperandType`: `AE_AML_OPERAND_TYPE` — the object is not a
///   Package (:385-391), or element[0] (count 1) / elements[0..2]
///   (count >= 2) is not an Integer (:406-427). C pairs each with
///   an ACPI_ERROR/ACPI_EXCEPTION debug print (not golden stream).
/// - `OutOfModel`: an element term the namespace parser accepted
///   but the data-object decoder rejects — impossible post-load
///   (same decoder, same bytes); the payload fail-louds on it.
///
/// Single-DWORD form (count 1): `a = (u8)value`,
/// `b = (u8)(value >> 8)` (hwxface.c:406-415); dual form (count
/// 2/default): `a = (u8)elements[0]`, `b = (u8)elements[1]`
/// (:417-432).
pub fn get_sleep_type_data(state: u8, ns: &Namespace<'_>, dsdt_rev: u8) -> AResult<(u8, u8)> {
    let Some(name) = SLEEP_STATE_NAMES.get(state as usize) else {
        return Err(AStatus::BadParameter);
    };
    let entry = ns.find(name).ok_or(AStatus::NotExist)?;

    // "Return object must be of type Package" (hwxface.c:385-391).
    let pkg = entry.pkg().ok_or(AStatus::OperandType)?;
    let count = pkg.len();
    if count == 0 {
        return Err(AStatus::Limit);
    }

    // Element decode: Int(u64) covers Zero/One/ByteData/WordData/
    // DWordData/QWordData/VarInteger (aml.rs read_data_object);
    // AML `Zero` elements are Integer objects in C too, so they
    // PASS the ACPI_TYPE_INTEGER gate.
    let mut ints = pkg.elements(dsdt_rev).map(|r| match r {
        Ok(Elem::Int(v)) => Ok(v),
        Ok(_) => Err(AStatus::OperandType),
        Err(_) => Err(AStatus::OutOfModel),
    });
    let e0 = ints.next().ok_or(AStatus::OperandType)??;
    if count == 1 {
        return Ok((e0 as u8, (e0 >> 8) as u8));
    }
    let e1 = ints.next().ok_or(AStatus::OperandType)??;
    Ok((e0 as u8, e1 as u8))
}
