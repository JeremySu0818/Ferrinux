//! ACPI PCI interrupt-link objects — the `drivers/acpi/pci_link.c`
//! mirror (F.9c-2).
//!
//! The pinned producer chain:
//! - `acpi_pci_link_init` (:907-921, called from `acpi_scan_init`,
//!   scan.c:2902, BEFORE `acpi_bus_scan`) registers
//!   `pci_link_handler` (:43, ids {"PNP0C0F"}); every matching
//!   namespace device attaches DURING the DFS scan, so link objects
//!   are created in namespace order (the live q35 DSDT: `LNKA..
//!   LNKH` then `GSIA..GSIH` under `\_SB_`).
//! - The scan-time `_STA` (`acpi_bus_get_status`; AE_NOT_FOUND
//!   defaults to PRESENT|ENABLED|VISIBLE|FUNCTIONING = 15) sets
//!   `device->status`; `!present` devices are never enumerated.
//! - `acpi_pci_link_add` (:713-761): `acpi_pci_link_get_possible`
//!   (:146-166, `_PRS` walk, failures are debug-only and leave
//!   possible_count 0, NEVER failing add); `acpi_pci_link_get_current`
//!   (:216-268, `acpi_strict == 0` at boot skips the inner `_STA`
//!   leg; the `_CRS` walk failure only warns and still registers
//!   with `active = 0`); the unconditional
//!   `pr_info("Interrupt link %s configured for IRQ %d")` (:736,
//!   name = `acpi_device_bid` = the pnp bus id = the device NameSeg
//!   for these PNP0C0F devices; mb42f-era rule);
//!   `pr_info("Interrupt link %s disabled")` (:744-746) iff
//!   `!status.enabled`; `list_add_tail(&link->list, &acpi_link_list)`
//!   (:748) — REGISTRATION ORDER is observable object state; then
//!   `acpi_evaluate_object(handle, "_DIS", NULL, NULL)` (:752,
//!   return status IGNORED — for the LNKA-H devices the body is the
//!   live `Or(PRQx, 0x80, PRQx)` PIRQRC disable write; the GSIA-H
//!   bodies are inert).
//!
//! This module produces the OBJECTS (name, `_UID`, `possible[]`
//! with the upstream `check_possible` fill quirk preserved, `active`,
//! `enabled`, registration order). The console lines are rendered by
//! the payload from this state, in per-link order (print, then the
//! `_DIS` side effect, exactly as inside upstream `add()`).

use super::aml::{Kind, Namespace, NsEntry, PATH_CAPACITY};
use super::exec::{self, ArgVal, OutVal, RegionOps};
use super::resources;
use super::{AcpiErr, AcpiResult};

/// `ACPI_PCI_LINK_MAX_POSSIBLE` (pci_link.c:32).
pub const MAX_POSSIBLE: usize = 16;

/// Live PNP0C0F count is 16; 24 bounds the fail-loud capacity.
pub const MAX_LINKS: usize = 24;

/// `struct acpi_pci_link` (subset: irq.possible/possible_count/
/// active + device name/bus_id/status bits + `_UID`).
#[derive(Clone, Copy)]
pub struct AcpiPciLink {
    /// `acpi_device_bid` = the device NameSeg ("LNKA").
    pub name: [u8; 8],
    pub name_len: usize,
    /// Namespace path ("_SB_.LNKA").
    pub path: [u8; PATH_CAPACITY],
    pub path_len: usize,
    /// `_UID` integer (scan.c ACPI_VALID_UID; absent => 0).
    pub uid: u64,
    /// `irq.possible[]` / `irq.possible_count`.
    pub possible: [u32; MAX_POSSIBLE],
    pub possible_count: usize,
    /// `irq.triggering` / `irq.polarity` / `irq.resource_type`
    /// from the first non-blank `_PRS` descriptor
    /// (`acpi_pci_link_check_possible`).
    pub triggering: u32,
    pub polarity: u32,
    pub resource_type: u32,
    /// `irq.initialized` (set by `acpi_pci_link_allocate`).
    pub initialized: bool,
    /// `irq.active` (0 when `_CRS` yielded nothing).
    pub active: u32,
    /// `device->status.enabled` (the scan-time `_STA` leg).
    pub enabled: bool,
    /// Set once `list_add_tail` position reached (the registered
    /// state the payload's end-state gate inspects).
    pub registered: bool,
    /// The `_DIS` evaluation executed (upstream ignores its status;
    /// recorded for the state gate).
    pub dis_evaluated: bool,
}

