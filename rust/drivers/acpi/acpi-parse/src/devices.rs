//! The scan-time ACPI device objects — the `drivers/acpi/scan.c`
//! slice the pnpacpi/button walks consume (F.10a).
//!
//! Pinned producer chain:
//! - `acpi_bus_scan` enumerates the namespace Device objects in DFS
//!   order; each passes `acpi_bus_check_add` → `acpi_bus_get_status`
//!   (bus.c: `_STA` absent ⇒ 0xF; Int data objects are the value; a
//!   Method `_STA` is EVALUATED via the F.9c-2/F.10a interpreter
//!   (`exec::eval_method_with` + the caller's `RegionOps`) — the
//!   live LNKA-H bodies `Return(IQST(PIRQ))` read the conf1 PIRQRC
//!   fields, `_SB_.HPET._STA` reads the HPTM SystemMemory VEND/PRD_
//!   fields (QEMU hw/i386/acpi-build.c `build_hpet_aml`)).
//! - `acpi_set_pnp_ids` (:1459-1500) builds `device->pnp.ids`: `_HID`
//!   first, then each `_CID` (the EISA-integer form already converted
//!   by `acpi_ex_eisa_id_to_string` inside `acpi_get_object_info`,
//!   exutils.c:289), then the synthetic legs (video/bay/dock/smbus/
//!   LNXSYBUS — none on this fixture family; a `_CLS`/Pkg `_CID` or a
//!   Method `_HID`/`_CID` is `DevMethodEval`/`DevIdsLimit`).
//! - `acpi_device_hid` (:1388-1396) = first id, else `dummy_hid`
//!   `"device"` (scan.c:36).
//! - `acpi_device_add` (:807-840) assigns the BUS ID
//!   `"%s:%02x"` = `acpi_device_hid` + the per-HID `ida_alloc`
//!   instance (lowest free ⇒ ascending in enumeration order) — this
//!   is the `PNP0C01:00` / `LNXPWRBN:00` string the console prints,
//!   and `acpi_device_bid` (acpi_bus.h:237) for pnpacpi's `dev->name`.
//! - `!present` devices are not enumerated (`acpi_bus_check_add`'s
//!   skip; the container/!present legs are out of this fixture
//!   family — a `!present` device is simply skipped, matching the
//!   M-B.42-F verified model).

use crate::aml::{Kind, Namespace, NsEntry};
use crate::exec::{eval_method_with, OutVal, RegionOps};
use crate::{AcpiErr, AcpiResult};

/// Capacity of one device's ids list (the baseline list is unbounded;
/// exceeding the model is the explicit `DevIdsLimit`, never a silent
/// truncation).
pub const MAX_IDS: usize = 4;
/// Capacity of the enumerated set.
pub const MAX_DEVICES: usize = 128;
/// ids string capacity (ACPI IDs are 7 characters; `_CLS`-shaped
/// longer strings are out of this slice).
pub const ID_BYTES: usize = 8;
/// BUS ID capacity ("<7-char hid>:<2 hex>").
pub const BID_BYTES: usize = 16;
/// Path capacity for child-object lookups.
const PATH_BUF: usize = 96;

/// `struct acpi_hardware_id` list (ids in `_HID`-first order).
#[derive(Clone, Copy)]
pub struct DevIds {
    pub n: usize,
    pub ids: [[u8; ID_BYTES]; MAX_IDS],
    pub lens: [usize; MAX_IDS],
}

impl DevIds {
    const fn new() -> Self {
        DevIds {
            n: 0,
            ids: [[0u8; ID_BYTES]; MAX_IDS],
            lens: [0; MAX_IDS],
        }
    }
    fn add(&mut self, s: &[u8]) -> AcpiResult<()> {
        if s.len() > ID_BYTES {
            return Err(AcpiErr::DevIdsLimit);
        }
        if self.n == MAX_IDS {
            return Err(AcpiErr::DevIdsLimit);
        }
        let i = self.n;
        self.ids[i][..s.len()].copy_from_slice(s);
        self.lens[i] = s.len();
        self.n += 1;
        Ok(())
    }
    pub fn id(&self, i: usize) -> &[u8] {
        &self.ids[i][..self.lens[i]]
    }
    /// `acpi_device_hid` (scan.c:1388): the first id, else the
    /// `dummy_hid` "device" (scan.c:36).
    pub fn hid(&self) -> &[u8] {
        if self.n == 0 {
            b"device"
        } else {
            self.id(0)
        }
    }
}

