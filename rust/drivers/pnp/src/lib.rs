//! Ferrinux PnP core objects + the pnpacpi protocol driver —
//! the `drivers/pnp/{core.c,pnpacpi/core.c}` slice the F.10 golden
//! window consumes (F.10a), pinned v7.3.9.
//!
//! Pinned producer chain (`pnpacpi_init`, core.c:295-313):
//! - `printk("pnp: PnP ACPI init\n")` then
//!   `pnp_register_protocol(&pnpacpi_protocol)` — the FIRST protocol
//!   in this config (no pnpbios on q35), so `protocol->number = 0`
//!   and the device bus names are `"%02x:%02x"` = `00:0N`
//!   (core.c:147).
//! - `acpi_get_devices(NULL, pnpacpi_add_device_handler, ...)`:
//!   ACPICA namespace preorder DFS (the same walk as
//!   `devices::namespace_device_dfs`); the handler runs
//!   `pnpacpi_add_device` only for devices with
//!   `acpi_is_pnp_device` (the F.9c/acpi_pnp id-table binding).
//! - `printk("pnp: PnP ACPI: found %d devices\n", num)` — `num`
//!   counts SUCCESSFUL adds.
//!
//! `pnpacpi_add_device` (core.c:210-293) per device, in order:
//! 1. `device->physical_node_count` skip (no driver is bound to any
//!    pnp-eligible fixture device at fs_initcall time — the four
//!    candidates have 0).
//! 2. `!acpi_has_method(handle, "_CRS")` skip.
//! 3. `pnpacpi_get_id`: the FIRST id passing `ispnpidacpi` (3 ALPHA
//!    + 4 upper-HEX, length 7), else skip.
//! 4. `!device->status.present` skip (guaranteed here: only present
//!    devices are enumerated by the scan pass).
//! 5. `pnp_alloc_dev(&pnpacpi_protocol, num, pnpid)` —
//!    `dev->number = num` (core.c:131-158), first id `pnp_add_id`.
//! 6. `dev->active = device->status.enabled`; `dev->capabilities`:
//!    `PNP_READ` always, `PNP_CONFIGURABLE` iff `_SRS`,
//!    `PNP_DISABLE` iff `_DIS`, `PNP_WRITE` iff dynamic_status &&
//!    configurable, `PNP_REMOVABLE` iff removable — the fixture
//!    family's four candidates are all static non-removable without
//!    `_SRS`/`_DIS`, so `capabilities = PNP_READ`
//!    (include/linux/pnp.h:302-306).
//! 7. `strscpy(dev->name, acpi_device_bid(device))` — the
//!    `pnp.bus_id` (namespace SINGLE_NAME segment, e.g. `KBD_`).
//! 8. `dev->active` ⇒ `pnpacpi_parse_allocated_resource` — the
//!    `_CRS` walk (`rsparser.c` consumer, modeled by
//!    `acpi_parse::resources::walk_pnp_crs` incl. the legacy-IRQ
//!    MADT-override chain and its `pr_warn` legs).
//! 9. `PNP_CONFIGURABLE` ⇒ `pnpacpi_parse_resource_option_data`
//!    (`_PRS` option walk — NO fixture-family pnp device is
//!    configurable; an attempted one is explicit `DevMethodEval`,
//!    never a silent skip).
//! 10. remaining `ispnpidacpi` ids ⇒ `pnp_add_id`.
//! 11. `!dev->active` ⇒ `pnp_init_resources` (the empty-list model:
//!     resources are dropped).
//! 12. `pnp_add_device` (core.c:190: `__pnp_add_device` + the
//!     dev_dbg ID dump — dev_dbg is below console level: no
//!     observable print) then `num++`.
//!
//! no_std; fixed capacity; no unsafe; no allocation.

#![deny(warnings)]
#![no_std]

use acpi_parse::aml::Namespace;
use acpi_parse::devices::{AcpiDevice, DeviceSet};
use acpi_parse::exec::RegionOps;
use acpi_parse::pnpids::acpi_is_pnp_device;
use acpi_parse::resources::{walk_pnp_crs, IrqOverridePolicy, PnpRes};
use acpi_parse::{AcpiErr, AcpiResult};