impl AcpiPciLink {
    const fn blank() -> Self {
        AcpiPciLink {
            name: [0u8; 8],
            name_len: 0,
            path: [0u8; PATH_CAPACITY],
            path_len: 0,
            uid: 0,
            possible: [0u32; MAX_POSSIBLE],
            possible_count: 0,
            triggering: 0,
            polarity: 0,
            resource_type: 0,
            initialized: false,
            active: 0,
            enabled: true,
            registered: false,
            dis_evaluated: false,
        }
    }

    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len]).unwrap_or("<bad>")
    }
}

/// The `acpi_link_list` (registration-ordered, `list_add_tail`).
pub struct LinkList {
    pub links: [AcpiPciLink; MAX_LINKS],
    pub count: usize,
}

impl LinkList {
    pub const fn new() -> Self {
        LinkList {
            links: [AcpiPciLink::blank(); MAX_LINKS],
            count: 0,
        }
    }
    pub fn iter(&self) -> core::slice::Iter<'_, AcpiPciLink> {
        self.links[..self.count].iter()
    }
}

impl Default for LinkList {
    fn default() -> Self {
        Self::new()
    }
}

/// `PNP0C0F` as the AML compressed EISA ID the DSDT `_HID` Name
/// objects carry (acpi_ut_eisa contract, same value mb42f-era
/// decoding produced).
pub const HID_PCI_LINK: u64 = 0x0F0C_D041;

/// `acpi_device_bid(dev)`: the PNP0C0F link devices take their bus
/// id from the namespace NameSeg (trailing `_` trimmed — none of the
/// 16 live links has one; the trim mirrors the mb42f-era rule).
fn device_bid(dev_path: &str) -> ([u8; 8], usize) {
    let leaf = match dev_path.rfind('.') {
        Some(p) => &dev_path[p + 1..],
        None => dev_path,
    };
    let trimmed = leaf.trim_end_matches('_');
    let mut name = [0u8; 8];
    let n = trimmed.len().min(8);
    name[..n].copy_from_slice(&trimmed.as_bytes()[..n]);
    (name, n)
}

