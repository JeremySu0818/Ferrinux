//! Host differential cells for the pnpacpi add chain — F.10a.
//!
//! PRIMARY anchor: the LIVE captured DSDT fixtures + the golden
//! window L260-L262 (reference-m256-boot.log, golden #19):
//! `pnp: PnP ACPI init` / `ACPI: IRQ 4 override to edge(!), high(!)`
//! / `pnp: PnP ACPI: found 4 devices`; the four devices were
//! independently verified on the live q35 VM (KBD_ PNP0303, MOU_
//! PNP0f13, LPT1 PNP0400, COM1 PNP0501 — the only ids in the 251-row
//! acpi_pnp table). The IRQ-4 legs come from the live MADT-identity
//! io-apic model (edge/high mp_INT attrs vs the DSDT's level/low
//! descriptor).

use acpi_parse::aml::{self, Namespace};
use acpi_parse::checksum_ok;
use acpi_parse::devices;
use acpi_parse::exec::RegionOps;
use acpi_parse::resources::{IrqOverridePolicy, IrqWarn, PnpResKind};
use pnp::{pnpacpi_add_devices, PnpBus, PNP_READ};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tests/fixtures/acpi/");

fn live_ns(mib: u32) -> Namespace<'static> {
    let t = std::fs::read(format!("{FIX}dsdt-{mib}.aml")).expect("fixture present");
    assert!(checksum_ok(&t));
    let len = u32::from_le_bytes([t[4], t[5], t[6], t[7]]) as usize;
    assert_eq!(len, t.len());
    let body: &'static [u8] = Box::leak(t[36..].to_vec().into_boxed_slice());
    let mut ns: Namespace<'static> = Namespace::new();
    assert!(aml::parse_namespace(body, t[8], &mut ns).is_ok());
    ns
}

/// The live-region state (F.9c-2 fixture values + the HPET ID
/// register; see the acpi-parse devices_probe provenance notes).
struct LiveRegs {
    cfg: [u8; 12],
}

impl LiveRegs {
    fn boot() -> Self {
        LiveRegs {
            cfg: [
                0x0A, 0x0A, 0x0B, 0x0B, 0x00, 0x00, 0x00, 0x00, 0x0A, 0x0A, 0x0B, 0x0B,
            ],
        }
    }
}

impl RegionOps for LiveRegs {
    fn pci_cfg_read(
        &mut self,
        adrs: &[u32],
        reg: u64,
        bits: u8,
    ) -> Result<u64, acpi_parse::AcpiErr> {
        assert_eq!(adrs, &[0x001F_0000u32]);
        assert_eq!(bits, 8);
        assert!((0x60..0x6C).contains(&reg), "region window: {reg:#x}");
        Ok(self.cfg[reg as usize - 0x60] as u64)
    }
    fn pci_cfg_write(
        &mut self,
        adrs: &[u32],
        reg: u64,
        bits: u8,
        val: u64,
    ) -> Result<(), acpi_parse::AcpiErr> {
        assert_eq!(adrs, &[0x001F_0000u32]);
        assert_eq!(bits, 8);
        assert!((0x60..0x6C).contains(&reg));
        self.cfg[reg as usize - 0x60] = val as u8;
        Ok(())
    }
    fn sys_mem_read(&mut self, addr: u64, bits: u8) -> Result<u64, acpi_parse::AcpiErr> {
        assert_eq!(bits, 32);
        match addr {
            0xFED0_0000 => Ok(0x8086_a201),
            0xFED0_0004 => Ok(10_000_000),
            a => panic!("out-of-model sysmem read {a:#x}"),
        }
    }
}

/// The q35 policy the payload derives from the LIVE MADT/mp_irqs/
/// io-apic state: the MP table identity-maps ISA gsi 0..15 to pin
/// `gsi` with edge/high attributes (QEMU mp_INT rows), the Zen gate
/// never fires (Golden CPU is Intel), and no INT_SRC_OVR row is
/// consulted on this family (the gate passes on `!zen` alone).
struct Q35Policy;

impl IrqOverridePolicy for Q35Policy {
    fn dmi_match(&self, _row: usize) -> bool {
        false // QEMU board strings match no override_table entry
    }
    fn int_src_ovr(&self, _gsi: u32) -> bool {
        false // never consulted: zen()==false passes the gate
    }
    fn zen(&self) -> bool {
        false
    }
    fn override_irq(&self, gsi: u32) -> Option<(bool, bool)> {
        if gsi < 16 {
            Some((false, false)) // mp_INT identity row: edge, high
        } else {
            None // no mp entry: the override is silently skipped
        }
    }
    fn register_gsi(&self, gsi: u32) -> Option<u64> {
        if gsi < 16 {
            Some(u64::from(gsi)) // 8259-routed identity map (mp_INT)
        } else {
            panic!("out-of-model acpi_register_gsi gsi {gsi}: the q35 fixture's _CRS IRQs are ISA-routed only")
        }
    }
}

