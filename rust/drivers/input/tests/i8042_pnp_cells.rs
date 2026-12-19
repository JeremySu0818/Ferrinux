//! F.11c host cells for the i8042 ACPI/PNP io-layer port
//! (`src/serio/i8042_pnp.rs` ≙ i8042-acpipnpio.h): the two pinned
//! device-id tables and the golden-family `i8042_pnp_init` walk —
//! the KBD (`PNP0303`/name `KBD`, ports 0x60+0x64, irq 1) and AUX
//! (`PNP0F13` device id vs the table's lowercase-`f` row, NO port
//! resources, irq 12) `PnpDev` fixtures replicate the pinned live
//! VM objects (docs/evidence + drivers/pnp/tests/pnpacpi_cells.rs
//! same fixtures), and the probes + `pnp_init_finish` reproduce
//! the golden L338 event payload byte-for-byte. The module global
//! `I8042_PNP` is shared, so the walk is ONE cell.
use acpi_parse::resources::{PnpRes, PnpResKind};
use input::serio::i8042::{self, I8042Event};
use input::serio::i8042_pnp;
use pnp::{PnpDev, MAX_PNP_IDS, MAX_PNP_RES};

fn blank_res() -> PnpRes {
    PnpRes {
        kind: PnpResKind::Bus,
        start: 0,
        end: 0,
        gsi: 0,
        trig: 0,
        pol: 0,
        share: 0,
        disabled: false,
    }
}

fn dev(name: &[u8], id: &[u8], res: &[PnpRes]) -> PnpDev {
    let mut d = PnpDev {
        name: [0; 16],
        name_len: 0,
        number: 0,
        active: true,
        capabilities: 0,
        ids: [[0; 8]; MAX_PNP_IDS],
        id_lens: [0; MAX_PNP_IDS],
        nids: 0,
        res: [blank_res(); MAX_PNP_RES],
        nres: 0,
        did: u32::MAX,
        status: pnp::PNP_READY,
        driver_bound: false,
        drvdata: 0,
    };
    d.name[..name.len()].copy_from_slice(name);
    d.name_len = name.len();
    d.ids[0][..id.len()].copy_from_slice(id);
    d.id_lens[0] = id.len();
    d.nids = 1;
    for (i, r) in res.iter().enumerate() {
        d.res[i] = *r;
    }
    d.nres = res.len();
    d
}

fn io(start: u64) -> PnpRes {
    PnpRes {
        kind: PnpResKind::Io,
        start,
        end: start,
        ..blank_res()
    }
}

fn irq(gsi: u32) -> PnpRes {
    PnpRes {
        kind: PnpResKind::Irq,
        gsi,
        ..blank_res()
    }
}

/// The pinned tables: row counts, 7-char rows, and the golden's
/// case spellings (the G1 names render the TABLE rows — `PNP0303`
/// and the lowercase-`f` `PNP0f13`).
#[test]
fn devid_tables_are_the_pinned_rows() {
    assert_eq!(i8042_pnp::PNP_KBD_DEVIDS.len(), 15);
    assert_eq!(i8042_pnp::PNP_AUX_DEVIDS.len(), 11);
    assert!(i8042_pnp::PNP_KBD_DEVIDS
        .iter()
        .any(|(i, _)| i[..] == b"PNP0303"[..]));
    assert!(i8042_pnp::PNP_AUX_DEVIDS
        .iter()
        .any(|(i, _)| i[..] == b"PNP0f13"[..]));
    assert!(i8042_pnp::PNP_KBD_DEVIDS.iter().all(|(i, _)| i.len() == 7));
    assert!(i8042_pnp::PNP_AUX_DEVIDS.iter().all(|(i, _)| i.len() == 7));
    // The pinned pnp-crate matcher crosses the case boundary
    // (device id `PNP0F13` vs the table row `PNP0f13`): the aux
    // probe is reached for the MOU object ONLY if this holds.
    let mou = dev(b"MOU", b"PNP0F13", &[irq(12)]);
    assert!(pnp::pnp_bus_match(i8042_pnp::PNP_AUX_DEVIDS, &mou));
    assert!(!pnp::pnp_bus_match(i8042_pnp::PNP_KBD_DEVIDS, &mou));
    let kbd = dev(b"KBD", b"PNP0303", &[io(0x60), io(0x64), irq(1)]);
    assert!(pnp::pnp_bus_match(i8042_pnp::PNP_KBD_DEVIDS, &kbd));
    assert!(!pnp::pnp_bus_match(i8042_pnp::PNP_AUX_DEVIDS, &kbd));
}

/// The golden-family walk: both probes + `pnp_init_finish` produce
/// the L338 event payload (names, regs, irqs, `both`), assign the
/// i8042 core's irqs, and fill the firmware ids; the AUX object's
/// ABSENT ports leave the KBD-discovered 0x60/0x64 intact (the
/// reason the golden line reads `at 0x60,0x64` even though the aux
/// probe runs last).
#[test]
fn golden_pnp_walk() {
    let kbd = dev(b"KBD", b"PNP0303", &[io(0x60), io(0x64), irq(1)]);
    let mou = dev(b"MOU", b"PNP0F13", &[irq(12)]);

    i8042_pnp::pnp_kbd_probe(&kbd, b"PNP0303");
    i8042_pnp::pnp_aux_probe(&mou, b"PNP0f13");
    assert_eq!(i8042_pnp::pnp_init_finish(), 0);

    // SAFETY: the module globals, read-only host asserts after
    // the (sole-cell) walk.
    unsafe {
        let st = &*core::ptr::addr_of!(i8042_pnp::I8042_PNP);
        assert_eq!(st.data_reg, 0x60);
        assert_eq!(
            st.command_reg, 0x64,
            "the aux probe's portless _CRS leaves the kbd regs"
        );
        assert_eq!(st.kbd_irq, 1);
        assert_eq!(st.aux_irq, 12);
        assert_eq!(&st.kbd_name[..st.kbd_name_len], b"PNP0303:KBD");
        assert_eq!(&st.aux_name[..st.aux_name_len], b"PNP0f13:MOU");
        assert_eq!(st.kbd_devices, 1);
        assert_eq!(st.aux_devices, 1);

        let core = &*core::ptr::addr_of!(i8042::I8042);
        assert_eq!(core.kbd_irq, 1);
        assert_eq!(core.aux_irq, 12);
        assert_eq!(&core.kbd_firmware[..core.kbd_fw_len], b"PNP: PNP0303");
        assert_eq!(&core.aux_firmware[..core.aux_fw_len], b"PNP: PNP0F13");

        // Exactly ONE console event: the L338 controller line
        // (no warnings on valid resources).
        assert_eq!(st.nevts, 1, "only the controller line");
        let I8042Event::PnpController {
            kbd_name,
            kbd_len,
            aux_name,
            aux_len,
            data_reg,
            command_reg,
            kbd_irq,
            aux_irq,
            both,
        } = st.events[0]
        else {
            panic!("expected PnpController at event 0");
        };
        assert_eq!(&kbd_name[..kbd_len], b"PNP0303:KBD");
        assert_eq!(&aux_name[..aux_len], b"PNP0f13:MOU");
        assert_eq!(data_reg, 0x60);
        assert_eq!(command_reg, 0x64);
        assert_eq!(kbd_irq, 1);
        assert_eq!(aux_irq, 12);
        assert!(both, "both families present → the comma legs");
    }
}
