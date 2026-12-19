//! AML method evaluation — the `acpi_ps_parse_aml` / `acpi_ds_exec_*`
//! / `acpi_ex_store` / `acpi_ex_read/write_data_from_field` legs,
//! scoped to the opcode set the pinned VM's DSDT exercises through its
//! `_OSC` methods (QEMU `hw/i386/acpi-build.c::build_q35_osc_method`
//! compiled by the QEMU AmlBuilder).
//!
//! This is a REAL interpreter over the parsed method body bytes: the
//! live `_OSC` Method object from `aml::Namespace` is executed
//! term-by-term; the capability buffer is mutated through AML
//! `CreateDWordField`/`Store`/`And`/`Or` field writes exactly like the
//! baseline interpreter — with ACPICA's object semantics preserved:
//! `acpi_evaluate_object` copies buffer ARGUMENTS in, the method
//! mutates the copy, and `Return(Arg3)` hands it back as a fresh
//! buffer object (so `osc.rs` passes a copy and reads back a copy;
//! the caller's own array is never aliased, mirroring
//! `acpi_eval_osc`'s separate input `cap` vs `out_obj`).
//!
//! Opcode coverage (line-verified against the template; encodings
//! from `drivers/acpi/acpica/amlcode.h`):
//!
//! - `CreateDWordField 0x8A` (source TermArg, ByteOffset TermArg,
//!   TargetName): superoperator with fixed 32-bit width; the other
//!   Create*Field opcodes (0x8B-0x8D, 0x8F, 0x5B13) are explicit
//!   out-of-model (`AmlBadOpcode`).
//! - `If 0xA0` / `Else 0xA1` (PkgLength-scoped TermList; Else is the
//!   sibling term following the If package).
//! - `Store 0x70`, `And 0x7B`, `Or 0x7D` (TermArg TermArg Target);
//!   `LEqual 0x93` (buffer-vs-buffer compare, else integer compare;
//!   mixed classes are `AE_AML_OPERAND_TYPE` = `AmlOperandType`,
//!   never a silent false), `LNot 0x92`.
//! - `Return 0xA4`: the first executed Return unwinds; a method that
//!   falls off the end is `AmlNoReturnValue`
//!   (AE_AML_NO_RETURN_VALUE).
//! - Data objects: Zero 0x00 One 0x01 Ones 0xFF ByteConst 0x0A
//!   WordConst 0x0B DWordConst 0x0C QWordConst 0x0E, inline
//!   `Buffer 0x11` (this is how the QEMU AmlBuilder encodes its
//!   `aml_touuid()` — a pre-encoded mixed-endian 16-byte Buffer, NOT
//!   the ToUUID opcode; live fact from `hw/acpi/aml-build.c::
//!   aml_touuid` + `build_buffer`: `0x11 PkgLength ByteData-size
//!   data`).
//! - LocalVar 0x60-0x67 / ArgVar 0x68-0x6F / single-NameSeg
//!   references (the `CDW1..CDW3` field aliases `CreateDWordField`
//!   creates in the method's local scope).
//!
//! Explicitly out of the evaluated set (fail loud, never silent):
//! While/Break, Region/Field access, Package operations, method
//! calls, multi-segment/absolute name references, Store of a Buffer
//! onto a Local (ACPICA deep-copies buffer CONTENTS there; the
//! `_OSC` opcode set never stores buffers, so no allocation exists
//! for it — `AmlOperandType`), arithmetic beyond And/Or/LEqual/LNot
//! (the template's ≤0xFFFF integer constants make u64 arithmetic
//! exact; wider ops would need ACPICA's truncation semantics).
//!
//! no_std; fixed capacity; no unsafe; no allocation.

use super::aml::{self, NsEntry};
use super::{AcpiErr, AcpiResult};

/// One input object passed to `eval_method` (the
/// `acpi_evaluate_object` `union acpi_object in_params` family:
/// Integer | Buffer — the only types the `_OSC` callers pass).
///
/// Buffers are `&mut` because the interpreter treats the argument
/// slot AS the AML buffer object; `osc.rs` hands in a copy of the
/// caller's capability buffer (ACPICA argument copy-in), so the
/// mutation lands only on the copy.
pub enum ArgVal<'a> {
    Int(u64),
    Buf(&'a mut [u8]),
}

