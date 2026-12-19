//! GPE initialization from the FADT + the `_Lxx/_Exx` method
//! association — `drivers/acpi/acpica/evgpeinit.c`
//! (`acpi_ev_gpe_initialize`, `acpi_ev_match_gpe_method`) and the
//! `uthex.c` hex decoder, pinned v7.3.9.
//!
//! The namespace walk itself (`acpi_ns_walk_namespace`
//! ACPI_TYPE_METHOD, ROOT scope, no unlock) is the payload's live
//! AML namespace; this module owns the MATCH semantics — and per
//! the pinned source C never restricts the walk to `\_GPE` scope
//! (evgpeblk.c:377-380 walks from `gpe_device` == the FADT pseudo
//! device == root for FADT blocks): any 4-char METHOD name
//! `_Lxx`/`_Exx` anywhere in the namespace is examined.

use crate::evgpe::{
    self, gpe_dispatch_type, CreateGpeBlock, GpeState, ACPI_GPE_DISPATCH_HANDLER,
    ACPI_GPE_DISPATCH_MASK, ACPI_GPE_DISPATCH_METHOD, ACPI_GPE_DISPATCH_RAW_HANDLER,
    ACPI_GPE_EDGE_TRIGGERED, ACPI_GPE_LEVEL_TRIGGERED, ACPI_GPE_XRUPT_TYPE_MASK,
};
use crate::hw::AcpiIo;
use crate::AResult;

/// `acpi_ut_ascii_to_hex_byte` (uthex.c:58-73) +
/// `acpi_ut_ascii_char_to_hex` (:86-100): `isxdigit` gate —
/// `0-9`, `A-F` AND `a-f` all decode.
pub fn ascii_to_hex_byte(two: [u8; 2]) -> Option<u8> {
    let nib = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'A'..=b'F' => Some(c - 0x37),
            b'a'..=b'f' => Some(c - 0x57),
            _ => None,
        }
    };
    let hi = nib(two[0])?;
    let lo = nib(two[1])?;
    Some((hi << 4) | lo)
}

/// The per-method outcome of `acpi_ev_match_gpe_method`
/// (evgpeinit.c:313-421). C returns AE_OK in EVERY case (the walk
/// continues); the variants exist so the ERROR leg (both `_Lxx` and
/// `_Exx` for one GPE) is observable at the seams, never silent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MatchOutcome {
    /// Not a `_`/`_L|E`/hex name, or a GPE number outside this
    /// block ("it may be valid for a different GPE block").
    Ignored,
    /// A HANDLER/RAW-handler GPE: the method is ignored (C's
    /// `ACPI_GPE_DISPATCH_HANDLER` skip).
    HandlerInstalled,
    /// Method already associated: ignored, but the type differed —
    /// C's `ACPI_ERROR "For GPE 0x%.2X, found both _L%2.2X and
    /// _E%2.2X methods"` leg.
    TypeMismatchError,
    /// Registered: the GPE was DISABLE-ed in hardware (defensive,
    /// "in case it's been enabled already") and got
    /// `DISPATCH_METHOD | type` + the method identity.
    Registered,
}

/// `acpi_ev_match_gpe_method` for one 4-char nameseg.
pub fn match_gpe_method(
    io: &mut dyn AcpiIo,
    st: &mut GpeState,
    block: usize,
    name: &[u8; 4],
) -> AResult<MatchOutcome> {
    // (1)+(2) the walk visits only ACPI_TYPE_METHOD objects; the
    // name must begin with '_'.
    if name[0] != b'_' {
        return Ok(MatchOutcome::Ignored);
    }
    // (3) edge/level from the 2nd character.
    let type_flag = match name[1] {
        b'L' => ACPI_GPE_LEVEL_TRIGGERED,
        b'E' => ACPI_GPE_EDGE_TRIGGERED,
        _ => return Ok(MatchOutcome::Ignored), // "unknown GPE method type"
    };
    // (4) hex GPE number; invalid → ignore.
    let gpe_number = match ascii_to_hex_byte([name[2], name[3]]) {
        Some(n) => n as u32,
        None => return Ok(MatchOutcome::Ignored), // "Could not extract GPE number"
    };
    // Valid GPE number for THIS block? (may belong to the other).
    let evt = match evgpe::low_get_gpe_info(st, block, gpe_number) {
        Some(e) => e,
        None => return Ok(MatchOutcome::Ignored),
    };
    let flags = st.blocks[block].events[evt].flags;
    match gpe_dispatch_type(flags) {
        ACPI_GPE_DISPATCH_HANDLER | ACPI_GPE_DISPATCH_RAW_HANDLER => {
            return Ok(MatchOutcome::HandlerInstalled)
        }
        ACPI_GPE_DISPATCH_METHOD => {
            // Already a method: check the edge/level mismatch.
            if type_flag != (flags & ACPI_GPE_XRUPT_TYPE_MASK) {
                return Ok(MatchOutcome::TypeMismatchError);
            }
            return Ok(MatchOutcome::Ignored);
        }
        _ => {} // DISPATCH_NONE/NOTIFY fall through to associate
    }
    // "Disable the GPE in case it's been enabled already." —
    // acpi_hw_low_set_gpe(DISABLE); the C leg IGNORES the status
    // (void cast) — mirrored: hardware legs recorded, error not
    // propagated.
    let _ = evgpe::low_set_gpe(io, &st.blocks[block], evt, evgpe::GPE_DISABLE);

    // Store the association.
    let ev = &mut st.blocks[block].events[evt];
    ev.flags &= !ACPI_GPE_DISPATCH_MASK;
    ev.flags |= type_flag | ACPI_GPE_DISPATCH_METHOD;
    ev.has_method = true;
    ev.method_name = *name;
    Ok(MatchOutcome::Registered)
}