/// Evaluate the scan-time `_STA` (acpi_bus_get_status +
/// acpi_ut_strtoul-ish int result); AE_NOT_FOUND -> 15 default.
fn bus_get_status<'a>(
    ns: &Namespace<'a>,
    regs: &mut dyn RegionOps,
    dev_path: &str,
) -> AcpiResult<u64> {
    let mut abuf = [0u8; 64];
    if dev_path.len() + 5 > abuf.len() {
        return Err(AcpiErr::AmlBadName);
    }
    abuf[..dev_path.len()].copy_from_slice(dev_path.as_bytes());
    abuf[dev_path.len()] = b'.';
    abuf[dev_path.len() + 1..dev_path.len() + 5].copy_from_slice(b"_STA");
    let spath =
        core::str::from_utf8(&abuf[..dev_path.len() + 5]).map_err(|_| AcpiErr::AmlBadName)?;
    let e = match ns.find(spath) {
        Some(e) => e,
        None => return Ok(15), // PRESENT|ENABLED|VISIBLE|FUNCTIONING
    };
    let mut out = [0u8; 64];
    let v = match e.kind {
        Kind::Method => {
            let mut args: [ArgVal<'static>; 1] = [const { ArgVal::Int(0u64) }; 1];
            match exec::eval_method_with(e, &mut args[..0], ns, regs, &mut out)? {
                OutVal::Int(x) => x,
                OutVal::Buf(_) => return Err(AcpiErr::AmlOperandType),
            }
        }
        Kind::Int => e.int().ok_or(AcpiErr::AmlOperandType)?,
        _ => return Err(AcpiErr::AmlOperandType),
    };
    Ok(v)
}

/// Buffer payload of a `_PRS`/`_CRS` object: static NAME buffer or
/// Method evaluation (acpi_walk_resources' `acpi_evaluate_resources`
/// accepts both; the live link programs use both forms).
fn resource_bytes<'a>(
    ns: &Namespace<'a>,
    regs: &mut dyn RegionOps,
    dev_path: &str,
    obj: &[u8; 4],
    out: &mut [u8],
) -> AcpiResult<Option<usize>> {
    let mut abuf = [0u8; 64];
    if dev_path.len() + 1 + obj.len() > abuf.len() {
        return Err(AcpiErr::AmlBadName);
    }
    abuf[..dev_path.len()].copy_from_slice(dev_path.as_bytes());
    abuf[dev_path.len()] = b'.';
    abuf[dev_path.len() + 1..dev_path.len() + 1 + obj.len()].copy_from_slice(obj);
    let p = core::str::from_utf8(&abuf[..dev_path.len() + 1 + obj.len()])
        .map_err(|_| AcpiErr::AmlBadName)?;
    let e = match ns.find(p) {
        Some(e) => e,
        None => return Ok(None),
    };
    match e.kind {
        Kind::Buf => {
            let b = e.buf().ok_or(AcpiErr::AmlOperandType)?;
            if b.len() > out.len() {
                return Err(AcpiErr::AmlBadBufferSize);
            }
            let n = b.len();
            out[..n].copy_from_slice(b);
            Ok(Some(n))
        }
        Kind::Method => {
            let mut args: [ArgVal<'static>; 1] = [const { ArgVal::Int(0u64) }; 1];
            match exec::eval_method_with(e, &mut args[..0], ns, regs, out)? {
                OutVal::Buf(n) => Ok(Some(n)),
                OutVal::Int(_) => Err(AcpiErr::AmlOperandType),
            }
        }
        _ => Err(AcpiErr::AmlOperandType),
    }
}

/// The per-device `acpi_pci_link_add` chain UP TO the console print
/// (`device->status` + `possible[]` + `irq.active` computed). The
/// caller renders the two `pr_info` lines from the object, then
/// calls `add_finish` (the `list_add_tail` state + the `_DIS`
/// evaluation) — preserving the exact upstream intra-`add()` order
/// get_current → print → list_add_tail → _DIS, including the
/// per-link PIRQRC hardware interleaving. `Ok(false)` = device not
/// present (`!(_STA & 1)`): never enumerated.
pub fn add_prepare<'a>(
    ns: &Namespace<'a>,
    regs: &mut dyn RegionOps,
    dev: &NsEntry<'a>,
    link: &mut AcpiPciLink,
    resbuf: &mut [u8],
) -> AcpiResult<bool> {
    let path = dev.path_str();
    *link = AcpiPciLink::blank();
    if path.len() > PATH_CAPACITY {
        return Err(AcpiErr::AmlBadName);
    }
    link.path[..path.len()].copy_from_slice(path.as_bytes());
    link.path_len = path.len();
    let (name, nlen) = device_bid(path);
    link.name = name;
    link.name_len = nlen;

    // _UID (scan.c ACPI_VALID_UID; absent -> 0 for this model).
    let mut ubuf = [0u8; 64];
    if path.len() + 6 <= ubuf.len() {
        ubuf[..path.len()].copy_from_slice(path.as_bytes());
        ubuf[path.len()] = b'.';
        ubuf[path.len() + 1..path.len() + 5].copy_from_slice(b"_UID");
        if let Ok(us) = core::str::from_utf8(&ubuf[..path.len() + 5]) {
            if let Some(u) = ns.find(us) {
                link.uid = u.int().unwrap_or(0);
            }
        }
    }

    // Scan-time _STA (device status; !present -> never enumerated).
    let status = bus_get_status(ns, regs, path)?;
    if status & 1 == 0 {
        return Ok(false);
    }
    link.enabled = status & 2 != 0;

    // get_possible: _PRS walk (failures are debug-only upstream).
    match resource_bytes(ns, regs, path, b"_PRS", resbuf) {
        Ok(Some(n)) => {
            let mut poss = [0u32; MAX_POSSIBLE];
            let mut fl = resources::LinkFlags::default();
            if let Ok(cnt) = resources::link_possible_full(&resbuf[..n], &mut poss, &mut fl) {
                link.possible = poss;
                link.possible_count = cnt;
                link.triggering = fl.triggering;
                link.polarity = fl.polarity;
                link.resource_type = fl.resource_type;
            } // Err: "_PRS not present or invalid" (debug-only upstream)
        }
        Ok(None) => {}
        Err(_) => {}
    }

    // get_current: _CRS walk; strict-off means failures still
    // register with active = 0 (result only warns).
    link.active = 0;
    match resource_bytes(ns, regs, path, b"_CRS", resbuf) {
        Ok(Some(n)) => {
            if let Ok(irq) = resources::first_link_irq(&resbuf[..n]) {
                link.active = irq;
            }
        }
        Ok(None) => {}
        Err(_) => {}
    }
    Ok(true)
}