/// An interpreter value. Copy by design: caller buffers stay INDEXED
/// (`ArgBuf`/`Field` carry the arg slot, resolved through `args` at
/// use time), so locals never borrow and the frame is
/// allocator-free. `ConstBuf` borrows the AML image (inline Buffer
/// data objects live in the method body bytes).
#[derive(Clone, Copy)]
pub enum Val<'a> {
    Int(u64),
    /// Reference to caller buffer argument `i`.
    ArgBuf(u8),
    /// AML BufferField over caller buffer `i` (`CreateDWordField`:
    /// byte offset + bit width).
    Field {
        arg: u8,
        off: u32,
        width: u8,
    },
    /// Inline `Buffer` data object borrowing the AML image.
    ConstBuf(&'a [u8]),
}

/// Target operand of Store/And/Or/TargetName: ACPICA parses
/// NameString | LocalVar | ArgVar; NullName 0x00 discards.
#[derive(Clone, Copy)]
enum Target {
    Name([u8; 4]),
    Local(usize),
}

/// Named local objects created by CreateDWordField inside ONE method
/// invocation (ACPICA method-scope BufferField objects). The pinned
/// `_OSC` templates create at most CDW1..CDW3; 8 slots bound the
/// fail-loud capacity.
const DYN_NAMES: usize = 8;