/// One enumerated `struct acpi_device` (the fields this era reads).
/// `'n` is the borrow of the owning `Namespace`.
#[derive(Clone, Copy)]
pub struct AcpiDevice<'n> {
    /// Namespace path (e.g. `_SB_.PCI0.SF8_`).
    pub path: &'n str,
    pub ids: DevIds,
    /// The scan-time `_STA` value.
    pub sta: u64,
    /// `device->status.present` (_STA bit 1).
    pub present: bool,
    /// `device->status.enabled` (_STA bit 0) — pnpacpi's `.active`.
    pub enabled: bool,
    /// `device->pnp.bus_id` (`acpi_device_bid`): "<hid>:<%02x>".
    pub bid: [u8; BID_BYTES],
    pub bid_len: usize,
}

impl<'n> AcpiDevice<'n> {
    pub fn bid_str(&self) -> &[u8] {
        &self.bid[..self.bid_len]
    }
    /// `acpi_has_method(handle, name)` for the static-data model: the
    /// child object EXISTS as a Method (or Name) — the baseline
    /// evaluates nothing here.
    pub fn has_method(&self, ns: &Namespace<'_>, name: &str) -> bool {
        child_entry(ns, self.path, name).is_some()
    }
    /// Namespace child lookup ("<path>.<name>"), the acpi_evaluate
    /// name resolution this slice needs.
    pub fn child<'x>(&self, ns: &'x Namespace<'_>, name: &str) -> Option<&'x NsEntry<'x>> {
        child_entry(ns, self.path, name)
    }
}

/// The enumerated set, in scan DFS order.
pub struct DeviceSet<'n> {
    pub devs: [AcpiDevice<'n>; MAX_DEVICES],
    pub n: usize,
}

impl<'n> Default for DeviceSet<'n> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'n> DeviceSet<'n> {
    pub const fn new() -> Self {
        DeviceSet {
            devs: [AcpiDevice {
                path: "",
                ids: DevIds::new(),
                sta: 0,
                present: false,
                enabled: false,
                bid: [0; BID_BYTES],
                bid_len: 0,
            }; MAX_DEVICES],
            n: 0,
        }
    }
    pub fn iter(&self) -> core::slice::Iter<'_, AcpiDevice<'n>> {
        self.devs[..self.n].iter()
    }
}

/// `acpi_ex_eisa_id_to_string` (drivers/acpi/acpica/exutils.c:289):
/// the dword byte-swap, three 0x40+5-bit letters, four upper hex
/// digits.
pub fn eisa_id_to_string(v: u32) -> [u8; 7] {
    let s = v.swap_bytes();
    let hexn = |n: u32| -> u8 {
        if n < 10 {
            b'0' + n as u8
        } else {
            b'A' + (n - 10) as u8
        }
    };
    [
        0x40 + ((s >> 26) & 0x1f) as u8,
        0x40 + ((s >> 21) & 0x1f) as u8,
        0x40 + ((s >> 16) & 0x1f) as u8,
        hexn((s >> 12) & 0xf),
        hexn((s >> 8) & 0xf),
        hexn((s >> 4) & 0xf),
        hexn(s & 0xf),
    ]
}

/// The per-HID BUS-ID instance counters (`acpi_bus_id_list` +
/// per-entry `instance_ida`; the fixture set never frees, so the
/// ascending counter equals `ida_alloc`'s lowest-free).
struct HidCounters {
    keys: [[u8; ID_BYTES]; MAX_DEVICES],
    lens: [usize; MAX_DEVICES],
    next: [u32; MAX_DEVICES],
    n: usize,
}

