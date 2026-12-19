//! `drivers/input/serio/i8042-acpipnpio.h` — the ACPI/PNP io-layer
//! half of the i8042 driver: the `i8042_pnp_kbd_driver`/
//! `i8042_pnp_aux_driver` id tables, the two probe bodies that
//! harvest the controller's resources from the PnP device objects
//! (:1510-1557), and `i8042_pnp_init` (:1627-1726) with its
//! golden L338 `PNP: PS/2 Controller [...]` print and the
//! invalid-port / missing-irq warning legs.
//!
//! File-scope state (`i8042_pnp_data_reg` … the `pnp_data_busted`
//! local) lives in [`I8042_PNP`]; the console-visible prints
//! (`pr_info`/`pr_warn`) push [`I8042Event`] variants onto the i8042
//! module's shared event channel, so the payload renders them in
//! production order from ONE drain loop.
//!
//! Model notes (pinned v7.3.9):
//! - The driver CORES (`pnp_register_driver`/`pnp_device_probe`)
//!   are the base dd core + the drivers/pnp crate (the F.11a
//!   precedent): this module supplies the two id tables (the
//!   `match_device` input) and the probe bodies; the payload's
//!   `pnp_bus_match`/`pnp_bus_probe` shims dispatch by driver
//!   identity (the recorded direct-call deviation, design §4).
//! - `pnp_port_valid`/`pnp_port_len` read the `PnpDev` resources
//!   through the pnp crate's `pnp_port_index` (the nth NON-disabled
//!   Io entry). C's `pnp_get_resource` indexes the type list
//!   INCLUDING disabled entries; the pinned firmware family carries
//!   no disabled IO resources, so the two indexings coincide here
//!   (recorded; a disabled-resource family would need the C
//!   counting — tracked in docs/inventory/08).
//! - `x86_platform.legacy.i8042 == X86_LEGACY_I8042_EXPECTED_
//!   PRESENT` and `i8042_nopnp == false` (module defaults on this
//!   family; the DMI quirk table has no QEMU entry — the
//!   `i8042_check_quirks` no-match leg is modeled as the all-
//!   defaults state, the table port itself tracked as an
//!   obligation in docs/inventory/08).
//! - `i8042_pnp_registered`/`i8042_pnp_aux_registered` (the
//!   unregister bookkeeping) are state-only: `i8042_pnp_exit`'s
//!   driver-unregister legs never run on this boot.

use crate::serio::i8042::{self, I8042Event};

/// ≙ `pnp_kbd_devids` (i8042-acpipnpio.h:1562-1579). The `driver_
/// data` column is the pnp `match_device` pair's u32 (all-zero for
/// this table — the probes never read it).
pub const PNP_KBD_DEVIDS: &[(&[u8; 7], u32)] = &[
    (b"PNP0300", 0),
    (b"PNP0301", 0),
    (b"PNP0302", 0),
    (b"PNP0303", 0),
    (b"PNP0304", 0),
    (b"PNP0305", 0),
    (b"PNP0306", 0),
    (b"PNP0309", 0),
    (b"PNP030a", 0),
    (b"PNP030b", 0),
    (b"PNP0320", 0),
    (b"PNP0343", 0),
    (b"PNP0344", 0),
    (b"PNP0345", 0),
    (b"CPQA0D7", 0),
];

/// ≙ `pnp_aux_devids` (:1596-1607+). The `PNP0fXX` spellings are
/// the table's OWN case (the golden L338 name renders the matched
/// row, not the device id: `PNP0f13` with lowercase `f` against a
/// `PNP0F13` device id — the case-insensitive match is
/// `pnp::compare_pnp_id`'s `toupper` leg, driver.c:16-27).
pub const PNP_AUX_DEVIDS: &[(&[u8; 7], u32)] = &[
    (b"AUI0200", 0),
    (b"FJC6000", 0),
    (b"FJC6001", 0),
    (b"PNP0f03", 0),
    (b"PNP0f0b", 0),
    (b"PNP0f0e", 0),
    (b"PNP0f12", 0),
    (b"PNP0f13", 0),
    (b"PNP0f19", 0),
    (b"PNP0f1c", 0),
    (b"SYN0801", 0),
];

