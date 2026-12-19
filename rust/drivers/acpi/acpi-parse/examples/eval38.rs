//! TEMP M-B.38-F debug tool: host replica of the kernel interrupt-link
//! evaluator with site tracing on every Err(()) path. Dev-only: partial
//! copy of the kernel block, so unused items are expected.
#![allow(dead_code)]
use acpi_parse::aml::{self, Namespace};

const MB38F_HID_PCI_LINK: u64 = 0x0F0C_D041;
const MB38F_HID_ROOT1: u64 = 0x030A_D041;
const MB38F_HID_ROOT2: u64 = 0x080A_D041;

unsafe fn cfg_b(_b: u8, _d: u8, _r: u8) -> u8 {
    0x0a
}
unsafe fn cfg_w(_b: u8, _d: u8, _r: u8) -> u16 {
    0x0a0a
}
unsafe fn cfg_l(_b: u8, _d: u8, _r: u8) -> u32 {
    0x0a0a0a0a
}
unsafe fn cfg_b_w(_b: u8, _d: u8, _r: u8, _v: u8) {}
unsafe fn cfg_w_w(_b: u8, _d: u8, _r: u8, _v: u16) {}
unsafe fn cfg_l_w(_b: u8, _d: u8, _r: u8, _v: u32) {}

/// Value model of the evaluator subset.
enum Mb38fV {
    Int(u64),
    /// Index into the executing method's local buffers.
    Buf(usize),
}

/// Top-level method result (locals copied out before the env dies).
enum Mb38fRet {
    Int(u64),
    Buf([u8; 24], usize),
}

#[derive(Clone, Copy)]
struct Mb38fBuf {
    data: [u8; 24],
    len: usize,
}

#[derive(Clone, Copy)]
struct Mb38fView {
    buf: usize,
    off: u32,
    width: u8, // bits: 8/16/32 (CreateByte/Word/DWordField)
}

/// One method activation: Arg0 + the local named objects (Name-declared
/// buffers/ints, CreateField views) bound by NameSeg.
struct Mb38fEnv {
    arg: u64,
    depth: u32,
    nbuf: usize,
    bufs: [Mb38fBuf; 2],
    nview: usize,
    views: [Mb38fView; 2],
    nint: usize,
    ints: [u64; 2],
    nnames: usize,
    names: [[u8; 4]; 6],
    nkind: [u8; 6], // 1=buf 2=view 3=int
    nidx: [usize; 6],
}

impl Mb38fEnv {
    fn new(arg: u64, depth: u32) -> Self {
        Mb38fEnv {
            arg,
            depth,
            nbuf: 0,
            bufs: [Mb38fBuf {
                data: [0; 24],
                len: 0,
            }; 2],
            nview: 0,
            views: [Mb38fView {
                buf: 0,
                off: 0,
                width: 0,
            }; 2],
            nint: 0,
            ints: [0; 2],
            nnames: 0,
            names: [[0; 4]; 6],
            nkind: [0; 6],
            nidx: [0; 6],
        }
    }

    fn bind(&mut self, seg: [u8; 4], kind: u8, idx: usize) -> Result<(), ()> {
        if self.nnames >= self.names.len() {
            return {
                eprintln!("E {}", line!());
                Err(())
            };
        }
        self.names[self.nnames] = seg;
        self.nkind[self.nnames] = kind;
        self.nidx[self.nnames] = idx;
        self.nnames += 1;
        Ok(())
    }

    fn local(&self, seg: &[u8; 4]) -> Option<(u8, usize)> {
        (0..self.nnames)
            .find(|&j| &self.names[j] == seg)
            .map(|j| (self.nkind[j], self.nidx[j]))
    }
}

/// Term cursor into a method body.
struct Mb38fCur<'a> {
    b: &'a [u8],
    i: usize,
}