impl HidCounters {
    fn new() -> Self {
        HidCounters {
            keys: [[0; ID_BYTES]; MAX_DEVICES],
            lens: [0; MAX_DEVICES],
            next: [0; MAX_DEVICES],
            n: 0,
        }
    }
    /// `acpi_device_bus_id_match` + `acpi_device_set_name`'s
    /// `ida_alloc`: return this device's instance number, inserting a
    /// new per-HID entry as needed.
    fn alloc(&mut self, hid: &[u8]) -> AcpiResult<u32> {
        if hid.len() > ID_BYTES {
            return Err(AcpiErr::DevIdsLimit);
        }
        for k in 0..self.n {
            if self.keys[k][..self.lens[k]] == *hid {
                let r = self.next[k];
                self.next[k] += 1;
                return Ok(r);
            }
        }
        if self.n == MAX_DEVICES {
            return Err(AcpiErr::DevIdsLimit);
        }
        let k = self.n;
        self.keys[k][..hid.len()].copy_from_slice(hid);
        self.lens[k] = hid.len();
        self.next[k] = 1;
        self.n += 1;
        Ok(0)
    }
}

fn write_bid(bid: &mut [u8; BID_BYTES], hid: &[u8], instance: u32) -> AcpiResult<usize> {
    if hid.len() + 4 > BID_BYTES {
        return Err(AcpiErr::DevIdsLimit);
    }
    bid[..hid.len()].copy_from_slice(hid);
    bid[hid.len()] = b':';
    let lo = (instance & 0xff) as u8;
    let hexn = |n: u8| -> u8 {
        if n < 10 {
            b'0' + n
        } else {
            b'a' + (n - 10)
        }
    };
    bid[hid.len() + 1] = hexn(lo >> 4);
    bid[hid.len() + 2] = hexn(lo & 0xf);
    Ok(hid.len() + 3)
}

/// Namespace child lookup ("<path>.<name>").
fn child_entry<'n, 'a>(ns: &'n Namespace<'a>, path: &str, name: &str) -> Option<&'n NsEntry<'a>> {
    let mut buf = [0u8; PATH_BUF];
    let pl = path.len();
    if pl + 1 + name.len() > buf.len() {
        return None;
    }
    buf[..pl].copy_from_slice(path.as_bytes());
    buf[pl] = b'.';
    buf[pl + 1..pl + 1 + name.len()].copy_from_slice(name.as_bytes());
    ns.find(core::str::from_utf8(&buf[..pl + 1 + name.len()]).ok()?)
}

/// The `_HID`/`_CID` ids of one Device object (Int = EISA form via
/// `eisa_id_to_string` incl. the u32 truncation; Str; anything else —
/// Method/Pkg objects whose EVALUATION this slice does not model — is
/// `DevMethodEval`).
fn device_ids<'a>(ns: &Namespace<'a>, path: &str, rev: u8) -> AcpiResult<DevIds> {
    let mut out = DevIds::new();
    for name in ["_HID", "_CID"] {
        let e = match child_entry(ns, path, name) {
            None => continue,
            Some(e) => e,
        };
        match e.kind {
            Kind::Int => match e.int() {
                Some(v) => out.add(&eisa_id_to_string(v as u32))?,
                None => return Err(AcpiErr::AmlOperandType),
            },
            Kind::Str => match e.str_val(rev) {
                Some(s) => out.add(s)?,
                None => return Err(AcpiErr::AmlOperandType),
            },
            _ => return Err(AcpiErr::DevMethodEval),
        }
    }
    Ok(out)
}