/// The C `static char i8042_pnp_kbd_name[32]`/`i8042_pnp_aux_
/// name[32]`.
const NAME_BYTES: usize = 32;

/// The i8042-acpipnpio.h file scope.
pub struct PnpState {
    /// `i8042_pnp_data_reg`/`i8042_pnp_command_reg` (0 = not
    /// discovered yet).
    pub data_reg: u32,
    pub command_reg: u32,
    /// `i8042_pnp_kbd_irq`/`i8042_pnp_aux_irq`.
    pub kbd_irq: u32,
    pub aux_irq: u32,
    pub kbd_name: [u8; NAME_BYTES],
    pub kbd_name_len: usize,
    pub aux_name: [u8; NAME_BYTES],
    pub aux_name_len: usize,
    /// `i8042_pnp_kbd_devices`/`i8042_pnp_aux_devices` counters.
    pub kbd_devices: usize,
    pub aux_devices: usize,
    pub nevts: usize,
    pub events: [I8042Event; 8],
}

impl PnpState {
    pub const fn new() -> Self {
        PnpState {
            data_reg: 0,
            command_reg: 0,
            kbd_irq: 0,
            aux_irq: 0,
            kbd_name: [0; NAME_BYTES],
            kbd_name_len: 0,
            aux_name: [0; NAME_BYTES],
            aux_name_len: 0,
            kbd_devices: 0,
            aux_devices: 0,
            nevts: 0,
            events: [I8042Event::WarnKeylock; 8],
        }
    }
}

impl Default for PnpState {
    fn default() -> Self {
        Self::new()
    }
}

/// The module global (C file scope; process-context boot era only).
pub static mut I8042_PNP: PnpState = PnpState::new();

fn push_evt(e: I8042Event) {
    // SAFETY: module-global access per the documented discipline;
    // the PNP legs run only in the process-context initcall cell.
    unsafe {
        let st = &mut *core::ptr::addr_of_mut!(I8042_PNP);
        if let Some(slot) = st.events.get_mut(st.nevts) {
            *slot = e;
            st.nevts += 1;
        } else {
            panic!("i8042/pnp: event overflow ({} events)", st.nevts);
        }
    }
}

/// Consume the events produced since the last drain (the payload's
/// render loop; same discipline as the i8042 module's channel).
///
/// # Safety
/// Process context, sole writer/driver of this boot era.
pub fn drain_events<F: FnMut(I8042Event)>(mut f: F) {
    // SAFETY: single boot thread, the render slot owns the drain.
    unsafe {
        let st = &mut *core::ptr::addr_of_mut!(I8042_PNP);
        for i in 0..st.nevts {
            f(st.events[i]);
        }
        st.nevts = 0;
    }
}

/// The `scnprintf(i8042_pnp_kbd_name, 32, "%s%s%s", did->id,
/// strlen(name) ? ":" : "", name)` leg (:1531/:1550). `table_id`
/// is the MATCHED driver-table row (the golden's case), `name` the
/// `pnp_dev_name` (the ACPI `bus_id`, e.g. "KBD").
fn fmt_pnp_name(table_id: &[u8], name: &[u8], out: &mut [u8; NAME_BYTES]) -> usize {
    let mut n = 0usize;
    for b in table_id {
        if n < NAME_BYTES {
            out[n] = *b;
            n += 1;
        }
    }
    if !name.is_empty() {
        if n < NAME_BYTES {
            out[n] = b':';
            n += 1;
        }
        for b in name {
            if n < NAME_BYTES {
                out[n] = *b;
                n += 1;
            }
        }
    }
    n
}