struct Frame<'a> {
    locals: [Option<Val<'a>>; 8],
    names: [Option<([u8; 4], Val<'a>)>; DYN_NAMES],
}

impl<'a> Frame<'a> {
    fn new() -> Self {
        Frame {
            locals: [None; 8],
            names: [None; DYN_NAMES],
        }
    }

    fn bind(&mut self, seg: [u8; 4], v: Val<'a>) -> AcpiResult<()> {
        for slot in self.names.iter_mut() {
            if slot.is_none() {
                *slot = Some((seg, v));
                return Ok(());
            }
        }
        Err(AcpiErr::AmlPackageLimit) // name-scope capacity
    }

    fn lookup(&self, seg: &[u8; 4]) -> Option<Val<'a>> {
        self.names
            .iter()
            .flatten()
            .find(|(s, _)| s == seg)
            .map(|(_, v)| *v)
    }
}

fn arg_buf<'x>(args: &'x mut [ArgVal<'_>], arg: u8) -> AcpiResult<&'x mut [u8]> {
    match args.get_mut(arg as usize).ok_or(AcpiErr::AmlOperandType)? {
        ArgVal::Buf(b) => Ok(b),
        ArgVal::Int(_) => Err(AcpiErr::AmlOperandType),
    }
}

/// `acpi_ex_read_data_from_field`: little-endian extract, DWord = 4
/// bytes at byte offset `off`.
fn field_read(args: &mut [ArgVal<'_>], arg: u8, off: u32, width: u8) -> AcpiResult<u64> {
    let w = (width as usize) / 8;
    if w == 0 || w > 8 {
        return Err(AcpiErr::AmlTruncated);
    }
    let buf = arg_buf(args, arg)?;
    let o = off as usize;
    if o + w > buf.len() {
        return Err(AcpiErr::AmlTruncated); // AE_AML_BUFFER_LIMIT
    }
    let mut v = 0u64;
    for (k, b) in buf[o..o + w].iter().enumerate() {
        v |= (*b as u64) << (8 * k);
    }
    Ok(v)
}

/// `acpi_ex_write_data_to_field`: LE store of the low `width` bits.
fn field_write(args: &mut [ArgVal<'_>], arg: u8, off: u32, width: u8, val: u64) -> AcpiResult<()> {
    let w = (width as usize) / 8;
    if w == 0 || w > 8 {
        return Err(AcpiErr::AmlTruncated);
    }
    let buf = arg_buf(args, arg)?;
    let o = off as usize;
    if o + w > buf.len() {
        return Err(AcpiErr::AmlTruncated); // AE_AML_BUFFER_LIMIT
    }
    for (k, b) in buf[o..o + w].iter_mut().enumerate() {
        *b = ((val >> (8 * k)) & 0xff) as u8;
    }
    Ok(())
}

/// Resolve to integer (Buffer operands in integer context are AE
/// errors, mirroring ACPICA's implicit-conversion rejection).
fn as_int(args: &mut [ArgVal<'_>], v: Val<'_>) -> AcpiResult<u64> {
    match v {
        Val::Int(x) => Ok(x),
        Val::Field { arg, off, width } => field_read(args, arg, off, width),
        Val::ArgBuf(_) | Val::ConstBuf(_) => Err(AcpiErr::AmlOperandType),
    }
}

/// Byte length of a buffer-class value.
fn buf_len(args: &mut [ArgVal<'_>], v: Val<'_>) -> AcpiResult<usize> {
    match v {
        Val::ArgBuf(i) => Ok(arg_buf(args, i)?.len()),
        Val::ConstBuf(b) => Ok(b.len()),
        _ => Err(AcpiErr::AmlOperandType),
    }
}

/// k-th byte of a buffer-class value (byte-wise access keeps the
/// borrow checker satisfied without aliasing `args`).
fn buf_byte(args: &mut [ArgVal<'_>], v: Val<'_>, k: usize) -> AcpiResult<u8> {
    match v {
        Val::ArgBuf(i) => {
            let b = arg_buf(args, i)?;
            b.get(k).copied().ok_or(AcpiErr::AmlTruncated)
        }
        Val::ConstBuf(b) => b.get(k).copied().ok_or(AcpiErr::AmlTruncated),
        _ => Err(AcpiErr::AmlOperandType),
    }
}

/// `acpi_ex_do_logical_op` LEqual: buffers compare by
/// length-then-bytes; otherwise integers. Mixed classes are
/// `AE_AML_OPERAND_TYPE` (`AmlOperandType`) — which the run_osc leg
/// maps to AE_ERROR, never a silent mismatch.
fn lequal(args: &mut [ArgVal<'_>], a: Val<'_>, b: Val<'_>) -> AcpiResult<u64> {
    let a_buf = matches!(a, Val::ArgBuf(_) | Val::ConstBuf(_));
    let b_buf = matches!(b, Val::ArgBuf(_) | Val::ConstBuf(_));
    if a_buf != b_buf {
        return Err(AcpiErr::AmlOperandType);
    }
    if a_buf {
        if buf_len(args, a)? != buf_len(args, b)? {
            return Ok(0);
        }
        let n = buf_len(args, a)?;
        for k in 0..n {
            if buf_byte(args, a, k)? != buf_byte(args, b, k)? {
                return Ok(0);
            }
        }
        return Ok(1);
    }
    Ok(if as_int(args, a)? == as_int(args, b)? {
        1
    } else {
        0
    })
}

fn is_name_start(op: u16) -> bool {
    if op > 0xFF {
        return false;
    }
    let c = op as u8;
    c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_'
}

/// Target operand: NullName(0x00) | LocalVar | single-NameSeg
/// NameString (ArgVar targets: the templates never Store to an Arg;
/// parsing an ArgVar target is out of the evaluated set).
fn parse_target(b: &[u8], i: &mut usize) -> AcpiResult<Option<Target>> {
    if *i >= b.len() {
        return Err(AcpiErr::AmlTruncated);
    }
    let c = b[*i];
    if c == 0x00 {
        *i += 1; // NullName: result discarded
        return Ok(None);
    }
    if (0x60..=0x67).contains(&c) {
        *i += 1;
        return Ok(Some(Target::Local((c - 0x60) as usize)));
    }
    let raw = aml::namestring(b, i)?;
    let (segs, nseg, rooted, parents) = aml::name_segments(raw);
    if nseg != 1 || rooted || parents != 0 {
        return Err(AcpiErr::AmlBadName); // out of the evaluated set
    }
    Ok(Some(Target::Name(segs[0])))
}

fn target_write<'a>(
    fr: &mut Frame<'a>,
    args: &mut [ArgVal<'_>],
    t: Target,
    v: Val<'a>,
) -> AcpiResult<()> {
    match t {
        Target::Local(k) => {
            // ACPICA `Store(Field, Local)` reads the field into an
            // integer at store time (acpi_ex_store); buffer copies
            // onto locals are out of the set (no allocator).
            let v = match v {
                Val::Field { arg, off, width } => Val::Int(field_read(args, arg, off, width)?),
                Val::ArgBuf(_) | Val::ConstBuf(_) => return Err(AcpiErr::AmlOperandType),
                other => other,
            };
            fr.locals[k] = Some(v);
            Ok(())
        }
        Target::Name(seg) => match fr.lookup(&seg) {
            Some(Val::Field { arg, off, width }) => {
                let x = as_int(args, v)?;
                field_write(args, arg, off, width, x)
            }
            Some(_) => Err(AcpiErr::AmlOperandType), // Store onto a non-field name
            None => Err(AcpiErr::AmlNotInit),
        },
    }
}

/// Parse+evaluate a TermArg (data object, reference, or
/// superoperator). `depth` bounds the recursion (fail-loud).
fn termarg<'a>(
    b: &'a [u8],
    i: &mut usize,
    fr: &mut Frame<'a>,
    args: &mut [ArgVal<'_>],
    depth: u32,
) -> AcpiResult<Val<'a>> {
    if depth > 16 {
        return Err(AcpiErr::AmlPackageLimit);
    }
    let op = aml::peek_op(b, *i)?;
    *i += if op > 0xFF { 2 } else { 1 };
    match op {
        0x00 => Ok(Val::Int(0)),
        0x01 => Ok(Val::Int(1)),
        0xFF => Ok(Val::Int(u64::MAX)),
        0x0A | 0x0B | 0x0C | 0x0E => {
            *i -= if op > 0xFF { 2 } else { 1 };
            Ok(Val::Int(aml::read_const(b, i)?))
        }
        0x11 => {
            // Inline Buffer data object (the QEMU aml_touuid form).
            let end = aml::pkg_end(b, i)?;
            let size = aml::read_const(b, i)? as usize;
            if size > end - *i {
                return Err(AcpiErr::AmlBadBufferSize);
            }
            let v = &b[*i..*i + size];
            *i = end;
            Ok(Val::ConstBuf(v))
        }
        0x60..=0x67 => {
            let k = (op - 0x60) as usize;
            fr.locals[k].ok_or(AcpiErr::AmlNotInit) // AE_AML_UNINITIALIZED_LOCAL
        }
        0x68..=0x6F => {
            let k = (op - 0x68) as usize;
            match args.get(k).ok_or(AcpiErr::AmlOperandType)? {
                ArgVal::Int(x) => Ok(Val::Int(*x)),
                ArgVal::Buf(_) => Ok(Val::ArgBuf(k as u8)),
            }
        }
        0x70 => {
            // Store(Operand, Target): the result is the stored value
            // (acpi_ex_store returns the target's object).
            let src = termarg(b, i, fr, args, depth + 1)?;
            let t = parse_target(b, i)?.ok_or(AcpiErr::AmlOperandType)?;
            target_write(fr, args, t, src)?;
            let stored = match src {
                Val::Field { arg, off, width } => Val::Int(field_read(args, arg, off, width)?),
                other => other,
            };
            Ok(stored)
        }
        0x7B | 0x7D => {
            // And/Or(TermArg, TermArg, TargetName)
            let av = termarg(b, i, fr, args, depth + 1)?;
            let a = as_int(args, av)?;
            let bv = termarg(b, i, fr, args, depth + 1)?;
            let bval = as_int(args, bv)?;
            let r = if op == 0x7B { a & bval } else { a | bval };
            if let Some(t) = parse_target(b, i)? {
                target_write(fr, args, t, Val::Int(r))?;
            }
            Ok(Val::Int(r))
        }
        0x93 => {
            let a = termarg(b, i, fr, args, depth + 1)?;
            let bv = termarg(b, i, fr, args, depth + 1)?;
            Ok(Val::Int(lequal(args, a, bv)?))
        }
        0x92 => {
            // LNot(TermArg)
            let av = termarg(b, i, fr, args, depth + 1)?;
            let a = as_int(args, av)?;
            Ok(Val::Int(if a == 0 { 1 } else { 0 }))
        }
        _ if is_name_start(op) => {
            // NameString reference (single NameSeg, method-local).
            *i -= if op > 0xFF { 2 } else { 1 };
            let raw = aml::namestring(b, i)?;
            let (segs, nseg, rooted, parents) = aml::name_segments(raw);
            if nseg != 1 || rooted || parents != 0 {
                return Err(AcpiErr::AmlBadName);
            }
            fr.lookup(&segs[0]).ok_or(AcpiErr::AmlNotInit)
        }
        _ => Err(AcpiErr::AmlBadOpcode(op)),
    }
}

/// One `If` term with its optional sibling `Else`; `Some` propagates
/// a Return from the taken branch.
fn do_if<'a>(
    b: &'a [u8],
    i: &mut usize,
    fr: &mut Frame<'a>,
    args: &mut [ArgVal<'_>],
    depth: u32,
) -> AcpiResult<Option<Val<'a>>> {
    let end = aml::pkg_end(b, i)?;
    let cv = termarg(b, i, fr, args, depth + 1)?;
    let cond = as_int(args, cv)?;
    if cond != 0 {
        if let Some(r) = walk(b, i, end, fr, args, depth + 1)? {
            return Ok(Some(r));
        }
    }
    *i = end;
    if *i < b.len() && b[*i] == 0xA1 {
        *i += 1;
        let eend = aml::pkg_end(b, i)?;
        if cond == 0 {
            if let Some(r) = walk(b, i, eend, fr, args, depth + 1)? {
                return Ok(Some(r));
            }
        }
        *i = eend;
    }
    Ok(None)
}

fn walk<'a>(
    b: &'a [u8],
    i: &mut usize,
    end: usize,
    fr: &mut Frame<'a>,
    args: &mut [ArgVal<'_>],
    depth: u32,
) -> AcpiResult<Option<Val<'a>>> {
    if depth > 16 {
        return Err(AcpiErr::AmlPackageLimit);
    }
    while *i < end {
        let before = *i;
        if let Some(r) = term(b, i, fr, args, depth)? {
            return Ok(Some(r));
        }
        if *i <= before {
            return Err(AcpiErr::AmlBadOpcode(aml::peek_op(b, before)?));
        }
    }
    Ok(None)
}

fn term<'a>(
    b: &'a [u8],
    i: &mut usize,
    fr: &mut Frame<'a>,
    args: &mut [ArgVal<'_>],
    depth: u32,
) -> AcpiResult<Option<Val<'a>>> {
    let op = aml::peek_op(b, *i)?;
    match op {
        0xA0 => {
            *i += 1;
            do_if(b, i, fr, args, depth)
        }
        0xA1 => Err(AcpiErr::AmlBadOpcode(op)), // orphan Else (consumed by do_if)
        0xA4 => {
            *i += 1;
            Ok(Some(termarg(b, i, fr, args, depth + 1)?)) // Return(TermArg)
        }
        0x8A => {
            // CreateDWordField(SourceBuffer, ByteOffset, TargetName)
            *i += 1;
            let src = termarg(b, i, fr, args, depth + 1)?;
            let offv = termarg(b, i, fr, args, depth + 1)?;
            let off = as_int(args, offv)?;
            let t = parse_target(b, i)?.ok_or(AcpiErr::AmlBadName)?;
            let (arg, width) = match src {
                Val::ArgBuf(a) => (a, 32u8),
                // Fields over inline constants are out of the set.
                _ => return Err(AcpiErr::AmlOperandType),
            };
            match t {
                Target::Name(seg) => {
                    fr.bind(
                        seg,
                        Val::Field {
                            arg,
                            off: off as u32,
                            width,
                        },
                    )?;
                    Ok(None)
                }
                // ARGP_CREATE_DWORD_FIELD_OP's third operand is a
                // NAME; a Local target is a parse-level error.
                Target::Local(_) => Err(AcpiErr::AmlBadName),
            }
        }
        // Terms that are superoperators with a target (Store/And/Or)
        // run through the TermArg machine: the target write already
        // happened inside termarg.
        0x70 | 0x7B | 0x7D => {
            termarg(b, i, fr, args, depth + 1)?;
            Ok(None)
        }
        // Terms that are pure data objects (a lone Return-less op)
        // never appear; everything else is explicit out-of-model.
        _ => Err(AcpiErr::AmlBadOpcode(op)),
    }
}

/// Evaluate a parsed Method object with Integer/Buffer arguments.
/// The return value is the AML `Return` object: for the `_OSC`
/// templates `Return(Arg3)` = `Val::ArgBuf(3)` — the caller then
/// reads the mutated argument slot, exactly as `acpi_eval_osc` reads
/// `out_obj->buffer.pointer` after checking
/// `out_obj->buffer.length == cap->length`.
pub fn eval_method<'a>(m: &NsEntry<'a>, args: &mut [ArgVal<'_>]) -> AcpiResult<Val<'a>> {
    let (_flags, body) = m.method().ok_or(AcpiErr::AmlBadOpcode(0x14))?;
    let mut fr = Frame::new();
    let mut i = 0usize;
    match walk(body, &mut i, body.len(), &mut fr, args, 0)? {
        Some(v) => Ok(v),
        None => Err(AcpiErr::AmlNoReturnValue),
    }
}