/// The tail of `acpi_pci_link_add`: list registration + `_DIS`
/// (status ignored, :752).
pub fn add_finish<'a>(
    ns: &Namespace<'a>,
    regs: &mut dyn RegionOps,
    link: &mut AcpiPciLink,
    list: &mut LinkList,
    resbuf: &mut [u8],
) -> AcpiResult<()> {
    link.registered = true;
    if list.count >= MAX_LINKS {
        return Err(AcpiErr::AmlPackageLimit);
    }
    list.links[list.count] = *link;
    list.count += 1;

    let path =
        core::str::from_utf8(&link.path[..link.path_len]).map_err(|_| AcpiErr::AmlBadName)?;
    let _ = resource_bytes(ns, regs, path, b"_DIS", resbuf); // status ignored (:752)
    link.dis_evaluated = true;
    // Keep the registered copy's dis flag in sync (rendered gates).
    list.links[list.count - 1].dis_evaluated = true;
    Ok(())
}

/// PIRQ penalty constants (pci_link.c:425-431).
pub const PIRQ_PENALTY_PCI_POSSIBLE: i64 = 16 * 16;
pub const PIRQ_PENALTY_PCI_USING: i64 = 16 * 16 * 16;
pub const PIRQ_PENALTY_ISA_TYPICAL: i64 = 16 * 16 * 16 * 16;
pub const PIRQ_PENALTY_ISA_USED: i64 = 16 * 16 * 16 * 16 * 16;
pub const PIRQ_PENALTY_ISA_ALWAYS: i64 = 16 * 16 * 16 * 16 * 16 * 16;
/// `ACPI_MAX_ISA_IRQS` (pci_link.c:422).
pub const ACPI_MAX_ISA_IRQS: u32 = 16;

/// `acpi_isa_irq_penalty` static table (pci_link.c:433-452).
pub const fn isa_irq_penalty() -> [i64; 16] {
    [
        PIRQ_PENALTY_ISA_ALWAYS,
        PIRQ_PENALTY_ISA_ALWAYS,
        PIRQ_PENALTY_ISA_ALWAYS,
        PIRQ_PENALTY_ISA_TYPICAL,
        PIRQ_PENALTY_ISA_TYPICAL,
        PIRQ_PENALTY_ISA_TYPICAL,
        PIRQ_PENALTY_ISA_TYPICAL,
        PIRQ_PENALTY_ISA_TYPICAL,
        PIRQ_PENALTY_ISA_TYPICAL,
        0,
        0,
        0,
        PIRQ_PENALTY_ISA_USED,
        PIRQ_PENALTY_ISA_USED,
        PIRQ_PENALTY_ISA_USED,
        PIRQ_PENALTY_ISA_USED,
    ]
}

/// `acpi_irq_pci_sharing_penalty` (pci_link.c:454-471): active
/// links penalize heavily, possible IRQs lightly.
pub fn pci_sharing_penalty(list: &LinkList, irq: u32) -> i64 {
    let mut penalty = 0i64;
    for l in list.iter() {
        if l.active != 0 && l.active == irq {
            penalty += PIRQ_PENALTY_PCI_USING;
        }
        for &p in &l.possible[..l.possible_count] {
            if p == irq {
                penalty += PIRQ_PENALTY_PCI_POSSIBLE / l.possible_count.max(1) as i64;
            }
        }
    }
    penalty
}

/// `acpi_irq_get_penalty` (pci_link.c:476-485).
pub fn irq_get_penalty(list: &LinkList, irq: u32, sci_irq: i32, sci_penalty: i64) -> i64 {
    let mut penalty = 0i64;
    if sci_irq >= 0 && irq as i32 == sci_irq {
        penalty += sci_penalty;
    }
    if irq < ACPI_MAX_ISA_IRQS {
        penalty + isa_irq_penalty()[irq as usize]
    } else {
        penalty + pci_sharing_penalty(list, irq)
    }
}