fn mb38f_name_char(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

/// `acpi_ps_get_next_package_length` (same rule the acpi-parse crate
/// validates): (offset after the encoded field, content end =
/// first-byte offset + value).
fn mb38f_pkglen(b: &[u8], at: usize) -> Result<(usize, usize), ()> {
    let b0 = *b.get(at).ok_or_else(|| {
        eprintln!("E {}", line!());
    })?;
    let extra = (b0 >> 6) as usize;
    if extra > 3 || at + 1 + extra > b.len() {
        return {
            eprintln!("E {}", line!());
            Err(())
        };
    }
    let mut v = (b0 & if extra == 0 { 0x3F } else { 0x0F }) as usize;
    for k in 1..=extra {
        v |= (*b.get(at + k).ok_or_else(|| {
            eprintln!("E {}", line!());
        })? as usize)
            << (8 * k - 4);
    }
    Ok((at + 1 + extra, at + v))
}

/// Exact-child lookup: `parent.NAME` in the parsed namespace.
fn mb38f_child<'a, 'b>(
    ns: &'b aml::Namespace<'a>,
    parent: &str,
    name: &str,
) -> Option<&'b aml::NsEntry<'a>> {
    let mut buf = [0u8; 96];
    let pl = parent.len();
    if pl + 1 + name.len() > buf.len() {
        return None;
    }
    buf[..pl].copy_from_slice(parent.as_bytes());
    buf[pl] = b'.';
    buf[pl + 1..pl + 1 + name.len()].copy_from_slice(name.as_bytes());
    ns.find(core::str::from_utf8(&buf[..pl + 1 + name.len()]).ok()?)
}

/// Unique namespace entry by final NameSeg for a kind (ACPICA's
/// parent-walk name resolution over this flat firmware); Err =
/// ambiguous (out of model).
fn mb38f_by_seg<'a, 'b>(
    ns: &'b aml::Namespace<'a>,
    seg: &[u8; 4],
    kind: aml::Kind,
) -> Result<Option<&'b aml::NsEntry<'a>>, ()> {
    let mut found: Option<&aml::NsEntry<'a>> = None;
    for e in ns.iter() {
        if e.kind != kind {
            continue;
        }
        let p = e.path_str();
        let last = match p.rfind('.') {
            Some(k) => &p[k + 1..],
            None => p,
        };
        if last.as_bytes() == seg {
            if found.is_some() {
                return {
                    eprintln!("E {}", line!());
                    Err(())
                };
            }
            found = Some(e);
        }
    }
    Ok(found)
}

/// Resolved field target: the conf1 endpoint + geometry.
struct Mb38fReg {
    bus: u8,
    devfn: u8,
    off: u32,
    width: u8, // bits
}

/// Resolve a NamedField entry to its PCI_Config endpoint, mirroring
/// the ACPICA chain: Field-block region namestring resolved from the
/// field's scope; OperationRegion space/address; region node → parent
/// DEVICE walking up for _ADR (acpi_ev_pci_config_region_setup:
/// device = adr>>16, function = adr & 0xffff) and the root-bridge
/// ancestor (_HID PNP0A03/PNP0A08) whose _BBN (absent = 0) gives the
/// bus — cross-checked against the M-B.36-F root facts.
fn mb38f_field_reg<'a>(
    ns: &aml::Namespace<'a>,
    f: &aml::NsEntry<'a>,
    bus: u8,
) -> Result<Mb38fReg, ()> {
    let (region_raw, off, width) = f.field_info().ok_or_else(|| {
        eprintln!("E {}", line!());
    })?;
    if !matches!(width, 8 | 16 | 32) || off % 8 != 0 {
        return {
            eprintln!("E {}", line!());
            Err(())
        };
    }
    // NameString decode (prefixes + Multi/DualName) — this firmware
    // uses the MultiName form `2f 03 PCI0 SF8_ PIRQ`.
    let mut j = 0usize;
    let mut rooted = false;
    while j < region_raw.len() && (region_raw[j] == 0x5C || region_raw[j] == 0x5E) {
        if region_raw[j] == 0x5C {
            rooted = true;
        } else {
            return {
                eprintln!("E {}", line!());
                Err(())
            }; // parent-prefix paths out of the subset
        }
        j += 1;
    }
    let nseg: usize = match region_raw.get(j) {
        Some(0x2F) => {
            // MultiNamePrefix, then the SegCount byte: the NameSegs
            // begin AFTER the count (psargs.c acpi_ps_get_next_namepath).
            j += 2;
            *region_raw.get(j - 1).ok_or_else(|| {
                eprintln!("E {}", line!());
            })? as usize
        }
        Some(0x2E) => {
            // DualNamePrefix: no count byte, but the two NameSegs
            // still start after the prefix byte.
            j += 1;
            2
        }
        Some(_) => 1,
        None => return Err(()),
    };
    if nseg == 0 || nseg > 4 || j + 4 * nseg > region_raw.len() {
        return {
            eprintln!("E {}", line!());
            Err(())
        };
    }
    // acpi_ns_lookup scope-chain search for a relative namestring
    // (ACPI spec 5.0.1.6, implemented by acpi_ns_lookup): try the
    // name joined onto the current scope, then each PARENT scope,
    // finally the root level. A rooted `\` name skips the joins.
    // This is what resolves `Field (PCI0.SF8_.PIRQ, ...)` inside
    // device SF8_ down to `_SB_.PCI0.SF8_.PIRQ`.
    let fpath = f.path_str();
    let mut scope: &str = match fpath.rfind('.') {
        Some(k) => &fpath[..k],
        None => "",
    };
    let mut jbuf = [0u8; 128];
    let reg = loop {
        let mut n = 0usize;
        if !rooted && !scope.is_empty() {
            if scope.len() > jbuf.len() {
                return {
                    eprintln!("E {}", line!());
                    Err(())
                };
            }
            jbuf[..scope.len()].copy_from_slice(scope.as_bytes());
            n = scope.len();
        }
        for s in 0..nseg {
            if n > 0 {
                *jbuf.get_mut(n).ok_or_else(|| {
                    eprintln!("E {}", line!());
                })? = b'.';
                n += 1;
            }
            jbuf.get_mut(n..n + 4)
                .ok_or_else(|| {
                    eprintln!("E {}", line!());
                })?
                .copy_from_slice(region_raw.get(j + 4 * s..j + 4 * s + 4).ok_or_else(|| {
                    eprintln!("E {}", line!());
                })?);
            n += 4;
        }
        match ns.find(core::str::from_utf8(&jbuf[..n]).map_err(|_| ())?) {
            Some(r) if r.kind == aml::Kind::Region => break r,
            Some(_) => return Err(()), // matched a non-Region object
            None => {}
        }
        if rooted {
            return {
                eprintln!("E {}", line!());
                Err(())
            }; // rooted path not found at root
        }
        match scope.rfind('.') {
            Some(k) => scope = &scope[..k],
            None => {
                if scope.is_empty() {
                    return {
                        eprintln!("E {}", line!());
                        Err(())
                    }; // walked to the root, unresolved
                }
                scope = "";
            }
        }
    };
    let (space, addr, rlen) = reg.region_info().ok_or_else(|| {
        eprintln!("E {}", line!());
    })?;
    if space != 2 {
        return {
            eprintln!("E {}", line!());
            Err(())
        }; // PCI_Config only (this window's regions)
    }
    let boff = off / 8;
    if boff + (width / 8) > rlen || addr + boff + (width / 8) > 0x100 {
        return {
            eprintln!("E {}", line!());
            Err(())
        }; // legacy config space only
    }
    // Region node → nearest DEVICE ancestor for _ADR.
    let reg_path = reg.path_str();
    let dev_path = match reg_path.rfind('.') {
        Some(k) => &reg_path[..k],
        None => return Err(()),
    };
    let dev = ns.find(dev_path).ok_or_else(|| {
        eprintln!("E {}", line!());
    })?;
    if dev.kind != aml::Kind::Device {
        return {
            eprintln!("E {}", line!());
            Err(())
        };
    }
    let adr = match mb38f_child(ns, dev_path, "_ADR") {
        Some(x) => x.int().ok_or_else(|| {
            eprintln!("E {}", line!());
        })?,
        None => 0, // ACPICA: "default is zero" when no _ADR
    };
    let pdev = (adr >> 16) & 0xffff;
    let pfn = adr & 0xffff;
    if pdev > 31 || pfn > 7 {
        return {
            eprintln!("E {}", line!());
            Err(())
        };
    }
    // Root-bridge ancestor (acpi_ev_pci_config_region_setup's
    // pci_root_node walk): _HID PNP0A03/PNP0A08; its _BBN (absent =
    // 0) pins the bus, cross-checked against MB36F_ROOT.
    let mut p = dev_path;
    let mut root_path: Option<&str> = None;
    while let Some(k) = p.rfind('.') {
        let up = &p[..k];
        if let Some(x) = ns.find(up) {
            if x.kind == aml::Kind::Device {
                if let Some(hid) = mb38f_child(ns, up, "_HID") {
                    if matches!(hid.int(), Some(MB38F_HID_ROOT1) | Some(MB38F_HID_ROOT2)) {
                        root_path = Some(up);
                        break;
                    }
                }
            }
        }
        p = up;
    }
    if root_path.is_none() {
        return {
            eprintln!("E {}", line!());
            Err(())
        };
    }
    if mb38f_child(
        ns,
        root_path.ok_or_else(|| {
            eprintln!("E {}", line!());
        })?,
        "_BBN",
    )
    .is_some()
    {
        return {
            eprintln!("E {}", line!());
            Err(())
        }; // _BBN-bearing roots out of the subset
    }
    Ok(Mb38fReg {
        bus,
        devfn: ((pdev as u8) << 3) | pfn as u8,
        off: (addr + boff) as u32,
        width: width as u8,
    })
}