/// `include/linux/pnp.h:302-306`.
pub const PNP_READ: u8 = 0x0001;
pub const PNP_WRITE: u8 = 0x0002;
pub const PNP_DISABLE: u8 = 0x0004;
pub const PNP_CONFIGURABLE: u8 = 0x0008;
pub const PNP_REMOVABLE: u8 = 0x0010;

/// `pnpacpi_protocol` registered FIRST in this config ⇒
/// `protocol->number = 0` (`pnp_register_protocol`'s counter).
pub const PNPACPI_PROTOCOL_NUMBER: u8 = 0;

/// Capacity: the fixture family yields 4 pnp devices.
pub const MAX_PNP_DEVS: usize = 16;
/// Resources per device (fixture max 3).
pub const MAX_PNP_RES: usize = 16;
/// ids per device (`device->pnp.ids` bound: `_HID` + `_CIDs`).
pub const MAX_PNP_IDS: usize = 4;
/// id string bytes (ACPI/PNP ids are 7 chars).
pub const PNP_ID_BYTES: usize = 8;
/// `pnp_dev->name` (the BUS ID) bytes (include/linux/pnp.h:375).
pub const PNP_NAME_BYTES: usize = 16;

/// `struct pnp_dev` (the fields this era reads/prints).
#[derive(Clone, Copy)]
pub struct PnpDev {
    /// `dev->name` = `acpi_device_bid(device)` (core.c:253) — the
    /// adev `pnp.bus_id` (namespace SINGLE_NAME segment).
    pub name: [u8; PNP_NAME_BYTES],
    pub name_len: usize,
    /// `dev->number` = the `num` at alloc (`"%02x:%02x"` low byte).
    pub number: usize,
    /// `dev->active` = `device->status.enabled`.
    pub active: bool,
    /// `dev->capabilities` (`PNP_*` bits).
    pub capabilities: u8,
    /// `dev->id` list (`pnp_add_id` order: pnpid first).
    pub ids: [[u8; PNP_ID_BYTES]; MAX_PNP_IDS],
    pub id_lens: [usize; MAX_PNP_IDS],
    pub nids: usize,
    /// `dev->resources` (the `_CRS` walk output, consumer order).
    pub res: [PnpRes; MAX_PNP_RES],
    pub nres: usize,
}

impl PnpDev {
    const fn blank() -> Self {
        PnpDev {
            name: [0; PNP_NAME_BYTES],
            name_len: 0,
            number: 0,
            active: false,
            capabilities: 0,
            ids: [[0; PNP_ID_BYTES]; MAX_PNP_IDS],
            id_lens: [0; MAX_PNP_IDS],
            nids: 0,
            res: [acpi_parse::resources::PnpRes {
                kind: acpi_parse::resources::PnpResKind::Bus,
                start: 0,
                end: 0,
                gsi: 0,
                trig: 0,
                pol: 0,
                share: 0,
                disabled: false,
            }; MAX_PNP_RES],
            nres: 0,
        }
    }
    pub fn name_str(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
    pub fn id(&self, i: usize) -> &[u8] {
        &self.ids[i][..self.id_lens[i]]
    }
    fn add_id(&mut self, id: &[u8]) -> AcpiResult<()> {
        // `pnp_add_id` (core.c: pnp_id allocation); the fixture ids
        // are all 7 bytes; longer is the explicit capacity error.
        if id.len() > PNP_ID_BYTES || self.nids == MAX_PNP_IDS {
            return Err(AcpiErr::DevIdsLimit);
        }
        let i = self.nids;
        self.ids[i][..id.len()].copy_from_slice(id);
        self.id_lens[i] = id.len();
        self.nids += 1;
        Ok(())
    }
    /// The `dev_set_name("%02x:%02x", protocol->number, dev->number)`
    /// string (core.c:147) into `buf` (5 bytes); returns the length.
    pub fn bus_id(&self, buf: &mut [u8; 5]) -> usize {
        let hexn = |n: u8| -> u8 {
            if n < 10 {
                b'0' + n
            } else {
                b'a' + (n - 10)
            }
        };
        buf[0] = hexn(PNPACPI_PROTOCOL_NUMBER >> 4);
        buf[1] = hexn(PNPACPI_PROTOCOL_NUMBER & 0xf);
        buf[2] = b':';
        let lo = (self.number & 0xff) as u8;
        buf[3] = hexn(lo >> 4);
        buf[4] = hexn(lo & 0xf);
        5
    }
}

/// The registered pnp device set (the `pnp_register_protocol`'d
/// protocol's `devices` list + `pnpacpi_init`'s `num`).
pub struct PnpBus {
    pub devs: [PnpDev; MAX_PNP_DEVS],
    /// `num` — the SUCCESSFUL add count ("found %d devices").
    pub n: usize,
}

impl Default for PnpBus {
    fn default() -> Self {
        Self::new()
    }
}

impl PnpBus {
    pub const fn new() -> Self {
        PnpBus {
            devs: [PnpDev::blank(); MAX_PNP_DEVS],
            n: 0,
        }
    }
    pub fn iter(&self) -> core::slice::Iter<'_, PnpDev> {
        self.devs[..self.n].iter()
    }
}