/// The golden #19 differential cell: the full `pnpacpi_init` add
/// pass over the live fixtures reproduces the found-4 set, order,
/// per-device object state and the single IRQ-4 warning.
#[test]
fn f10a_pnpacpi_add_chain() {
    for mib in [256u32, 512, 2048, 4096] {
        let ns = live_ns(mib);
        let mut regs = LiveRegs::boot();
        let mut set = devices::DeviceSet::new();
        let mut counters = devices::HidCounters::new();
        let n = devices::enumerate_devices(&ns, 1, &mut regs, &mut counters, &mut set)
            .expect("enumerate");
        assert_eq!(n, 35, "{mib}: present-device count (census)");

        let mut bus = PnpBus::new();
        let mut warns: Vec<IrqWarn> = Vec::new();
        pnpacpi_add_devices(&ns, &mut regs, &Q35Policy, &set, &mut bus, &mut |w| {
            warns.push(w);
            Ok(())
        })
        .unwrap_or_else(|e| panic!("{mib}: pnpacpi add failed: {e:?}"));

        // Golden L262: "pnp: PnP ACPI: found 4 devices".
        assert_eq!(bus.n, 4, "{mib}: found count");

        // Add order = namespace DFS: KBD_, MOU_, LPT1, COM1 (golden
        // L261's IRQ-4 leg sits inside this window, during COM1).
        // The NAME column is the `pnp->name` = `acpi_device_bid`
        // value AFTER `acpi_device_get_busid`'s trailing-underscore
        // cleanup (scan.c:1266-1271): the AML-padded "KBD_"/"MOU_"
        // recover "KBD"/"MOU" — the very strings the golden i8042
        // line prints ("[PNP0303:KBD,PNP0f13:MOU]").
        type ResRow = (PnpResKind, u64, u32);
        type ExpectRow<'a> = (&'a str, &'a str, &'a [ResRow]);
        let expect: [ExpectRow; 4] = [
            (
                "KBD",
                "PNP0303",
                &[
                    (PnpResKind::Io, 0x60, 0),
                    (PnpResKind::Io, 0x64, 0),
                    (PnpResKind::Irq, 1, 1),
                ],
            ),
            ("MOU", "PNP0F13", &[(PnpResKind::Irq, 12, 12)]),
            (
                "LPT1",
                "PNP0400",
                &[(PnpResKind::Io, 0x378, 0), (PnpResKind::Irq, 7, 7)],
            ),
            (
                "COM1",
                "PNP0501",
                &[(PnpResKind::Io, 0x3f8, 0), (PnpResKind::Irq, 4, 4)],
            ),
        ];
        for (i, (name, id, res)) in expect.into_iter().enumerate() {
            let d = &bus.devs[i];
            assert_eq!(
                d.name_str(),
                name.as_bytes(),
                "{mib}: dev {i} name (bus_id)",
            );
            assert_eq!(d.number, i, "{mib}: dev {i} number");
            let mut buf = [0u8; 5];
            d.bus_id(&mut buf);
            assert_eq!(
                core::str::from_utf8(&buf).unwrap(),
                format!("00:{i:02x}"),
                "{mib}: dev {i} bus id"
            );
            assert!(d.active, "{mib}: dev {i} active (enabled)");
            assert_eq!(d.capabilities, PNP_READ, "{mib}: dev {i} capabilities");
            assert_eq!(d.nids, 1, "{mib}: dev {i} id count");
            assert_eq!(d.id(0), id.as_bytes(), "{mib}: dev {i} id");
            assert_eq!(d.nres, res.len(), "{mib}: dev {i} resource count");
            for (j, (kind, start, gsi)) in res.iter().enumerate() {
                assert_eq!(d.res[j].kind, *kind, "{mib}: dev {i} res {j} kind");
                assert_eq!(d.res[j].start, *start, "{mib}: dev {i} res {j} start");
                assert_eq!(d.res[j].gsi, *gsi, "{mib}: dev {i} res {j} gsi");
                if *kind == PnpResKind::Irq {
                    // The final (post-override) attributes: the q35
                    // identity mp table is edge/high for all rows.
                    assert_eq!(d.res[j].trig, 1, "{mib}: dev {i} res {j} trig");
                    assert_eq!(d.res[j].pol, 0, "{mib}: dev {i} res {j} pol");
                }
            }
        }

        // IRQ legs carry their descriptor sharing: only COM1's IRQ4
        // was _SHARED (rsparser consumer).
        assert_eq!(bus.devs[3].res[1].share, 1, "{mib}: COM1 irq shared");
        assert_eq!(bus.devs[0].res[2].share, 0, "{mib}: KBD irq exclusive");

        // Golden L261: exactly one warning, `ACPI: IRQ 4 override to
        // edge(!), high(!)`: final edge/high vs the DSDT descriptor's
        // level/low ⇒ both marks.
        assert_eq!(warns.len(), 1, "{mib}: override warning count");
        assert_eq!(
            warns[0],
            IrqWarn {
                gsi: 4,
                level: false,
                low: false,
                trig_mark: true,
                pol_mark: true,
            },
            "{mib}: IRQ-4 warning fields"
        );
    }
}

/// `ispnpidacpi` (pnpacpi/core.c:29-43) pinned table: three ALPHA +
/// four UPPER-HEX, exactly 7.
#[test]
fn ispnpi_acpi_forms() {
    assert!(pnp::ispnpidacpi(b"PNP0303"));
    assert!(pnp::ispnpidacpi(b"QEM0002")); // form-general: any 3A+4H passes
    assert!(!pnp::ispnpidacpi(b"ACPI0010")); // 8 bytes: never an ISA form
    assert!(!pnp::ispnpidacpi(b"pnp0303")); // lowercase ALPHA fails
    assert!(!pnp::ispnpidacpi(b"PNP0f13")); // lowercase hex fails
    assert!(!pnp::ispnpidacpi(b"PNP0G13")); // 'G' not hex
}