unsafe fn mb38f_reg_read(r: &Mb38fReg) -> u64 {
    match r.width {
        8 => cfg_b(r.bus, r.devfn, r.off as u8) as u64,
        16 => cfg_w(r.bus, r.devfn, r.off as u8) as u64,
        _ => cfg_l(r.bus, r.devfn, r.off as u8) as u64,
    }
}

unsafe fn mb38f_reg_write(r: &Mb38fReg, v: u64) {
    match r.width {
        8 => cfg_b_w(r.bus, r.devfn, r.off as u8, v as u8),
        16 => cfg_w_w(r.bus, r.devfn, r.off as u8, v as u16),
        _ => cfg_l_w(r.bus, r.devfn, r.off as u8, v as u32),
    }
}

/// Evaluate one TermArg (constants, Arg0, locals, field reads,
/// 1-arg method calls, BitAnd/BitOr with optional/NULL target).
unsafe fn mb38f_eval_term<'a>(
    ns: &aml::Namespace<'a>,
    c: &mut Mb38fCur<'_>,
    env: &mut Mb38fEnv,
    bus: u8,
) -> Result<Mb38fV, ()> {
    let b = c.b;
    let op = *b.get(c.i).ok_or_else(|| {
        eprintln!("E {}", line!());
    })?;
    c.i += 1;
    match op {
        0x00 => Ok(Mb38fV::Int(0)),
        0x01 => Ok(Mb38fV::Int(1)),
        0x0A => {
            let v = *b.get(c.i).ok_or_else(|| {
                eprintln!("E {}", line!());
            })?;
            c.i += 1;
            Ok(Mb38fV::Int(v as u64))
        }
        0x0B => {
            let w: [u8; 2] = b
                .get(c.i..c.i + 2)
                .ok_or_else(|| {
                    eprintln!("E {}", line!());
                })?
                .try_into()
                .map_err(|_| ())?;
            c.i += 2;
            Ok(Mb38fV::Int(u16::from_le_bytes(w) as u64))
        }
        0x0C => {
            let w: [u8; 4] = b
                .get(c.i..c.i + 4)
                .ok_or_else(|| {
                    eprintln!("E {}", line!());
                })?
                .try_into()
                .map_err(|_| ())?;
            c.i += 4;
            Ok(Mb38fV::Int(u32::from_le_bytes(w) as u64))
        }
        0x0E => {
            let w: [u8; 8] = b
                .get(c.i..c.i + 8)
                .ok_or_else(|| {
                    eprintln!("E {}", line!());
                })?
                .try_into()
                .map_err(|_| ())?;
            c.i += 8;
            Ok(Mb38fV::Int(u64::from_le_bytes(w)))
        }
        0xFF => Ok(Mb38fV::Int(u64::MAX)),
        0x68 => Ok(Mb38fV::Int(env.arg)),
        0x7b | 0x7d => {
            let a = mb38f_eval_term(ns, c, env, bus)?;
            let b2 = mb38f_eval_term(ns, c, env, bus)?;
            let av = match a {
                Mb38fV::Int(v) => v,
                _ => return Err(()),
            };
            let bv = match b2 {
                Mb38fV::Int(v) => v,
                _ => return Err(()),
            };
            let v = if op == 0x7b { av & bv } else { av | bv };
            // Optional SuperName target (NULL `00` allowed).
            let tpeek = *b.get(c.i).ok_or_else(|| {
                eprintln!("E {}", line!());
            })?;
            if tpeek == 0x00 {
                c.i += 1;
            } else {
                let seg = mb38f_seg(c)?;
                mb38f_store(ns, env, &seg, v, bus)?;
            }
            Ok(Mb38fV::Int(v))
        }
        op if mb38f_name_char(op) => {
            let mut seg = [op, 0, 0, 0];
            seg[1..].copy_from_slice(b.get(c.i..c.i + 3).ok_or_else(|| {
                eprintln!("E {}", line!());
            })?);
            c.i += 3;
            if let Some((lk, li)) = env.local(&seg) {
                return match lk {
                    1 => Ok(Mb38fV::Buf(li)),
                    2 => {
                        // Local field view = LE read of its buffer.
                        let v = env.views[li];
                        let buf = &env.bufs[v.buf];
                        let o = v.off as usize;
                        let w = v.width as usize / 8;
                        if o + w > buf.len {
                            return {
                                eprintln!("E {}", line!());
                                Err(())
                            };
                        }
                        let raw = buf.data.get(o..o + w).ok_or_else(|| {
                            eprintln!("E {}", line!());
                        })?;
                        let val = match w {
                            1 => raw[0] as u64,
                            2 => u16::from_le_bytes([raw[0], raw[1]]) as u64,
                            4 => u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as u64,
                            _ => return Err(()),
                        };
                        Ok(Mb38fV::Int(val))
                    }
                    3 => Ok(Mb38fV::Int(*env.ints.get(li).ok_or_else(|| {
                        eprintln!("E {}", line!());
                    })?)),
                    _ => {
                        eprintln!("E {}", line!());
                        Err(())
                    }
                };
            }
            // Namespace: Method call (NameString directly followed by
            // its args in AML) or Field read.
            match mb38f_by_seg(ns, &seg, aml::Kind::Method)? {
                Some(m) => {
                    let (flags, body) = m.method().ok_or_else(|| {
                        eprintln!("E {}", line!());
                    })?;
                    let nargs = (flags & 7) as u64;
                    if nargs > 1 || env.depth >= 2 {
                        return {
                            eprintln!("E {}", line!());
                            Err(())
                        };
                    }
                    let arg = if nargs == 1 {
                        match mb38f_eval_term(ns, c, env, bus)? {
                            Mb38fV::Int(v) => v,
                            _ => return Err(()),
                        }
                    } else {
                        0
                    };
                    let mut sub = Mb38fEnv::new(arg, env.depth + 1);
                    let mut sc = Mb38fCur { b: body, i: 0 };
                    match mb38f_eval_body(ns, &mut sc, body.len(), &mut sub, bus)? {
                        Some(Mb38fV::Int(v)) => Ok(Mb38fV::Int(v)),
                        Some(Mb38fV::Buf(bi)) => {
                            // ACPICA hands back the Buffer OBJECT; the
                            // callee's frame dies at the call boundary,
                            // so materialize the object into the
                            // CALLER's buffer slots before returning
                            // the (otherwise dangling) index.
                            let src = *sub.bufs.get(bi).ok_or_else(|| {
                                eprintln!("E {}", line!());
                            })?;
                            if env.nbuf >= env.bufs.len() {
                                return {
                                    eprintln!("E {}", line!());
                                    Err(())
                                };
                            }
                            env.bufs[env.nbuf] = src;
                            env.nbuf += 1;
                            Ok(Mb38fV::Buf(env.nbuf - 1))
                        }
                        None => {
                            eprintln!("E {}", line!());
                            Err(())
                        } // operand without a return object
                    }
                }
                None => match mb38f_by_seg(ns, &seg, aml::Kind::Field)? {
                    Some(f) => {
                        let r = mb38f_field_reg(ns, f, bus)?;
                        Ok(Mb38fV::Int(mb38f_reg_read(&r)))
                    }
                    None => {
                        eprintln!("E {}", line!());
                        Err(())
                    }
                },
            }
        }
        _ => {
            eprintln!("E {}", line!());
            Err(())
        }
    }
}