/// Build the one-descriptor resource buffer for
/// `acpi_pci_link_set` (pci_link.c:296-339) in the AML
/// descriptor encoding: IRQ (small, mask + flag) or
/// EXTENDED_IRQ (0x89, flag + count + LE32 list) plus
/// the EndTag. The q35 GSIA-H `_SRS` methods are empty
/// no-ops (static-buffer links), so the buffer form is
/// consumed only by non-empty `_SRS` bodies (LNKA-H),
/// whose evaluation is fail-loud here.
pub fn build_link_resource(link: &AcpiPciLink, irq: u32, out: &mut [u8]) -> AcpiResult<usize> {
    // Descriptor flag byte: triggering (bits 0-1),
    // polarity (bits 2-3), shareable (bit 4 — level
    // triggering sets SHARED, edge sets EXCLUSIVE,
    // pci_link.c:303-307).
    let flag = (link.triggering & 0x3) | ((link.polarity & 0x3) << 2) | if link.triggering == 1 {
        0x10
    } else {
        0
    };
    let n = if link.resource_type == 2 {
        if out.len() < 8 {
            return Err(AcpiErr::AmlBadBufferSize);
        }
        out[0] = 0x89;
        out[1] = 0x06; // length: flag + count + one LE32
        out[2] = 0x00;
        out[3] = flag as u8;
        out[4] = 1; // interrupt_count
        out[5..9].copy_from_slice(&irq.to_le_bytes());
        9
    } else {
        if out.len() < 5 {
            return Err(AcpiErr::AmlBadBufferSize);
        }
        out[0] = (0x04 << 3) | 3; // small IRQ, 3 data bytes
        out[1..3].copy_from_slice(&(1u16 << irq.min(15)).to_le_bytes());
        out[3] = flag as u8;
        4
    };
    // EndTag (small, 0x79, no data).
    if out.len() < n + 2 {
        return Err(AcpiErr::AmlBadBufferSize);
    }
    out[n] = 0x79;
    out[n + 1] = 0x00;
    Ok(n + 2)
}

