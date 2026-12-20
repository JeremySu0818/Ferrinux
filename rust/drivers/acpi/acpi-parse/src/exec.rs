//! AML method evaluation — the `acpi_ps_parse_aml` / `acpi_ds_exec_*`
//! / `acpi_ex_store` / `acpi_ex_read/write_data_from_field` legs,
//! scoped to the opcode set the pinned VM's DSDT exercises through its
//! `_OSC` methods (F.9c-1, `hw/i386/acpi-build.c::build_q35_osc_method`)
//! and its PNP0C0F interrupt-link programs (F.9c-2: the `_CRS`/`_STA`/
//! `_DIS` methods calling the shared `IQCR`/`IQST` helpers over the
//! `PCI_Config` OperationRegion fields `PRQA..PRQH`).
//!
//! This is a REAL interpreter over the parsed method body bytes: the
//! live Method objects from `aml::Namespace` are executed term-by-
//! term; the `_OSC` capability buffer is mutated through AML
//! `CreateDWordField`/`Store`/`And`/`Or` field writes exactly like the
//! baseline interpreter — with ACPICA's object semantics preserved:
//! `acpi_evaluate_object` copies buffer ARGUMENTS in, the method
//! mutates the copy, and `Return(Arg3)` hands it back as a fresh
//! buffer object (so `osc.rs` passes a copy and reads back a copy;
//! the caller's own array is never aliased, mirroring
//! `acpi_eval_osc`'s separate input `cap` vs `out_obj`).
//!
//! Opcode coverage (line-verified against the live templates;
//! encodings from `drivers/acpi/acpica/amlcode.h`):
//!
//! - `CreateDWordField 0x8A` (source TermArg, BYTE offset TermArg per
//!   acpi_ds_create_buffer_field, dsopcode.c:168-175 "Offset is in
//!   bytes", TargetName): superoperator with fixed 32-bit width; the
//!   other Create*Field opcodes (0x8B-0x8D, 0x8F, 0x5B13) are
//!   explicit out-of-model (`AmlBadOpcode`).
//! - `If 0xA0` / `Else 0xA1` (PkgLength-scoped TermList; Else is the
//!   sibling term following the If package).
//! - `Store 0x70`, `And 0x7B`, `Or 0x7D` (TermArg TermArg Target; the
//!   NullName 0x00 byte placeholder when no target — QEMU
//!   `build_opcode_2arg_dst`, hw/acpi/aml-build.c:685-695);
//!   `LEqual 0x93` (buffer-vs-buffer compare, else integer compare;
//!   mixed classes are `AE_AML_OPERAND_TYPE` = `AmlOperandType`,
//!   never a silent false), `LNot 0x92`, `Land 0x90`, `LOr 0x91`,
//!   `LGreater 0x94`, `LLess 0x95` (integer compares,
//!   `acpi_ex_do_logical_int_op`, exmisc.c); `ShiftLeft 0x79`,
//!   `ShiftRight 0x7A` (Operand Operand Target?,
//!   `acpi_ex_do_math_op` exmisc.c:156-175 — count >= 64 results 0;
//!   F.10a the live HPET `_STA` vendor-id shift).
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
//!   references: method-frame names first, then the ACPICA
//!   parent-scope walk into the namespace (F.9c-2: the link methods'
//!   `PRQx` Field objects and the `IQCR`/`IQST` Method calls). AML
//!   method calls have NO opcode: the callee NameString immediately
//!   followed by its serialized TermArg list, arg count from the
//!   method flags (live fact: QEMU `aml_call1`,
//!   hw/acpi/aml-build.c:808-816).
//! - `Name 0x08` inside a method body (`IQCR`'s `Name (PRR0, Buffer
//!   …)`, F.9c-2): creates a METHOD-LOCAL buffer object. Deviation
//!   vs ACPICA, which creates the object once in the module scope
//!   and reuses it across invocations (acpi_ds_load2 special case):
//!   with the single-boot-thread model and NO external references to
//!   `PRR0`/`PRRI` anywhere in the live namespace (fixture-verified),
//!   per-invocation frames are behaviorally identical.
//! - Namespace `Field` access (`PRQA..PRQH`, 8-bit NamedFields of the
//!   `PCI_Config` OperationRegion `_SB_.PCI0.SF8_.PIRQ` @ 0x60 len
//!   0xc, device `_ADR` 0x001F0000, F.9c-2): reads/writes route
//!   through the caller's [`RegionOps`] (payload: the SAME conf1 port
//!   sequence as the PCI layer; host tests: fixture byte arrays —
//!   the `acpi_os_read/write_pci_configuration` analogue). Only
//!   `PCI_Config` (space 2) regions whose whole ancestor chain
//!   resolves to `_ADR`-bearing Devices up to a bridge boundary are
//!   accessed; anything else fails loud
//!   (`AmlUnsupportedRegion`/`AclBadName`), never a silent zero.
//! - `SystemMemory` (space 0) region access (F.10a: the live
//!   `_SB_.HPET._STA` reads the `VEND`/`PRD_` NamedFields of the
//!   `HPTM` region @ 0xFEFF0000 len 1024): routes through the
//!   caller-provided `sys_mem_read/write` (payload: identity-mapped
//!   MMIO — the `acpi_os_read/write_memory` analogue). Byte-aligned
//!   NamedFields only (the live fields are bit 0/32, width 32);
//!   region-limit failures match the ACPICA AE_AML_REGION_LIMIT
//!   posture.
//!
//! Explicitly out of the evaluated set (fail loud, never silent):
//! While/Break, Package operations, Store of a Buffer onto a Local
//! (ACPICA deep-copies buffer CONTENTS there; no allocation exists
//! for it — `AmlOperandType`), buffer-valued CALL arguments (the
//! pinned programs pass integers or field references only, and never
//! write through a called method's arguments), multi-segment/
//! absolute NameStrings in TermArg position (namespace resolution is
//! single-NameSeg through the scope walk; the live link/IQCR/IQST
//! programs use only bare NameSegs), arithmetic beyond
//! And/Or/ShiftLeft/ShiftRight/LEqual/LGreater/LLess/Land/LOr/LNot
//! (the templates' ≤0xFFFF constants make u64 arithmetic exact).
//!
//! no_std; fixed capacity; no unsafe; no allocation.