/// `i8042_pnp_id_to_string` (:1498-1508): `"PNP:"` then one
/// `" %s"` per id in the device's pnp id list (`pnp_add_id` order,
/// the primary pnpid first), seq_buf truncation.
fn id_to_string(dev: &pnp::PnpDev, dst: &mut [u8; i8042::FIRMWARE_BYTES]) -> usize {
    let mut n = 0usize;
    let put = |s: &[u8], dst: &mut [u8; i8042::FIRMWARE_BYTES], n: &mut usize| {
        for b in s {
            if *n < dst.len() {
                dst[*n] = *b;
            }
            *n += 1;
        }
    };
    put(b"PNP:", dst, &mut n);
    for i in 0..dev.nids {
        put(b" ", dst, &mut n);
        put(dev.id(i), dst, &mut n);
    }
    // seq_buf keeps at most dst_size bytes; report the kept prefix.
    n.min(i8042::FIRMWARE_BYTES)
}

/// Port validity + the `pnp_port_len(dev, i) == 1` gate: returns
/// the start when the index-th valid Io resource is exactly one
/// byte wide.
fn port_len1_start(dev: &pnp::PnpDev, index: usize) -> Option<u32> {
    let i = pnp::pnp_port_index(dev, index)?;
    let r = dev.res[i];
    if r.end - r.start + 1 == 1 {
        Some(r.start as u32)
    } else {
        None
    }
}

/// `i8042_pnp_kbd_probe` (i8042-acpipnpio.h:1510-1535). Called by
/// the payload's `pnp_bus_probe` shim with the matched table row
/// id; the C `device_set_wakeup_enable` leg is PM-era honest
/// absence (recorded in docs/inventory/08).
pub fn pnp_kbd_probe(dev: &pnp::PnpDev, table_id: &[u8]) {
    // SAFETY: process-context initcall era, sole writer.
    let st = unsafe { &mut *core::ptr::addr_of_mut!(I8042_PNP) };
    if let Some(v) = port_len1_start(dev, 0) {
        st.data_reg = v;
    }
    if let Some(v) = port_len1_start(dev, 1) {
        st.command_reg = v;
    }
    if let Ok(q) = pnp::pnp_irq(dev, 0) {
        st.kbd_irq = q;
    }
    st.kbd_name_len = fmt_pnp_name(table_id, dev.name_str(), &mut st.kbd_name);
    // `i8042_pnp_id_to_string(dev->id, i8042_kbd_firmware_id, ...)`
    // → the i8042 core's firmware id (consumed by the psmouse PNP
    // id legs, e.g. focaltech's serio fwid match).
    let mut fw = [0u8; i8042::FIRMWARE_BYTES];
    let fw_len = id_to_string(dev, &mut fw);
    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(i8042::I8042);
        core.kbd_firmware = fw;
        core.kbd_fw_len = fw_len;
    }
    st.kbd_devices += 1;
}

/// `i8042_pnp_aux_probe` (:1537-1557).
pub fn pnp_aux_probe(dev: &pnp::PnpDev, table_id: &[u8]) {
    // SAFETY: as `pnp_kbd_probe`.
    let st = unsafe { &mut *core::ptr::addr_of_mut!(I8042_PNP) };
    if let Some(v) = port_len1_start(dev, 0) {
        st.data_reg = v;
    }
    if let Some(v) = port_len1_start(dev, 1) {
        st.command_reg = v;
    }
    if let Ok(q) = pnp::pnp_irq(dev, 0) {
        st.aux_irq = q;
    }
    st.aux_name_len = fmt_pnp_name(table_id, dev.name_str(), &mut st.aux_name);
    let mut fw = [0u8; i8042::FIRMWARE_BYTES];
    let fw_len = id_to_string(dev, &mut fw);
    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(i8042::I8042);
        core.aux_firmware = fw;
        core.aux_fw_len = fw_len;
    }
    st.aux_devices += 1;
}