/// Consume a bare 4-char NameSeg.
fn mb38f_seg(c: &mut Mb38fCur<'_>) -> Result<[u8; 4], ()> {
    let at = *c.b.get(c.i).ok_or_else(|| {
        eprintln!("E {}", line!());
    })?;
    if !mb38f_name_char(at) {
        return {
            eprintln!("E {}", line!());
            Err(())
        };
    }
    let rest: [u8; 3] =
        c.b.get(c.i + 1..c.i + 4)
            .ok_or_else(|| {
                eprintln!("E {}", line!());
            })?
            .try_into()
            .map_err(|_| ())?;
    let seg = [at, rest[0], rest[1], rest[2]];
    c.i += 4;
    Ok(seg)
}

/// Store a computed value into a local view/int or a namespace field.
unsafe fn mb38f_store<'a>(
    ns: &aml::Namespace<'a>,
    env: &mut Mb38fEnv,
    seg: &[u8; 4],
    v: u64,
    bus: u8,
) -> Result<(), ()> {
    if let Some((lk, li)) = env.local(seg) {
        return match lk {
            2 => {
                let vw = env.views[li];
                let buf = env.bufs.get_mut(vw.buf).ok_or_else(|| {
                    eprintln!("E {}", line!());
                })?;
                let o = vw.off as usize;
                let w = vw.width as usize / 8;
                if o + w > buf.len || w > 4 {
                    return {
                        eprintln!("E {}", line!());
                        Err(())
                    };
                }
                for k in 0..w {
                    buf.data[o + k] = (v >> (8 * k)) as u8;
                }
                Ok(())
            }
            3 => {
                *env.ints.get_mut(li).ok_or_else(|| {
                    eprintln!("E {}", line!());
                })? = v;
                Ok(())
            }
            _ => {
                eprintln!("E {}", line!());
                Err(())
            } // storing over a local buffer object
        };
    }
    match mb38f_by_seg(ns, seg, aml::Kind::Field)? {
        Some(f) => {
            let r = mb38f_field_reg(ns, f, bus)?;
            mb38f_reg_write(&r, v);
            Ok(())
        }
        None => {
            eprintln!("E {}", line!());
            Err(())
        }
    }
}