/// `ispnpidacpi` (pnpacpi/core.c:29-43): three ALPHA, four
/// UPPER-HEX, exactly 7 characters.
pub fn ispnpidacpi(id: &[u8]) -> bool {
    if id.len() != 7 {
        return false;
    }
    for c in &id[..3] {
        if !c.is_ascii_alphabetic() || !c.is_ascii_uppercase() {
            return false;
        }
    }
    for c in &id[3..] {
        if !c.is_ascii_hexdigit() || c.is_ascii_lowercase() {
            return false;
        }
    }
    true
}

/// `pnpacpi_get_id` (core.c:199-208): the FIRST `pnp.ids` entry
/// passing `ispnpidacpi`.
fn pnpacpi_get_id<'d>(dev: &'d AcpiDevice<'_>) -> Option<&'d [u8]> {
    (0..dev.ids.n)
        .map(|k| dev.ids.id(k))
        .find(|id| ispnpidacpi(id))
}

/// Buffer payload of a `_CRS` object: static NAME buffer, or a
/// Method evaluated through the F.9c-2 engine (the link-shaped
/// devices are never pnp-eligible; the eval legs are here for the
/// table-matched Method-`_CRS` shapes upstream would walk).
fn crs_bytes<'a>(
    ns: &Namespace<'a>,
    regs: &mut dyn RegionOps,
    dev: &AcpiDevice<'_>,
    out: &mut [u8],
) -> AcpiResult<Option<usize>> {
    use acpi_parse::aml::Kind;
    use acpi_parse::exec::{eval_method_with, OutVal};
    let e = match dev.child(ns, "_CRS") {
        None => return Ok(None),
        Some(e) => e,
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
        Kind::Method => match eval_method_with(e, &mut [], ns, regs, out)? {
            OutVal::Buf(n) => Ok(Some(n)),
            OutVal::Int(_) => Err(AcpiErr::AmlOperandType),
        },
        _ => Err(AcpiErr::AmlOperandType),
    }
}