use super::aml::{self, Kind, Namespace, NsEntry, PATH_CAPACITY};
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

/// An interpreter value. Copy by design: caller buffers and frame-
/// local buffers stay INDEXED (`ArgBuf`/`Field` carry the arg slot,
/// resolved through `args`; `LocBuf`/`LocField` carry the frame
/// slot, resolved through the frame at use time), so locals never
/// borrow and the frame is allocator-free. `ConstBuf` borrows the
/// AML image (inline Buffer data objects and namespace NAME-objects
/// live in the image bytes).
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
    /// Inline `Buffer` data object (or namespace Buf payload)
    /// borrowing the AML image.
    ConstBuf(&'a [u8]),
    /// Method-local buffer slot `i` (frame-owned; F.9c-2
    /// `Name(PRR0, Buffer …)` and materialized call returns).
    LocBuf(u8),
    /// AML BufferField over frame-local buffer `i`.
    LocField {
        loc: u8,
        off: u32,
        width: u8,
    },
}

/// The caller-supplied OperationRegion accessor (F.9c-2). `adrs` is
/// the region's ancestor `_ADR` chain LEAST-significant-first (the
/// containing device first, up to but NOT including the bridge
/// boundary — the live link region resolves to `[0x001F0000]`,
/// bus 0 dev 1f fn 0); `reg` is the absolute config-space address
/// (region base + field byte offset); `bits` is the NamedField width.
pub trait RegionOps {
    fn pci_cfg_read(&mut self, adrs: &[u32], reg: u64, bits: u8) -> AcpiResult<u64>;
    fn pci_cfg_write(&mut self, adrs: &[u32], reg: u64, bits: u8, val: u64) -> AcpiResult<()>;
    /// `SystemMemory` (space 0) access: `addr` is the ABSOLUTE
    /// physical address (region address + NamedField byte offset),
    /// `bits` the byte-aligned field width — the
    /// `acpi_os_read/write_memory` analogue (payload: identity-mapped
    /// MMIO; F.10a the live HPET `_STA` VEND/PRD_ reads). Default:
    /// fail loud.
    fn sys_mem_read(&mut self, _addr: u64, _bits: u8) -> AcpiResult<u64> {
        Err(AcpiErr::AmlUnsupportedRegion)
    }
    fn sys_mem_write(&mut self, _addr: u64, _bits: u8, _val: u64) -> AcpiResult<()> {
        Err(AcpiErr::AmlUnsupportedRegion)
    }
}

/// Stand-in for evaluations that must not touch any region (the
/// `_OSC` path): every access fails loud.
pub struct NoRegionOps;

impl RegionOps for NoRegionOps {
    fn pci_cfg_read(&mut self, _adrs: &[u32], _reg: u64, _bits: u8) -> AcpiResult<u64> {
        Err(AcpiErr::AmlUnsupportedRegion)
    }
    fn pci_cfg_write(&mut self, _adrs: &[u32], _reg: u64, _bits: u8, _v: u64) -> AcpiResult<()> {
        Err(AcpiErr::AmlUnsupportedRegion)
    }
}

/// Target operand of Store/And/Or/TargetName: ACPICA parses
/// NameString | LocalVar | ArgVar; NullName 0x00 discards.
#[derive(Clone, Copy)]
enum Target {
    Name([u8; 4]),
    Local(usize),
}

/// Method-local buffer capacity (the live `IQCR` PRR0 is 11 bytes;
/// 64 bounds the fail-loud size, 4 slots the fan-out).
const LBUFS: usize = 4;
const LBUF_CAP: usize = 64;

/// Named local objects created by Name/Create*Field inside ONE
/// method invocation (ACPICA method-scope objects). The pinned
/// templates create at most CDW1..CDW3 (or PRR0+PRRI); 8 slots
/// bound the fail-loud capacity.
const DYN_NAMES: usize = 8;