/// Execute a method term list; `Some(v)` = a Return bubbled up.
unsafe fn mb38f_eval_body<'a>(
    ns: &aml::Namespace<'a>,
    c: &mut Mb38fCur<'_>,
    end: usize,
    env: &mut Mb38fEnv,
    bus: u8,
) -> Result<Option<Mb38fV>, ()> {
    let b = c.b;
    while c.i < end {
        let op = *b.get(c.i).ok_or_else(|| {
            eprintln!("E {}", line!());
        })?;
        match op {
            0x08 => {
                // Name (local DataObject declaration).
                c.i += 1;
                let seg = mb38f_seg(c)?;
                let dop = *b.get(c.i).ok_or_else(|| {
                    eprintln!("E {}", line!());
                })?;
                match dop {
                    0x11 => {
                        c.i += 1;
                        let (after, bend) = mb38f_pkglen(b, c.i)?;
                        c.i = after;
                        let size = match mb38f_eval_term(ns, c, env, bus)? {
                            Mb38fV::Int(v) => v,
                            _ => return Err(()),
                        };
                        if size as usize > 24 || env.nbuf >= env.bufs.len() {
                            return {
                                eprintln!("E {}", line!());
                                Err(())
                            };
                        }
                        if bend > b.len() || bend < c.i {
                            return {
                                eprintln!("E {}", line!());
                                Err(())
                            };
                        }
                        let mut nb = Mb38fBuf {
                            data: [0; 24],
                            len: size as usize,
                        };
                        let avail = (bend - c.i).min(size as usize);
                        nb.data[..avail].copy_from_slice(b.get(c.i..c.i + avail).ok_or_else(
                            || {
                                eprintln!("E {}", line!());
                            },
                        )?);
                        c.i = bend;
                        env.bufs[env.nbuf] = nb;
                        env.bind(seg, 1, env.nbuf)?;
                        env.nbuf += 1;
                    }
                    0x00 | 0x01 | 0x0A | 0x0B | 0x0C | 0x0E | 0xFF => {
                        if env.nint >= env.ints.len() {
                            return {
                                eprintln!("E {}", line!());
                                Err(())
                            };
                        }
                        let v = match mb38f_eval_term(ns, c, env, bus)? {
                            Mb38fV::Int(v) => v,
                            _ => return Err(()),
                        };
                        env.ints[env.nint] = v;
                        env.bind(seg, 3, env.nint)?;
                        env.nint += 1;
                    }
                    _ => return Err(()),
                }
            }
            0x8a..=0x8c => {
                // CreateDWordField / CreateWordField / CreateByteField
                // (SourceBuffer, ByteOffset, Name).
                c.i += 1;
                let bidx = match mb38f_eval_term(ns, c, env, bus)? {
                    Mb38fV::Buf(i) => i,
                    _ => return Err(()),
                };
                let off = match mb38f_eval_term(ns, c, env, bus)? {
                    Mb38fV::Int(v) => v,
                    _ => return Err(()),
                };
                let width = if op == 0x8a {
                    32
                } else if op == 0x8b {
                    16
                } else {
                    8
                };
                let seg = mb38f_seg(c)?;
                if env.nview >= env.views.len() || off > 24 {
                    return {
                        eprintln!("E {}", line!());
                        Err(())
                    };
                }
                env.views[env.nview] = Mb38fView {
                    buf: bidx,
                    off: off as u32,
                    width,
                };
                env.bind(seg, 2, env.nview)?;
                env.nview += 1;
            }
            0x70 => {
                // Store (TermArg, SuperName|NULL).
                c.i += 1;
                let v = match mb38f_eval_term(ns, c, env, bus)? {
                    Mb38fV::Int(v) => v,
                    _ => return Err(()),
                };
                let tpeek = *b.get(c.i).ok_or_else(|| {
                    eprintln!("E {}", line!());
                })?;
                if tpeek == 0x00 {
                    c.i += 1;
                } else {
                    let seg = mb38f_seg(c)?;
                    mb38f_store(ns, env, &seg, v, bus)?;
                }
            }
            0xa0 => {
                // If (pkglen, Term predicate, then-list).
                c.i += 1;
                let (after, eend) = mb38f_pkglen(b, c.i)?;
                c.i = after;
                let pred = match mb38f_eval_term(ns, c, env, bus)? {
                    Mb38fV::Int(v) => v,
                    _ => return Err(()),
                };
                if eend > end {
                    return {
                        eprintln!("E {}", line!());
                        Err(())
                    };
                }
                if pred != 0 {
                    if let Some(r) = mb38f_eval_body(ns, c, eend, env, bus)? {
                        return Ok(Some(r));
                    }
                }
                c.i = eend;
            }
            0xa4 => {
                c.i += 1;
                return Ok(Some(mb38f_eval_term(ns, c, env, bus)?));
            }
            0x7b | 0x7d => {
                // Bare arithmetic statement (the _DIS BitOr leg —
                // hardware side effect via its target).
                let _ = mb38f_eval_term(ns, c, env, bus)?;
            }
            _ if mb38f_name_char(op) => {
                // Bare Term statement (method call / read, value
                // discarded) — e.g. an argless call leg.
                let _ = mb38f_eval_term(ns, c, env, bus)?;
            }
            _ if matches!(op, 0x00 | 0x01 | 0x0A | 0x0B | 0x0C | 0x0E | 0xFF | 0x68) => {
                let _ = mb38f_eval_term(ns, c, env, bus)?;
            }
            _ => return Err(()),
        }
    }
    Ok(None)
}