/// The FADT facts `acpi_ev_gpe_initialize` consumes
/// (evgpeinit.c:99-181).
pub struct FadtGpeInfo {
    pub gpe0_addr: u64,
    pub gpe0_len: u32,
    pub gpe0_space_id: u8,
    pub gpe1_addr: u64,
    pub gpe1_len: u32,
    pub gpe1_base: u8,
    pub gpe1_space_id: u8,
    pub sci_interrupt: u32,
    pub osi_win_xp: bool,
}

/// The `acpi_ev_gpe_initialize` outcome (per-block create results
/// in C order: GPE0 then GPE1).
pub struct GpeInit {
    /// register_count0 + register_count1 as C computes them.
    pub register_count: [usize; 2],
    /// Slot index of the created block (evgpeblk returned a block).
    pub created: [Option<usize>; 2],
    /// The method-walk registration counts per create.
    pub matched: [usize; 2],
    /// GPE1 skipped by the overlap ERROR leg (evgpeinit.c:140-149).
    pub gpe1_overlap_error: bool,
    /// "Could not create GPE Block N" exception legs (C continues
    /// past them).
    pub create_error: [bool; 2],
}

/// `acpi_ev_gpe_initialize` (evgpeinit.c:56-183): FADT-driven
/// GPE-block creation. `methods` is the root-scope METHOD nameseg
/// list the create's internal walk consumes (see
/// [`crate::evgpe::create_gpe_block`]).
pub fn create_fadt_gpe_blocks(
    io: &mut dyn AcpiIo,
    st: &mut GpeState,
    f: &FadtGpeInfo,
    methods: &[&[u8; 4]],
) -> GpeInit {
    let mut out = GpeInit {
        register_count: [0; 2],
        created: [None; 2],
        matched: [0; 2],
        gpe1_overlap_error: false,
        create_error: [false; 2],
    };
    let mut gpe_number_max = 0usize; // C's running max only from block 0

    if f.gpe0_len != 0 && f.gpe0_addr != 0 {
        out.register_count[0] = (f.gpe0_len / 2) as usize;
        gpe_number_max = out.register_count[0] * evgpe::ACPI_GPE_REGISTER_WIDTH - 1;
        match evgpe::create_gpe_block(
            io,
            st,
            &CreateGpeBlock {
                address: f.gpe0_addr,
                space_id: f.gpe0_space_id,
                register_count: out.register_count[0],
                gpe_block_base_number: 0,
                interrupt_number: f.sci_interrupt,
                osi_win_xp: f.osi_win_xp,
                methods,
            },
        ) {
            Ok(Some(c)) => {
                out.created[0] = Some(c.block);
                out.matched[0] = c.matched_methods;
            }
            Ok(None) => unreachable!("register_count != 0"),
            Err(_) => out.create_error[0] = true, // "Could not create GPE Block 0"
        }
    }

    if f.gpe1_len != 0 && f.gpe1_addr != 0 {
        let rc1 = (f.gpe1_len / 2) as usize;
        if out.register_count[0] != 0 && gpe_number_max >= f.gpe1_base as usize {
            // "GPE0 block (GPE 0 to %u) overlaps the GPE1 block …
            // - Ignoring GPE1"
            out.gpe1_overlap_error = true;
        } else {
            out.register_count[1] = rc1;
            match evgpe::create_gpe_block(
                io,
                st,
                &CreateGpeBlock {
                    address: f.gpe1_addr,
                    space_id: f.gpe1_space_id,
                    register_count: out.register_count[1],
                    gpe_block_base_number: f.gpe1_base as u16,
                    interrupt_number: f.sci_interrupt,
                    osi_win_xp: f.osi_win_xp,
                    methods,
                },
            ) {
                Ok(Some(c)) => {
                    out.created[1] = Some(c.block);
                    out.matched[1] = c.matched_methods;
                }
                Ok(None) => unreachable!("register_count != 0"),
                Err(_) => out.create_error[1] = true,
            }
        }
    }
    out
}