/// `acpi_pci_link_set` (pci_link.c:275-388): build the
/// resource, evaluate `_SRS` with it, query `_STA`,
/// re-read `_CRS` and refresh `irq.active`. Returns
/// `Err` on any failure (the C -ENODEV / -EINVAL legs).
/// `isa_penalty` is the live `acpi_isa_irq_penalty`
/// table (the caller owns its mutations).
// `#[allow]`: the parameter list mirrors pci_link.c's
// acpi_pci_link_set call shape (namespace, region ops, list,
// index, irq, penalty table, buffers).
#[allow(clippy::too_many_arguments)]
pub fn link_set(
    ns: &Namespace,
    regs: &mut dyn RegionOps,
    list: &mut LinkList,
    link_idx: usize,
    irq: u32,
    isa_penalty: &mut [i64; 16],
    resbuf: &mut [u8],
    out_buf: &mut [u8],
) -> AcpiResult<()> {
    if irq == 0 {
        return Err(AcpiErr::AmlBadParameter);
    }
    let link = list.links.get(link_idx).ok_or(AcpiErr::AmlBadParameter)?;
    let path = core::str::from_utf8(&link.path[..link.path_len]).map_err(|_| AcpiErr::AmlBadName)?;
    let mut srsbuf = [0u8; 32];
    let blen = build_link_resource(link, irq, &mut srsbuf)?;
    // acpi_set_current_resources: _SRS with the buffer.
    let mut abuf = [0u8; 64];
    if path.len() + 5 > abuf.len() {
        return Err(AcpiErr::AmlBadName);
    }
    abuf[..path.len()].copy_from_slice(path.as_bytes());
    abuf[path.len()] = b'.';
    abuf[path.len() + 1..path.len() + 5].copy_from_slice(b"_SRS");
    let spath = core::str::from_utf8(&abuf[..path.len() + 5]).map_err(|_| AcpiErr::AmlBadName)?;
    if let Some(e) = ns.find(spath) {
        if e.kind == Kind::Method {
            let mut args: [ArgVal<'_>; 1] = [ArgVal::Buf(&mut srsbuf[..blen])];
            // An empty _SRS (GSIA-H) returns no value:
            // acpi_evaluate_object AE_OK with no result.
            match exec::eval_method_with(e, &mut args, ns, regs, out_buf) {
                Ok(_) | Err(AcpiErr::AmlNoReturnValue) => {}
                Err(e) => return Err(e),
            }
        }
    }
    // _STA query (result only warns upstream).
    let _ = bus_get_status(ns, regs, path);
    // acpi_pci_link_get_current: re-read _CRS.
    if let Ok(Some(n)) = resource_bytes(ns, regs, path, b"_CRS", resbuf) {
        if let Ok(cur) = resources::first_link_irq(&resbuf[..n]) {
            list.links[link_idx].active = cur;
        }
    }
    // C's override leg: if _CRS disagrees with the set
    // IRQ, assume _SRS worked and override (warn leg).
    if list.links[link_idx].active != irq {
        list.links[link_idx].active = irq;
    }
    if irq < ACPI_MAX_ISA_IRQS {
        isa_penalty[irq as usize] += PIRQ_PENALTY_PCI_USING;
    }
    Ok(())
}

/// `acpi_pci_link_allocate` (pci_link.c:534-599): pick
/// the best possible IRQ by penalty (balance mode),
/// set it, mark initialized, and return the chosen
/// ISA IRQ. The caller renders `acpi_handle_info`
/// "Enabled at IRQ %d".
// `#[allow]`: mirrors pci_link.c's acpi_pci_link_allocate
// call shape (namespace, region ops, list, index, sci irq,
// sci penalty, penalty table, buffers).
#[allow(clippy::too_many_arguments)]
pub fn allocate_irq(
    ns: &Namespace,
    regs: &mut dyn RegionOps,
    list: &mut LinkList,
    link_idx: usize,
    sci_irq: i32,
    sci_penalty: i64,
    isa_penalty: &mut [i64; 16],
    resbuf: &mut [u8],
    out_buf: &mut [u8],
) -> AcpiResult<u32> {
    let link = list.links.get(link_idx).ok_or(AcpiErr::AmlBadParameter)?;
    if link.initialized {
        return Ok(link.active);
    }
    if link.possible_count == 0 {
        return Err(AcpiErr::AmlBadParameter);
    }
    let mut irq = if link.active != 0 { link.active } else { link.possible[link.possible_count - 1] };
    // Balance: reverse iteration promotes 9/10/11 and >15.
    for i in (0..link.possible_count).rev() {
        let cand = link.possible[i];
        if irq_get_penalty(list, irq, sci_irq, sci_penalty)
            > irq_get_penalty(list, cand, sci_irq, sci_penalty)
        {
            irq = cand;
        }
    }
    if irq_get_penalty(list, irq, sci_irq, sci_penalty) >= PIRQ_PENALTY_ISA_ALWAYS {
        return Err(AcpiErr::AmlBadParameter);
    }
    link_set(ns, regs, list, link_idx, irq, isa_penalty, resbuf, out_buf)?;
    list.links[link_idx].initialized = true;
    Ok(list.links[link_idx].active)
}

/// The `acpi_bus_scan` DFS attach: every `Kind::Device` namespace
/// entry whose `_HID` Name-object is `PNP0C0F` gets the full
/// add() chain in namespace order. The returned list is the
/// `acpi_link_list`. (Devices matching via `_CID` instead of `_HID`
/// are out of the evaluated set — no live q35 link device uses one;
/// the payload's link-count gate catches any silent miss.)
pub fn acpi_pci_link_init_all<'a>(
    ns: &Namespace<'a>,
    regs: &mut dyn RegionOps,
    list: &mut LinkList,
    render: &mut dyn FnMut(&AcpiPciLink),
) -> AcpiResult<usize> {
    let mut resbuf = [0u8; 256];
    let mut link = AcpiPciLink::blank();
    for dev in ns.iter() {
        if dev.kind != Kind::Device {
            continue;
        }
        let path = dev.path_str();
        let mut abuf = [0u8; 64];
        if path.len() + 5 > abuf.len() {
            continue;
        }
        abuf[..path.len()].copy_from_slice(path.as_bytes());
        abuf[path.len()] = b'.';
        abuf[path.len() + 1..path.len() + 5].copy_from_slice(b"_HID");
        let hpath = match core::str::from_utf8(&abuf[..path.len() + 5]) {
            Ok(s) => s,
            Err(_) => continue,
        };
        match ns.find(hpath).and_then(|h| h.int()) {
            Some(HID_PCI_LINK) => {}
            _ => continue, // link_device_ids = {"PNP0C0F"} only
        }
        match add_prepare(ns, regs, dev, &mut link, &mut resbuf) {
            Ok(true) => {}
            Ok(false) => continue, // !present: never enumerated
            Err(e) => return Err(e),
        }
        // pr_info :736/:745 — rendered by the caller BETWEEN
        // get_current and list_add_tail + _DIS, preserving the
        // upstream intra-add() order (print → register → live PIRQRC
        // disable write) per link.
        render(&link);
        add_finish(ns, regs, &mut link, list, &mut resbuf)?;
    }
    Ok(list.count)
}