/// Run one namespace Method (0-arg at this level) and copy out the
/// result before its locals die.
unsafe fn mb38f_eval_method<'a>(
    ns: &aml::Namespace<'a>,
    m: &aml::NsEntry<'a>,
    bus: u8,
) -> Result<Option<Mb38fRet>, ()> {
    let (flags, body) = m.method().ok_or_else(|| {
        eprintln!("E {}", line!());
    })?;
    if flags & 7 != 0 {
        return {
            eprintln!("E {}", line!());
            Err(())
        }; // top-level methods here take no args
    }
    let mut env = Mb38fEnv::new(0, 0);
    let mut c = Mb38fCur { b: body, i: 0 };
    match mb38f_eval_body(ns, &mut c, body.len(), &mut env, bus)? {
        None => Ok(None),
        Some(Mb38fV::Int(v)) => Ok(Some(Mb38fRet::Int(v))),
        Some(Mb38fV::Buf(i)) => {
            let buf = *env.bufs.get(i).ok_or_else(|| {
                eprintln!("E {}", line!());
            })?;
            Ok(Some(Mb38fRet::Buf(buf.data, buf.len)))
        }
    }
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or("../../../../tests/fixtures/acpi/dsdt-2048.aml".into());
    let target = std::env::args().nth(2).unwrap_or("_SB_.LNKA._STA".into());
    let t = std::fs::read(&path).unwrap();
    let rev = t[8];
    let mut ns: Namespace = Namespace::new();
    acpi_parse::aml::parse_namespace(&t[36..], rev, &mut ns).expect("parse");
    let m = ns.find(&target).expect("entry");
    match unsafe { mb38f_eval_method(&ns, m, 0) } {
        Ok(Some(Mb38fRet::Int(v))) => println!("OK Int {v:#x}"),
        Ok(Some(Mb38fRet::Buf(d, n))) => println!("OK Buf {d:02x?} len {n}"),
        Ok(None) => println!("OK none"),
        Err(()) => println!("ERR"),
    }
}