/// The `i8042_pnp_init` tail (:1646-1726), run by the payload
/// AFTER both `pnp_register_driver` legs (the probe legs above ran
/// inside them). Returns the C `err` (0 on this family; the
/// no-controller branch's -ENODEV arms are `x86_platform.legacy`
/// values outside `EXPECTED_PRESENT` — recorded model default).
pub fn pnp_init_finish() -> i32 {
    // SAFETY: process-context initcall era (the module docs).
    let st = unsafe { &mut *core::ptr::addr_of_mut!(I8042_PNP) };

    if st.kbd_devices == 0 && st.aux_devices == 0 {
        // :1646-1663: `i8042_pnp_exit()` (the unregister legs are
        // state-only here — no devices bound, nothing to detach),
        // x86: both prints, return 0 (the ports are then probed
        // directly with the legacy irq defaults).
        push_evt(I8042Event::PnpNoController);
        push_evt(I8042Event::PnpProbingDirect);
        return 0;
    }

    // :1672-1676: the golden L338 line. The comma legs key on
    // BOTH families being present; the irq strings are only built
    // when the matching family is.
    push_evt(I8042Event::PnpController {
        kbd_name: st.kbd_name,
        kbd_len: st.kbd_name_len,
        aux_name: st.aux_name,
        aux_len: st.aux_name_len,
        data_reg: st.data_reg,
        command_reg: st.command_reg,
        kbd_irq: st.kbd_irq,
        aux_irq: st.aux_irq,
        both: st.kbd_devices > 0 && st.aux_devices > 0,
    });

    // :1685-1717: the invalid-port / missing-irq fix-up legs
    // (never fire on the pinned firmware family; fully ported so
    // a disagreeing family behaves like C instead of silently).
    let mut pnp_data_busted = false;
    if ((st.data_reg & !0xf) == (!0xf & i8042::I8042_DATA_REG as u32) && st.data_reg != 0x60)
        || st.data_reg == 0
    {
        push_evt(I8042Event::PnpWarnInvalid {
            data: true,
            reg: st.data_reg,
            def: i8042::I8042_DATA_REG as u32,
        });
        st.data_reg = i8042::I8042_DATA_REG as u32;
        pnp_data_busted = true;
    }
    if ((st.command_reg & !0xf) == (!0xf & i8042::I8042_COMMAND_REG as u32)
        && st.command_reg != 0x64)
        || st.command_reg == 0
    {
        push_evt(I8042Event::PnpWarnInvalid {
            data: false,
            reg: st.command_reg,
            def: i8042::I8042_COMMAND_REG as u32,
        });
        st.command_reg = i8042::I8042_COMMAND_REG as u32;
        pnp_data_busted = true;
    }
    // `!i8042_nokbd`/`!i8042_noaux` — the module defaults (false)
    // on this family (the quirk legs are the recorded defaults
    // state, module docs).
    if st.kbd_irq == 0 {
        push_evt(I8042Event::PnpWarnNoKbdIrq {
            def: i8042::I8042_KBD_IRQ,
        });
        st.kbd_irq = i8042::I8042_KBD_IRQ;
        pnp_data_busted = true;
    }
    if st.aux_irq == 0 {
        if !pnp_data_busted && st.kbd_irq != 0 {
            push_evt(I8042Event::PnpWarnAuxDisabled);
            // `i8042_noaux = true` — the module's `i8042_noaux()`
            // is the recorded false; a family reaching THIS leg
            // would need the noaux flag for the probe legs to
            // agree with C — explicit out-of-model, never a
            // silent continue.
            unimplemented!(
                "i8042/pnp: AUX-irq-disabled leg (i8042_noaux flip) — tracked in docs/inventory/08"
            );
        } else {
            push_evt(I8042Event::PnpWarnNoAuxIrq {
                def: i8042::I8042_AUX_IRQ,
            });
            st.aux_irq = i8042::I8042_AUX_IRQ;
        }
    }

    // :1725-1726: the i8042.c `i8042_kbd_irq`/`i8042_aux_irq`
    // assignments (the core's port-create/request_irq consumers).
    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(i8042::I8042);
        core.kbd_irq = st.kbd_irq;
        core.aux_irq = st.aux_irq;
    }
    0
}