/// `pnpacpi_init`'s add pass over the enumerated scan set (already
/// in namespace DFS order). `out.n` accumulates the found count.
/// `warn` is invoked for EVERY `ACPI: IRQ N override ...` leg AT THE
/// MOMENT the walk derives it (upstream prints inside
/// `acpi_dev_get_irqresource` during the device's `_CRS` walk —
/// strictly between the init and found printks, in add order); the
/// caller renders.
pub fn pnpacpi_add_devices(
    ns: &Namespace<'_>,
    regs: &mut dyn RegionOps,
    policy: &dyn IrqOverridePolicy,
    set: &DeviceSet<'_>,
    out: &mut PnpBus,
    warn: &mut dyn FnMut(acpi_parse::resources::IrqWarn) -> AcpiResult<()>,
) -> AcpiResult<()> {
    for d in set.iter() {
        // pnpacpi_add_device_handler: `acpi_is_pnp_device` gate.
        if !acpi_is_pnp_device(&d.ids) {
            continue;
        }
        // (1) physical_node_count — 0 for every pnp-eligible device
        // in this fixture family (no bound driver at fs_initcall).
        // (2) acpi_has_method(_CRS).
        if !d.has_method(ns, "_CRS") {
            continue;
        }
        // (3) pnpacpi_get_id.
        let pnpid = match pnpacpi_get_id(d) {
            None => continue,
            Some(id) => id,
        };
        // (4) !present — the scan pass already dropped these.
        // (5) pnp_alloc_dev(&pnpacpi_protocol, num, pnpid).
        if out.n == MAX_PNP_DEVS {
            return Err(AcpiErr::DevIdsLimit); // capacity
        }
        let i = out.n;
        let dev = &mut out.devs[i];
        *dev = PnpDev::blank();
        dev.number = i;
        // (6) active + capabilities.
        dev.active = d.enabled;
        dev.capabilities = PNP_READ;
        if d.has_method(ns, "_SRS") {
            dev.capabilities |= PNP_CONFIGURABLE;
        }
        if d.has_method(ns, "_DIS") {
            dev.capabilities |= PNP_DISABLE;
        }
        // dynamic_status/removable: no fixture device carries
        // _OST/_RMV-driven flags at this point ⇒ no WRITE/REMOVABLE.
        // (7) dev->name = acpi_device_bid (core.c:251) — the
        // pnp.bus_id ("KBD_"/"MOU_"/"LPT1"/"COM1" on this fixture
        // family), NOT the "%s:%02x" dev name; pnp core names the
        // struct device "%02x:%02x" from the protocol/number pair
        // (core.c:147) so this human field is not console-observable.
        let bid = d.bus_id_str();
        if bid.len() > PNP_NAME_BYTES - 1 {
            return Err(AcpiErr::DevIdsLimit); // strscpy truncation guard
        }
        dev.name[..bid.len()].copy_from_slice(bid);
        dev.name_len = bid.len();
        // (8) pnpacpi_parse_allocated_resource (active devices): the
        // rsparser consumer walk; its override warnings are returned
        // in `list.warns` for the caller to render IN ADD ORDER.
        dev.add_id(pnpid)?;
        if dev.active {
            let mut buf = [0u8; 256];
            if let Some(n) = crs_bytes(ns, regs, d, &mut buf)? {
                let list = walk_pnp_crs(&buf[..n], policy)?;
                // The walk's override warnings, in descriptor order
                // (upstream prints them inside the walk; all of one
                // device's legs precede the next device's).
                for w in &list.warns[..list.nwarn] {
                    warn(*w)?;
                }
                for r in list.res_iter() {
                    if dev.nres == MAX_PNP_RES {
                        return Err(AcpiErr::DevIdsLimit);
                    }
                    dev.res[dev.nres] = *r;
                    dev.nres += 1;
                }
            }
        }
        // (9) PNP_CONFIGURABLE ⇒ _PRS option walk: no fixture-family
        // pnp device is configurable (fixture-verified: none of the
        // four has _SRS); an attempted one is explicit out-of-model.
        if dev.capabilities & PNP_CONFIGURABLE != 0 && d.has_method(ns, "_PRS") {
            return Err(AcpiErr::DevMethodEval);
        }
        // (10) remaining isispnpidacpi ids ⇒ pnp_add_id.
        for k in 0..d.ids.n {
            let id = d.ids.id(k);
            if id == pnpid || !ispnpidacpi(id) {
                continue;
            }
            dev.add_id(id)?;
        }
        // (11) !active ⇒ pnp_init_resources: nres stays 0.
        // (12) pnp_add_device (dev_dbg only) + num++.
        out.n += 1;
    }
    Ok(())
}