/// `acpi_bus_get_status` (bus.c): `_STA` absent ⇒ AE_NOT_FOUND ⇒
/// 0xF; an Int data object is the value; a Method is EVALUATED
/// (`acpi_evaluate_integer` — the F.9c-2 engine + caller
/// `RegionOps`, the same chain as `link::bus_get_status`). Other
/// object shapes are out of this fixture family (`DevMethodEval`).
fn bus_get_status(ns: &Namespace<'_>, regs: &mut dyn RegionOps, path: &str) -> AcpiResult<u64> {
    match child_entry(ns, path, "_STA") {
        None => Ok(0xF), // PRESENT|ENABLED|VISIBLE|FUNCTIONING
        Some(x) => match x.kind {
            Kind::Int => x.int().ok_or(AcpiErr::AmlOperandType),
            Kind::Method => {
                let mut out = [0u8; 64];
                match eval_method_with(x, &mut [], ns, regs, &mut out)? {
                    OutVal::Int(v) => Ok(v),
                    OutVal::Buf(_) => Err(AcpiErr::AmlOperandType),
                }
            }
            _ => Err(AcpiErr::DevMethodEval),
        },
    }
}

/// Direct-children test for the namespace DFS: `p` is a child of
/// `parent` (root when `parent` is empty) iff it extends `parent` by
/// exactly one dot-separated segment.
fn is_direct_child(p: &str, parent: &str) -> bool {
    if parent.is_empty() {
        return !p.is_empty() && !p.contains('.');
    }
    match p.strip_prefix(parent) {
        Some(rest) if rest.len() >= 2 && rest.starts_with('.') => !rest[1..].contains('.'),
        _ => false,
    }
}

fn dfs_devices<'n, 'a, F>(ns: &'n Namespace<'a>, parent: &str, visit: &mut F) -> AcpiResult<()>
where
    F: FnMut(&'n NsEntry<'a>) -> AcpiResult<()>,
{
    for e in ns.iter() {
        let p = e.path_str();
        if !is_direct_child(p, parent) {
            continue;
        }
        if e.kind == Kind::Device {
            visit(e)?;
        }
        // acpi_walk_namespace descends every scope, Device or not.
        dfs_devices(ns, p, visit)?;
    }
    Ok(())
}

/// `acpi_walk_namespace`/`acpi_get_devices` preorder DFS over the
/// namespace Device objects (children in insertion order): the order
/// `acpi_bus_scan` ADDS devices in, and the order `pnpacpi_init`
/// visits them in.
pub fn namespace_device_dfs<'n, 'a, F>(ns: &'n Namespace<'a>, mut visit: F) -> AcpiResult<()>
where
    F: FnMut(&'n NsEntry<'a>) -> AcpiResult<()>,
{
    dfs_devices(ns, "", &mut visit)
}

/// The scan pass: `acpi_bus_scan`'s namespace DFS over the Device
/// objects, `_STA` gate, ids, and the BUS-ID assignment of
/// `acpi_device_add`. Returns the enumerated count.
pub fn enumerate_devices<'n, 'a>(
    ns: &'n Namespace<'a>,
    rev: u8,
    regs: &mut dyn RegionOps,
    out: &mut DeviceSet<'n>,
) -> AcpiResult<usize> {
    let mut counters = HidCounters::new();
    out.n = 0;
    namespace_device_dfs(ns, |e| {
        let path = e.path_str();
        let ids = device_ids(ns, path, rev)?;
        // acpi_bus_get_status (Method _STA evaluated through the
        // interpreter); the container/!present enumeration legs do
        // not occur on this fixture family.
        let sta = bus_get_status(ns, regs, path)?;
        if sta & 0x2 == 0 {
            return Ok(()); // !present: never enumerated
        }
        if out.n == MAX_DEVICES {
            return Err(AcpiErr::DevIdsLimit);
        }
        let i = out.n;
        let instance = counters.alloc(ids.hid())?;
        let bid_len = write_bid(&mut out.devs[i].bid, ids.hid(), instance)?;
        out.devs[i].path = path;
        out.devs[i].ids = ids;
        out.devs[i].sta = sta;
        out.devs[i].present = true;
        out.devs[i].enabled = sta & 0x1 != 0;
        out.devs[i].bid_len = bid_len;
        out.n += 1;
        Ok(())
    })?;
    Ok(out.n)
}