struct Frame<'a> {
    locals: [Option<Val<'a>>; 8],
    names: [Option<([u8; 4], Val<'a>)>; DYN_NAMES],
    lbufs: [Option<([u8; LBUF_CAP], usize)>; LBUFS],
}

impl<'a> Frame<'a> {
    fn new() -> Self {
        Frame {
            locals: [None; 8],
            names: [None; DYN_NAMES],
            lbufs: [None; LBUFS],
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

    /// Copy `data` into a fresh method-local buffer slot.
    fn alloc_lbuf(&mut self, data: &[u8]) -> AcpiResult<u8> {
        if data.len() > LBUF_CAP {
            return Err(AcpiErr::AmlBadBufferSize);
        }
        for (k, slot) in self.lbufs.iter_mut().enumerate() {
            if slot.is_none() {
                let (buf, len) = slot.insert(([0u8; LBUF_CAP], 0usize));
                buf[..data.len()].copy_from_slice(data);
                *len = data.len();
                return Ok(k as u8);
            }
        }
        Err(AcpiErr::AmlPackageLimit) // buffer-slot capacity
    }

    fn lbuf(&self, loc: u8) -> AcpiResult<&[u8]> {
        let (buf, len) = self
            .lbufs
            .get(loc as usize)
            .and_then(|s| s.as_ref())
            .ok_or(AcpiErr::AmlNotInit)?;
        Ok(&buf[..*len])
    }

    fn lbuf_mut(&mut self, loc: u8) -> AcpiResult<&mut [u8]> {
        let (buf, len) = self
            .lbufs
            .get_mut(loc as usize)
            .and_then(|s| s.as_mut())
            .ok_or(AcpiErr::AmlNotInit)?;
        Ok(&mut buf[..*len])
    }
}

/// The per-invocation state: the frame, the caller's arguments and
/// the method's namespace scope (name-resolution starting point).
struct Ev<'a, 'n, 'y> {
    fr: Frame<'a>,
    args: &'n mut [ArgVal<'y>],
    scope: [u8; PATH_CAPACITY],
    sc_len: usize,
}

/// Shared, cheaply-cloneable lookup context threaded through the
/// recursion (the namespace is immutable during evaluation).
#[derive(Clone, Copy)]
struct Env<'n, 'a> {
    ns: Option<&'n Namespace<'a>>,
}

fn arg_buf<'x>(args: &'x mut [ArgVal<'_>], arg: u8) -> AcpiResult<&'x mut [u8]> {
    match args.get_mut(arg as usize).ok_or(AcpiErr::AmlOperandType)? {
        ArgVal::Buf(b) => Ok(b),
        ArgVal::Int(_) => Err(AcpiErr::AmlOperandType),
    }
}

/// Shared-view buffer-argument accessor (read legs only).
fn arg_buf_ref<'x>(args: &'x [ArgVal<'_>], arg: u8) -> AcpiResult<&'x [u8]> {
    match args.get(arg as usize).ok_or(AcpiErr::AmlOperandType)? {
        ArgVal::Buf(b) => Ok(&**b),
        ArgVal::Int(_) => Err(AcpiErr::AmlOperandType),
    }
}

/// Little-endian extract, `width` bits at byte offset `off`.
fn le_extract(src: &[u8], off: u32, width: u8) -> AcpiResult<u64> {
    let w = (width as usize) / 8;
    if w == 0 || w > 8 {
        return Err(AcpiErr::AmlTruncated);
    }
    let o = off as usize;
    if o + w > src.len() {
        return Err(AcpiErr::AmlTruncated); // AE_AML_BUFFER_LIMIT
    }
    let mut v = 0u64;
    for (k, b) in src[o..o + w].iter().enumerate() {
        v |= (*b as u64) << (8 * k);
    }
    Ok(v)
}

/// LE store of the low `width` bits.
fn le_store(dst: &mut [u8], off: u32, width: u8, val: u64) -> AcpiResult<()> {
    let w = (width as usize) / 8;
    if w == 0 || w > 8 {
        return Err(AcpiErr::AmlTruncated);
    }
    let o = off as usize;
    if o + w > dst.len() {
        return Err(AcpiErr::AmlTruncated); // AE_AML_BUFFER_LIMIT
    }
    for (k, b) in dst[o..o + w].iter_mut().enumerate() {
        *b = ((val >> (8 * k)) & 0xff) as u8;
    }
    Ok(())
}

/// `acpi_ex_read_data_from_field` over a caller-argument buffer.
fn field_read(args: &[ArgVal<'_>], arg: u8, off: u32, width: u8) -> AcpiResult<u64> {
    let buf = arg_buf_ref(args, arg)?;
    le_extract(buf, off, width)
}

/// `acpi_ex_write_data_to_field` over a caller-argument buffer.
fn field_write(args: &mut [ArgVal<'_>], arg: u8, off: u32, width: u8, val: u64) -> AcpiResult<()> {
    let buf = arg_buf(args, arg)?;
    le_store(buf, off, width, val)
}

/// Byte length of a buffer-class value.
fn buf_len(args: &[ArgVal<'_>], fr: &Frame<'_>, v: Val<'_>) -> AcpiResult<usize> {
    match v {
        Val::ArgBuf(i) => Ok(arg_buf_ref(args, i)?.len()),
        Val::ConstBuf(b) => Ok(b.len()),
        Val::LocBuf(k) => Ok(fr.lbuf(k)?.len()),
        _ => Err(AcpiErr::AmlOperandType),
    }
}

/// k-th byte of a buffer-class value (byte-wise access keeps the
/// borrow checker satisfied without aliasing `args`).
fn buf_byte(args: &[ArgVal<'_>], fr: &Frame<'_>, v: Val<'_>, k: usize) -> AcpiResult<u8> {
    match v {
        Val::ArgBuf(i) => arg_buf_ref(args, i)?
            .get(k)
            .copied()
            .ok_or(AcpiErr::AmlTruncated),
        Val::ConstBuf(b) => b.get(k).copied().ok_or(AcpiErr::AmlTruncated),
        Val::LocBuf(loc) => fr.lbuf(loc)?.get(k).copied().ok_or(AcpiErr::AmlTruncated),
        _ => Err(AcpiErr::AmlOperandType),
    }
}

/// Resolve to integer (Buffer operands in integer context are AE
/// errors, mirroring ACPICA's implicit-conversion rejection).
fn as_int(ev: &mut Ev<'_, '_, '_>, v: Val<'_>) -> AcpiResult<u64> {
    match v {
        Val::Int(x) => Ok(x),
        Val::Field { arg, off, width } => field_read(ev.args, arg, off, width),
        Val::LocField { loc, off, width } => {
            let b = ev.fr.lbuf(loc)?;
            le_extract(b, off, width)
        }
        Val::ArgBuf(_) | Val::ConstBuf(_) | Val::LocBuf(_) => Err(AcpiErr::AmlOperandType),
    }
}

/// `acpi_ex_do_logical_op` LEqual: buffers compare by
/// length-then-bytes; otherwise integers. Mixed classes are
/// `AE_AML_OPERAND_TYPE` (`AmlOperandType`) — which the run_osc leg
/// maps to AE_ERROR, never a silent mismatch.
fn lequal<'a>(ev: &mut Ev<'a, '_, '_>, a: Val<'a>, b: Val<'a>) -> AcpiResult<u64> {
    let a_buf = matches!(a, Val::ArgBuf(_) | Val::ConstBuf(_) | Val::LocBuf(_));
    let b_buf = matches!(b, Val::ArgBuf(_) | Val::ConstBuf(_) | Val::LocBuf(_));
    if a_buf != b_buf {
        return Err(AcpiErr::AmlOperandType);
    }
    if a_buf {
        if buf_len(&*ev.args, &ev.fr, a)? != buf_len(&*ev.args, &ev.fr, b)? {
            return Ok(0);
        }
        let n = buf_len(&*ev.args, &ev.fr, a)?;
        for k in 0..n {
            if buf_byte(&*ev.args, &ev.fr, a, k)? != buf_byte(&*ev.args, &ev.fr, b, k)? {
                return Ok(0);
            }
        }
        return Ok(1);
    }
    Ok(if as_int(ev, a)? == as_int(ev, b)? {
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

/// ACPICA name resolution from the executing method's scope: the
/// current scope, then each parent (`\` last). Method-local names
/// shadow namespace entries (checked by the caller first).
fn ns_find<'n, 'a>(
    env: Env<'n, 'a>,
    scope: &[u8],
    sc_len: usize,
    name: &[u8; 4],
) -> Option<&'n NsEntry<'a>> {
    let ns = env.ns?;
    let mut len = sc_len;
    loop {
        let mut cand = [0u8; PATH_CAPACITY + 5];
        let mut n = 0usize;
        if len > 0 {
            cand[..len].copy_from_slice(&scope[..len]);
            n = len;
            cand[n] = b'.';
            n += 1;
        }
        cand[n..n + 4].copy_from_slice(name);
        n += 4;
        if let Ok(s) = core::str::from_utf8(&cand[..n]) {
            if let Some(e) = ns.find(s) {
                return Some(e);
            }
        }
        if len == 0 {
            return None;
        }
        // Climb: strip the last path segment.
        match scope[..len].iter().rposition(|c| *c == b'.') {
            Some(p) => len = p,
            None => len = 0,
        }
    }
}

/// Resolve a parsed NameString (the `aml::namestring` raw form)
/// against the namespace from the executing method's scope: rooted
/// paths resolve from the namespace root ONLY; relative paths try
/// the method scope, then each parent up to the root (acpi_ns_lookup's
/// walk). `^`-parent prefixes and >4-segment paths are out of this
/// fixture family's set.
fn ns_lookup<'n, 'a>(
    raw: &[u8],
    ev: &Ev<'_, '_, '_>,
    env: Env<'n, 'a>,
) -> AcpiResult<Option<&'n NsEntry<'a>>> {
    let ns = match env.ns {
        Some(n) => n,
        None => return Err(AcpiErr::AmlBadName), // ns-free eval has no term-level refs
    };
    let (segs, nseg, rooted, parents) = aml::name_segments(raw);
    if parents != 0 || nseg == 0 || nseg > 4 {
        return Err(AcpiErr::AmlBadName);
    }
    let mut len = if rooted { 0 } else { ev.sc_len };
    loop {
        let mut joined = [0u8; PATH_CAPACITY + 24];
        joined[..len].copy_from_slice(&ev.scope[..len]);
        let mut n = len;
        for s in &segs[..nseg] {
            if n + 5 > joined.len() {
                return Err(AcpiErr::AmlBadName);
            }
            if n > 0 {
                joined[n] = b'.';
                n += 1;
            }
            joined[n..n + 4].copy_from_slice(s);
            n += 4;
        }
        let path = core::str::from_utf8(&joined[..n]).map_err(|_| AcpiErr::AmlBadName)?;
        if let Some(e) = ns.find(path) {
            return Ok(Some(e));
        }
        if rooted || len == 0 {
            return Ok(None);
        }
        len = ev.scope[..len]
            .iter()
            .rposition(|c| *c == b'.')
            .unwrap_or_default();
    }
}

/// Resolve a namespace Field entry to
/// (region space, `_ADR` chain, chain len, absolute address, bit
/// width) through the region's namestring and the field-block scope.
/// Space 2 (`PCI_Config`) additionally resolves the device chain;
/// space 0 (`SystemMemory`, F.10a the live `HPTM` @ 0xFED00000) is a
/// direct absolute address.
fn ns_field_addr(
    ns: &Namespace<'_>,
    f: &NsEntry<'_>,
) -> AcpiResult<(u8, [u32; 4], usize, u64, u8)> {
    let (raw, bit_off, bits) = f.field_info().ok_or(AcpiErr::AmlBadName)?;
    if bits > 64 || bits % 8 != 0 || bit_off % 8 != 0 {
        // Byte-aligned access only (both live fixture field sets).
        return Err(AcpiErr::AmlBadName);
    }
    let (segs, nseg, rooted, parents) = aml::name_segments(raw);
    if parents != 0 || nseg == 0 || nseg > 4 {
        return Err(AcpiErr::AmlBadName);
    }
    // Base scope = the field entry's parent path (the Field block's
    // scope); rooted names resolve from the namespace root.
    let path = f.path_str();
    let base = match path.rfind('.') {
        Some(p) => &path[..p],
        None => "",
    };
    let mut joined = [0u8; 64];
    let mut n = 0usize;
    if !rooted && !base.is_empty() {
        joined[..base.len()].copy_from_slice(base.as_bytes());
        n = base.len();
    }
    for s in &segs[..nseg] {
        if n + 1 + 4 > joined.len() {
            return Err(AcpiErr::AmlBadName);
        }
        if n > 0 {
            joined[n] = b'.';
            n += 1;
        }
        joined[n..n + 4].copy_from_slice(s);
        n += 4;
    }
    let rpath = core::str::from_utf8(&joined[..n]).map_err(|_| AcpiErr::AmlBadName)?;
    let region = ns.find(rpath).ok_or(AcpiErr::AmlBadName)?;
    let (space, addr, len) = region.region_info().ok_or(AcpiErr::AmlBadName)?;
    if space != 0 && space != 2 {
        return Err(AcpiErr::AmlUnsupportedRegion);
    }
    // PCI_Config device chain (space 2 only): walk the region's scope
    // ancestors (leaf first), collecting `_ADR` ints from Devices
    // until a Device WITHOUT `_ADR` (the host-bridge boundary). Every
    // scope ancestor must resolve; reaching the root without the
    // boundary is out of model.
    let mut adrs = [0u32; 4];
    let mut nadrs = 0usize;
    if space == 2 {
        let rscope = match rpath.rfind('.') {
            Some(p) => &rpath[..p],
            None => "",
        };
        let mut sc = rscope;
        loop {
            if sc.is_empty() {
                return Err(AcpiErr::AmlBadName);
            }
            let e = ns.find(sc).ok_or(AcpiErr::AmlBadName)?;
            let mut abuf = [0u8; 64];
            if sc.len() + 5 > abuf.len() {
                return Err(AcpiErr::AmlBadName);
            }
            abuf[..sc.len()].copy_from_slice(sc.as_bytes());
            abuf[sc.len()] = b'.';
            abuf[sc.len() + 1..sc.len() + 5].copy_from_slice(b"_ADR");
            let astr =
                core::str::from_utf8(&abuf[..sc.len() + 5]).map_err(|_| AcpiErr::AmlBadName)?;
            match (e.kind, ns.find(astr).and_then(|a| a.int())) {
                (Kind::Device, Some(adr)) => {
                    if nadrs >= 4 {
                        return Err(AcpiErr::AmlPackageLimit);
                    }
                    adrs[nadrs] = adr as u32;
                    nadrs += 1;
                }
                _ => break, // bridge boundary (Device without _ADR)
            }
            sc = match sc.rfind('.') {
                Some(p) => &sc[..p],
                None => "",
            };
        }
        if nadrs == 0 {
            return Err(AcpiErr::AmlBadName);
        }
    }
    let byte = bit_off / 8;
    if byte + bits / 8 > len {
        // ACPICA AE_AML_REGION_LIMIT posture: fail loud.
        return Err(AcpiErr::AmlTruncated);
    }
    Ok((space, adrs, nadrs, addr + byte, bits as u8))
}

fn region_read(env: Env<'_, '_>, regs: &mut dyn RegionOps, entry: &NsEntry<'_>) -> AcpiResult<u64> {
    let ns = env.ns.ok_or(AcpiErr::AmlNotInit)?;
    let (space, adrs, nadrs, reg, bits) = ns_field_addr(ns, entry)?;
    if space == 0 {
        regs.sys_mem_read(reg, bits)
    } else {
        regs.pci_cfg_read(&adrs[..nadrs], reg, bits)
    }
}

fn region_write(
    env: Env<'_, '_>,
    regs: &mut dyn RegionOps,
    entry: &NsEntry<'_>,
    val: u64,
) -> AcpiResult<()> {
    let ns = env.ns.ok_or(AcpiErr::AmlNotInit)?;
    let (space, adrs, nadrs, reg, bits) = ns_field_addr(ns, entry)?;
    if space == 0 {
        regs.sys_mem_write(reg, bits, val)
    } else {
        regs.pci_cfg_write(&adrs[..nadrs], reg, bits, val)
    }
}

fn target_write<'a>(
    ev: &mut Ev<'a, '_, '_>,
    env: Env<'_, 'a>,
    regs: &mut dyn RegionOps,
    t: Target,
    v: Val<'a>,
) -> AcpiResult<()> {
    match t {
        Target::Local(k) => {
            // ACPICA `Store(Field, Local)` reads the field into an
            // integer at store time (acpi_ex_store); buffer copies
            // onto locals are out of the set (no allocator).
            let v = match v {
                Val::Field { arg, off, width } => {
                    let x = field_read(ev.args, arg, off, width)?;
                    Val::Int(x)
                }
                Val::LocField { loc, off, width } => {
                    let b = ev.fr.lbuf(loc)?;
                    let x = le_extract(b, off, width)?;
                    Val::Int(x)
                }
                Val::ArgBuf(_) | Val::ConstBuf(_) | Val::LocBuf(_) => {
                    return Err(AcpiErr::AmlOperandType)
                }
                other => other,
            };
            ev.fr.locals[k] = Some(v);
            Ok(())
        }
        Target::Name(seg) => {
            if let Some(cur) = ev.fr.lookup(&seg) {
                return match cur {
                    Val::Field { arg, off, width } => {
                        let x = as_int(ev, v)?;
                        field_write(ev.args, arg, off, width, x)
                    }
                    Val::LocField { loc, off, width } => {
                        let x = as_int(ev, v)?;
                        let b = ev.fr.lbuf_mut(loc)?;
                        le_store(b, off, width, x)
                    }
                    _ => Err(AcpiErr::AmlOperandType), // Store onto a non-field frame name
                };
            }
            // A namespace Field target (`Or(PRQA, 0x80, PRQA)` in
            // `_DIS`) writes through the region accessor.
            match ns_find(env, &ev.scope, ev.sc_len, &seg) {
                Some(e) if e.kind == Kind::Field => {
                    let x = as_int(ev, v)?;
                    region_write(env, regs, e, x)
                }
                Some(_) => Err(AcpiErr::AmlOperandType),
                None => Err(AcpiErr::AmlNotInit),
            }
        }
    }
}

/// Materialize a method-return buffer into the CALLER's frame (ACPICA
/// hands the returned buffer object to the caller; with frames owned
/// per invocation the object is COPIED, mirroring the
/// `acpi_evaluate_object` out-param copy).
fn materialize<'a>(dst: &mut Frame<'a>, src: Val<'a>, src_fr: &Frame<'a>) -> AcpiResult<Val<'a>> {
    match src {
        Val::Int(x) => Ok(Val::Int(x)),
        Val::ConstBuf(_) => Ok(src),
        Val::LocBuf(k) => {
            let bytes = src_fr.lbuf(k)?;
            Ok(Val::LocBuf(dst.alloc_lbuf(bytes)?))
        }
        Val::LocField { loc, off, width } => {
            // Returning a Field object: acpi_ex_convert_to_integer
            // posture (never exercised by the live programs).
            Ok(Val::Int(le_extract(src_fr.lbuf(loc)?, off, width)?))
        }
        // Caller-buffer return from a nested call: the pinned
        // programs never do this (call args are Int-only).
        Val::Field { .. } | Val::ArgBuf(_) => Err(AcpiErr::AmlOperandType),
    }
}

/// Parse the arg-count-worth of serialized TermArgs for a method
/// call and evaluate the callee. ACPICA passes object REFERENCES;
/// the pinned programs pass only Integers/field references and
/// never write through a called method's arguments, so arguments
/// are passed BY VALUE (fields read at the call boundary). A
/// buffer-class call argument is `AmlOperandType` (out of the
/// evaluated set).
fn call_method<'a>(
    ev: &mut Ev<'a, '_, '_>,
    env: Env<'_, 'a>,
    regs: &mut dyn RegionOps,
    m: &NsEntry<'a>,
    b: &'a [u8],
    i: &mut usize,
    depth: u32,
) -> AcpiResult<Val<'a>> {
    let (flags, body) = m.method().ok_or(AcpiErr::AmlBadName)?;
    let argc = (flags & 7) as usize;
    let mut cargs: [ArgVal<'static>; 8] = [const { ArgVal::Int(0u64) }; 8];
    for slot in cargs.iter_mut().take(argc) {
        let av = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
        if matches!(av, Val::ArgBuf(_) | Val::ConstBuf(_) | Val::LocBuf(_)) {
            return Err(AcpiErr::AmlOperandType);
        }
        *slot = ArgVal::Int(as_int(ev, av)?);
    }
    // Callee scope = the callee entry's parent path.
    let path = m.path_str();
    let cscope = match path.rfind('.') {
        Some(p) => &path[..p],
        None => "",
    };
    if cscope.len() > PATH_CAPACITY {
        return Err(AcpiErr::AmlBadName);
    }
    let mut scope = [0u8; PATH_CAPACITY];
    scope[..cscope.len()].copy_from_slice(cscope.as_bytes());
    let mut cev = Ev {
        fr: Frame::new(),
        args: &mut cargs[..8],
        scope,
        sc_len: cscope.len(),
    };
    let mut j = 0usize;
    let ret = walk(
        body,
        &mut j,
        body.len(),
        &mut cev,
        env,
        &mut *regs,
        depth + 1,
    )?
    .ok_or(AcpiErr::AmlNoReturnValue)?;
    materialize(&mut ev.fr, ret, &cev.fr)
}

/// Parse+evaluate a TermArg (data object, reference, or
/// superoperator). `depth` bounds the recursion (fail-loud).
fn termarg<'a>(
    b: &'a [u8],
    i: &mut usize,
    ev: &mut Ev<'a, '_, '_>,
    env: Env<'_, 'a>,
    regs: &mut dyn RegionOps,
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
            ev.fr.locals[k].ok_or(AcpiErr::AmlNotInit) // AE_AML_UNINITIALIZED_LOCAL
        }
        0x68..=0x6F => {
            let k = (op - 0x68) as usize;
            match ev.args.get(k).ok_or(AcpiErr::AmlOperandType)? {
                ArgVal::Int(x) => Ok(Val::Int(*x)),
                ArgVal::Buf(_) => Ok(Val::ArgBuf(k as u8)),
            }
        }
        0x70 => {
            // Store(Operand, Target): the result is the stored value
            // (acpi_ex_store returns the target's object).
            let src = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let t = parse_target(b, i)?.ok_or(AcpiErr::AmlOperandType)?;
            target_write(ev, env, &mut *regs, t, src)?;
            let stored = match src {
                Val::Field { arg, off, width } => Val::Int(field_read(ev.args, arg, off, width)?),
                Val::LocField { loc, off, width } => {
                    let x = le_extract(ev.fr.lbuf(loc)?, off, width)?;
                    Val::Int(x)
                }
                other => other,
            };
            Ok(stored)
        }
        0x7B | 0x7D => {
            // And/Or(TermArg, TermArg, TargetName)
            let av = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let a = as_int(ev, av)?;
            let bv = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let bval = as_int(ev, bv)?;
            let r = if op == 0x7B { a & bval } else { a | bval };
            if let Some(t) = parse_target(b, i)? {
                target_write(ev, env, &mut *regs, t, Val::Int(r))?;
            }
            Ok(Val::Int(r))
        }
        0x93 => {
            let a = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let bv = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            Ok(Val::Int(lequal(ev, a, bv)?))
        }
        0x90 | 0x91 => {
            // Land/LOr(TermArg, TermArg): acpi_ex_do_logical_int_op
            // (exmisc.c) — non-zero truth.
            let av = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let a = as_int(ev, av)?;
            let bv = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let bval = as_int(ev, bv)?;
            let r = if op == 0x90 {
                a != 0 && bval != 0
            } else {
                a != 0 || bval != 0
            };
            Ok(Val::Int(u64::from(r)))
        }
        0x94 | 0x95 => {
            // LGreater/LLess(TermArg, TermArg): integer compare
            // (acpi_ex_do_logical_int_op); the live HPET `._STA`
            // compares integers — a buffer operand is out-of-model
            // here and as_int fails loud.
            let av = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let a = as_int(ev, av)?;
            let bv = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let bval = as_int(ev, bv)?;
            let r = if op == 0x94 { a > bval } else { a < bval };
            Ok(Val::Int(u64::from(r)))
        }
        0x79 | 0x7A => {
            // ShiftLeft/ShiftRight(Operand1, Operand2, Target?):
            // acpi_ex_do_math_op (exmisc.c:156-175) — count >=
            // integer bit width (64) results 0, both directions.
            let av = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let a = as_int(ev, av)?;
            let bv = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let sh = as_int(ev, bv)?;
            let r = if sh >= 64 {
                0
            } else if op == 0x79 {
                a << sh
            } else {
                a >> sh
            };
            if let Some(t) = parse_target(b, i)? {
                target_write(ev, env, &mut *regs, t, Val::Int(r))?;
            }
            Ok(Val::Int(r))
        }
        0x92 => {
            // LNot(TermArg)
            let av = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let a = as_int(ev, av)?;
            Ok(Val::Int(if a == 0 { 1 } else { 0 }))
        }
        _ if is_name_start(op) => {
            // NameString reference (single NameSeg): frame names,
            // then the namespace scope walk (Field reads resolve
            // through RegionOps; Method references are CALLS whose
            // serialized args follow at `*i`).
            *i -= if op > 0xFF { 2 } else { 1 };
            let raw = aml::namestring(b, i)?;
            let (segs, nseg, rooted, parents) = aml::name_segments(raw);
            if nseg != 1 || rooted || parents != 0 {
                return Err(AcpiErr::AmlBadName);
            }
            let seg = segs[0];
            if let Some(v) = ev.fr.lookup(&seg) {
                return Ok(v);
            }
            match ns_find(env, &ev.scope, ev.sc_len, &seg) {
                Some(e) => match e.kind {
                    Kind::Method => call_method(ev, env, &mut *regs, e, b, i, depth),
                    Kind::Field => Ok(Val::Int(region_read(env, &mut *regs, e)?)),
                    Kind::Int => Ok(Val::Int(e.int().ok_or(AcpiErr::AmlOperandType)?)),
                    Kind::Buf => Ok(Val::ConstBuf(e.buf().ok_or(AcpiErr::AmlOperandType)?)),
                    _ => Err(AcpiErr::AmlOperandType), // non-data object reference
                },
                None => Err(AcpiErr::AmlNotInit),
            }
        }
        _ => Err(AcpiErr::AmlBadOpcode(op)),
    }
}

/// One `If` term with its optional sibling `Else`; `Some` propagates
/// a Return from the taken branch.
fn do_if<'a>(
    b: &'a [u8],
    i: &mut usize,
    ev: &mut Ev<'a, '_, '_>,
    env: Env<'_, 'a>,
    regs: &mut dyn RegionOps,
    depth: u32,
) -> AcpiResult<Option<Val<'a>>> {
    let end = aml::pkg_end(b, i)?;
    let cv = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
    let cond = as_int(ev, cv)?;
    if cond != 0 {
        if let Some(r) = walk(b, i, end, ev, env, &mut *regs, depth + 1)? {
            return Ok(Some(r));
        }
    }
    *i = end;
    if *i < b.len() && b[*i] == 0xA1 {
        *i += 1;
        let eend = aml::pkg_end(b, i)?;
        if cond == 0 {
            if let Some(r) = walk(b, i, eend, ev, env, &mut *regs, depth + 1)? {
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
    ev: &mut Ev<'a, '_, '_>,
    env: Env<'_, 'a>,
    regs: &mut dyn RegionOps,
    depth: u32,
) -> AcpiResult<Option<Val<'a>>> {
    if depth > 16 {
        return Err(AcpiErr::AmlPackageLimit);
    }
    while *i < end {
        let before = *i;
        if let Some(r) = term(b, i, ev, env, regs, depth)? {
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
    ev: &mut Ev<'a, '_, '_>,
    env: Env<'_, 'a>,
    regs: &mut dyn RegionOps,
    depth: u32,
) -> AcpiResult<Option<Val<'a>>> {
    let op = aml::peek_op(b, *i)?;
    match op {
        0xA0 => {
            *i += 1;
            do_if(b, i, ev, env, &mut *regs, depth)
        }
        0xA1 => Err(AcpiErr::AmlBadOpcode(op)), // orphan Else (consumed by do_if)
        0xA4 => {
            *i += 1;
            Ok(Some(termarg(b, i, ev, env, &mut *regs, depth + 1)?)) // Return(TermArg)
        }
        0x08 => {
            // Name(SingleNameSeg, TermArg) inside a method body
            // (IQCR's PRR0): a method-local object (deviation vs
            // ACPICA's create-once module object, single-boot-thread
            // model — module header).
            *i += 1;
            let raw = aml::namestring(b, i)?;
            let (segs, nseg, rooted, parents) = aml::name_segments(raw);
            if nseg != 1 || rooted || parents != 0 {
                return Err(AcpiErr::AmlBadName);
            }
            let seg = segs[0];
            if ev.fr.lookup(&seg).is_some() {
                return Err(AcpiErr::AmlBadName); // AE_ALREADY_EXISTS posture
            }
            let v = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let v = match v {
                Val::ConstBuf(x) => {
                    let idx = ev.fr.alloc_lbuf(x)?;
                    Val::LocBuf(idx)
                }
                Val::Int(x) => Val::Int(x),
                // Name over a frame buffer / field: the pinned
                // templates declare only constants here.
                _ => return Err(AcpiErr::AmlOperandType),
            };
            ev.fr.bind(seg, v)?;
            Ok(None)
        }
        0x8A => {
            // CreateDWordField(SourceBuffer, ByteOffset, TargetName)
            *i += 1;
            let src = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let offv = termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            let off = as_int(ev, offv)?;
            let t = parse_target(b, i)?.ok_or(AcpiErr::AmlBadName)?;
            let v = match src {
                Val::ArgBuf(a) => Val::Field {
                    arg: a,
                    off: off as u32,
                    width: 32u8,
                },
                Val::LocBuf(l) => Val::LocField {
                    loc: l,
                    off: off as u32,
                    width: 32u8,
                },
                // Fields over inline constants are out of the set.
                _ => return Err(AcpiErr::AmlOperandType),
            };
            match t {
                Target::Name(seg) => {
                    ev.fr.bind(seg, v)?;
                    Ok(None)
                }
                // ARGP_CREATE_DWORD_FIELD_OP's third operand is a
                // NAME; a Local target is a parse-level error.
                Target::Local(_) => Err(AcpiErr::AmlBadName),
            }
        }
        // Terms that are superoperators with a target (Store/And/Or/
        // ShiftLeft/ShiftRight) run through the TermArg machine: the
        // target write already happened inside termarg.
        0x70 | 0x7B | 0x7D | 0x79 | 0x7A => {
            termarg(b, i, ev, env, &mut *regs, depth + 1)?;
            Ok(None)
        }
        // A bare NameString term in a TermList: REAL ACPICA parses this
        // as a METHOD CALL (MethodData, psloop.c — the callee NameString
        // is immediately followed by its serialized TermArgs, no
        // opcode); QEMU's GED CPU-hotplug method is exactly
        // `\_GPE._E02 { \._SB_.CPUS.CSCN }`. A target resolving to a
        // Field performs the real region read (a FieldUnit LOAD reads —
        // the value then unused); Int/Buf/data objects resolve and
        // discard; an unresolvable name is AE_NOT_FOUND (psloop resolves
        // the call target before dispatch).
        op if op == 0x5c || op == 0x5e || op == 0x5f || (0x41..=0x5a).contains(&op) => {
            let raw = aml::namestring(b, i)?;
            match ns_lookup(raw, ev, env)? {
                None => Err(AcpiErr::AmlNotInit),
                Some(e) if matches!(e.kind, Kind::Method) => {
                    call_method(ev, env, &mut *regs, e, b, i, depth)?;
                    Ok(None) // term-level call: the return object is discarded
                }
                Some(e) if e.kind == Kind::Field => {
                    region_read(env, &mut *regs, e)?;
                    Ok(None)
                }
                Some(_) => Ok(None), // resolved data reference: discarded
            }
        }
        // Terms that are pure data objects (a lone Return-less op)
        // never appear; everything else is explicit out-of-model.
        _ => Err(AcpiErr::AmlBadOpcode(op)),
    }
}

/// The result of a namespace-aware evaluation (F.9c-2 link legs):
/// integer, or a buffer materialized into the caller's `out` slice.
pub enum OutVal {
    Int(u64),
    /// Buffer bytes: `out[..n]`.
    Buf(usize),
}

/// Namespace-aware method evaluation for the link programs
/// (`eval_method`'s superset): the body may resolve NameSegs against
/// the namespace (Field reads/writes through `regs`, Method calls
/// with serialized args, `Name`-declared buffers). The returned
/// buffer object is materialized into `out`, mirroring
/// `acpi_evaluate_object`'s out-param copy.
pub fn eval_method_with<'a>(
    m: &NsEntry<'a>,
    args: &mut [ArgVal<'_>],
    ns: &Namespace<'a>,
    regs: &mut dyn RegionOps,
    out: &mut [u8],
) -> AcpiResult<OutVal> {
    let (_flags, body) = m.method().ok_or(AcpiErr::AmlBadOpcode(0x14))?;
    // Caller scope = the method entry's parent path.
    let path = m.path_str();
    let cscope = match path.rfind('.') {
        Some(p) => &path[..p],
        None => "",
    };
    if cscope.len() > PATH_CAPACITY {
        return Err(AcpiErr::AmlBadName);
    }
    let mut scope = [0u8; PATH_CAPACITY];
    scope[..cscope.len()].copy_from_slice(cscope.as_bytes());
    let env = Env { ns: Some(ns) };
    let mut ev = Ev {
        fr: Frame::new(),
        args,
        scope,
        sc_len: cscope.len(),
    };
    let mut i = 0usize;
    let v =
        walk(body, &mut i, body.len(), &mut ev, env, regs, 0)?.ok_or(AcpiErr::AmlNoReturnValue)?;
    match v {
        Val::Int(x) => Ok(OutVal::Int(x)),
        Val::LocBuf(k) => {
            let bytes = ev.fr.lbuf(k)?;
            if bytes.len() > out.len() {
                return Err(AcpiErr::AmlBadBufferSize);
            }
            let n = bytes.len();
            out[..n].copy_from_slice(bytes);
            Ok(OutVal::Buf(n))
        }
        Val::ConstBuf(b) => {
            if b.len() > out.len() {
                return Err(AcpiErr::AmlBadBufferSize);
            }
            let n = b.len();
            out[..n].copy_from_slice(b);
            Ok(OutVal::Buf(n))
        }
        Val::ArgBuf(k) => {
            let src = match ev.args.get_mut(k as usize).ok_or(AcpiErr::AmlOperandType)? {
                ArgVal::Buf(b) => &mut **b,
                ArgVal::Int(_) => return Err(AcpiErr::AmlOperandType),
            };
            if src.len() > out.len() {
                return Err(AcpiErr::AmlBadBufferSize);
            }
            let n = src.len();
            out[..n].copy_from_slice(src);
            Ok(OutVal::Buf(n))
        }
        // Returning a field object: acpi_ex_convert_to_integer
        // posture (no live program does this through this leg).
        Val::Field { arg, off, width } => Ok(OutVal::Int(field_read(ev.args, arg, off, width)?)),
        Val::LocField { loc, off, width } => {
            let b = ev.fr.lbuf(loc)?;
            Ok(OutVal::Int(le_extract(b, off, width)?))
        }
    }
}

/// The GPE-dispatch evaluation posture (evgpe.c:583-596:
/// `info->prefix_node = dispatch.method_node; info->flags =
/// ACPI_IGNORE_RETURN_VALUE; acpi_ns_evaluate(info)`): run the
/// `_Lxx`/`_Exx` object and DISCARD the return object — success is
/// independent of whether the program executes a `Return`. AML-level
/// failures propagate for the caller's ACPI_EXCEPTION posture. GPE
/// methods carry no arguments (the pinned association never
/// dispatches args).
pub fn eval_method_gpe<'a>(
    m: &NsEntry<'a>,
    ns: &Namespace<'a>,
    regs: &mut dyn RegionOps,
) -> AcpiResult<()> {
    let (_flags, body) = m.method().ok_or(AcpiErr::AmlBadOpcode(0x14))?;
    let path = m.path_str();
    let cscope = match path.rfind('.') {
        Some(p) => &path[..p],
        None => "",
    };
    if cscope.len() > PATH_CAPACITY {
        return Err(AcpiErr::AmlBadName);
    }
    let mut scope = [0u8; PATH_CAPACITY];
    scope[..cscope.len()].copy_from_slice(cscope.as_bytes());
    let env = Env { ns: Some(ns) };
    let mut noargs: [ArgVal<'_>; 0] = [];
    let mut ev = Ev {
        fr: Frame::new(),
        args: &mut noargs,
        scope,
        sc_len: cscope.len(),
    };
    let mut i = 0usize;
    walk(body, &mut i, body.len(), &mut ev, env, regs, 0)?;
    Ok(())
}

/// Evaluate a parsed Method object with Integer/Buffer arguments
/// (the namespace-free `_OSC` path; see `eval_method_with` for the
/// namespace-aware superset). The return value is the AML `Return`
/// object: for the `_OSC` templates `Return(Arg3)` =
/// `Val::ArgBuf(3)` — the caller then reads the mutated argument
/// slot, exactly as `acpi_eval_osc` reads `out_obj->buffer.pointer`
/// after checking `out_obj->buffer.length == cap->length`.
pub fn eval_method<'a>(m: &NsEntry<'a>, args: &mut [ArgVal<'_>]) -> AcpiResult<Val<'a>> {
    let (_flags, body) = m.method().ok_or(AcpiErr::AmlBadOpcode(0x14))?;
    let mut ev = Ev {
        fr: Frame::new(),
        args,
        scope: [0u8; PATH_CAPACITY],
        sc_len: 0,
    };
    let env = Env { ns: None };
    let mut regs = NoRegionOps;
    let mut i = 0usize;
    match walk(body, &mut i, body.len(), &mut ev, env, &mut regs, 0)? {
        // Without an out-param a frame-local buffer cannot escape.
        Some(Val::LocBuf(_) | Val::LocField { .. }) => Err(AcpiErr::AmlOperandType),
        Some(v) => Ok(v),
        None => Err(AcpiErr::AmlNoReturnValue),
    }
}
