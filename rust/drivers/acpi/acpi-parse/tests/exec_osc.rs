//! Host differential cells for the AML `_OSC` evaluator (`exec.rs`)
//! and the negotiation legs (`osc.rs`) — F.9c-1.
//!
//! The PRIMARY anchor is the LIVE captured DSDT fixtures
//! (tests/fixtures/acpi, one per VM memory size): the actual QEMU
//! q35 `\_SB_.PCI0._OSC` bytecode the payload will execute in the VM
//! is executed here, and the expected grants are pinned against the
//! reference goldens (`acpi PNP0A08:00: _OSC:` trio + "OS native
//! features") and the config-derived request mask decoded from
//! tests/golden + the reference .config.

use acpi_parse::aml::{self, Kind, Namespace};
use acpi_parse::exec::{self, ArgVal, Val};
use acpi_parse::osc::{self, OscErr, OscEvent};
use acpi_parse::{checksum_ok, AcpiErr};

const FIX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../tests/fixtures/acpi/"
);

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

fn live_osc<'a>(ns: &'a Namespace<'static>) -> &'a aml::NsEntry<'static> {
    let e = ns.find("_SB_.PCI0._OSC").expect("live _OSC present");
    assert_eq!(e.kind, Kind::Method);
    assert_eq!(e.method().unwrap().0 & 7, 4);
    e
}

fn guid(s: &str) -> [u8; 16] {
    osc::guid_le(s).unwrap()
}

fn dq(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
}
fn put(buf: &mut [u8], i: usize, v: u32) {
    buf[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
}

/// The live q35 `_OSC` body is the exact QEMU AmlBuilder template
/// (117 bytes; `aml_int(0x1E)` AND-mask — native PCIe hotplug NOT
/// granted; inline mixed-endian GUID Buffer, no ToUUID opcode).
const LIVE_OSC_BODY: [u8; 117] = [
    0x8a, 0x6b, 0x00, 0x43, 0x44, 0x57, 0x31, 0xa0, 0x4e, 0x05, 0x93, 0x68, 0x11, 0x13, 0x0a, 0x10,
    0x5b, 0x4d, 0xdb, 0x33, 0xf7, 0x1f, 0x1c, 0x40, 0x96, 0x57, 0x74, 0x41, 0xc0, 0x3d, 0xd7, 0x66,
    0x8a, 0x6b, 0x0a, 0x04, 0x43, 0x44, 0x57, 0x32, 0x8a, 0x6b, 0x0a, 0x08, 0x43, 0x44, 0x57, 0x33,
    0x70, 0x43, 0x44, 0x57, 0x33, 0x60, 0x7b, 0x60, 0x0a, 0x1e, 0x60, 0xa0, 0x10, 0x92, 0x93, 0x69,
    0x01, 0x7d, 0x43, 0x44, 0x57, 0x31, 0x0a, 0x08, 0x43, 0x44, 0x57, 0x31, 0xa0, 0x13, 0x92, 0x93,
    0x43, 0x44, 0x57, 0x33, 0x60, 0x7d, 0x43, 0x44, 0x57, 0x31, 0x0a, 0x10, 0x43, 0x44, 0x57, 0x31,
    0x70, 0x60, 0x43, 0x44, 0x57, 0x33, 0xa1, 0x0c, 0x7d, 0x43, 0x44, 0x57, 0x31, 0x0a, 0x04, 0x43,
    0x44, 0x57, 0x31, 0xa4, 0x6b,
];

#[test]
fn guid_layout_is_mixed_endian() {
    // lib/uuid.c guid_parse / QEMU aml_touuid field order, anchored
    // against the live inline Buffer bytes above.
    assert_eq!(
        guid(osc::PCI_OSC_UUID),
        [
            0x5b, 0x4d, 0xdb, 0x33, 0xf7, 0x1f, 0x1c, 0x40, 0x96, 0x57, 0x74, 0x41, 0xc0, 0x3d,
            0xd7, 0x66
        ]
    );
    assert_eq!(
        osc::guid_le("0811B06E-4A27-44F9-8D60-3CBBC22E7B48").unwrap()[0],
        0x6e
    );
    assert!(osc::guid_le("nope").is_none());
}

#[test]
fn live_osc_body_matches_template() {
    // The fixture's method body must be exactly the template the
    // evaluator was scoped to (any QEMU firmware drift re-opens the
    // opcode-set decision — never silent).
    let ns = live_ns(2048);
    let m = live_osc(&ns);
    assert_eq!(m.method().unwrap().1, &LIVE_OSC_BODY[..]);
}

#[test]
fn live_osc_query_grant_masks_ltr() {
    // Query phase of the reference defconfig boot: support 0x11f
    // ([ExtendedConfig ASPM ClockPM Segments MSI HPX-Type3]),
    // control request PME|PCIeCap|LTR = 0x34 (calculate_control with
    // PCIEASPM=y, no HOTPLUG_PCI_PCIE/SHPC, PCIEAER/PCIE_DPC unset,
    // pci_aer_available()==false — reference .config verified).
    // QEMU grants ctrl & 0x1e = 0x14 and flags CDW1 |= 0x10
    // (capabilities masked); the query keeps QUERY_ENABLE.
    let ns = live_ns(2048);
    let m = live_osc(&ns);
    let mut g = guid(osc::PCI_OSC_UUID);
    let mut cap = [0u8; 12];
    put(&mut cap, 0, osc::OSC_QUERY_ENABLE);
    put(&mut cap, 1, 0x11f);
    put(&mut cap, 2, 0x34);
    let mut args = [
        ArgVal::Buf(&mut g[..]),
        ArgVal::Int(1),
        ArgVal::Int(3),
        ArgVal::Buf(&mut cap[..]),
    ];
    let r = exec::eval_method(m, &mut args).unwrap();
    assert!(matches!(r, Val::ArgBuf(3)));
    assert_eq!(
        dq(&cap, 0),
        osc::OSC_QUERY_ENABLE | osc::OSC_CAPABILITIES_MASK_ERROR
    );
    assert_eq!(dq(&cap, 1), 0x11f); // CDW2 untouched by the template
    assert_eq!(dq(&cap, 2), 0x14); // PME | PCIeCapability
                                   // Query-phase error check tolerates the masked bit (bus.c:251-256).
    assert!(!osc::osc_error_check(
        &[1, 0, 0, 0, 0x1f, 0x01, 0, 0, 0x34, 0, 0, 0],
        &cap
    ));
}

#[test]
fn live_osc_wrong_uuid_and_bad_revision() {
    let ns = live_ns(2048);
    let m = live_osc(&ns);
    // Unknown UUID: CDW1 |= OSC_INVALID_UUID_ERROR (0x4) — the
    // Else-branch Or(CDW1, 4, CDW1).
    let mut cap = [0u8; 12];
    put(&mut cap, 0, osc::OSC_QUERY_ENABLE);
    {
        let mut g = guid(osc::SB_OSC_UUID);
        let mut args = [
            ArgVal::Buf(&mut g[..]),
            ArgVal::Int(1),
            ArgVal::Int(3),
            ArgVal::Buf(&mut cap[..]),
        ];
        exec::eval_method(m, &mut args).unwrap();
    }
    assert_eq!(
        dq(&cap, 0),
        osc::OSC_QUERY_ENABLE | osc::OSC_INVALID_UUID_ERROR
    );
    assert_eq!(dq(&cap, 2), 0); // untouched
    assert!(osc::osc_error_check(
        &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &cap
    )); // invalid UUID ALWAYS fails (bus.c:266-274)

    // Revision != 1: CDW1 |= OSC_INVALID_REVISION_ERROR (0x8).
    let mut cap2 = [0u8; 12];
    put(&mut cap2, 0, osc::OSC_QUERY_ENABLE);
    put(&mut cap2, 2, 0x14);
    {
        let mut g = guid(osc::PCI_OSC_UUID);
        let mut args = [
            ArgVal::Buf(&mut g[..]),
            ArgVal::Int(2), // rev 2 != 1
            ArgVal::Int(3),
            ArgVal::Buf(&mut cap2[..]),
        ];
        exec::eval_method(m, &mut args).unwrap();
    }
    assert_eq!(
        dq(&cap2, 0),
        osc::OSC_QUERY_ENABLE | osc::OSC_INVALID_REVISION_ERROR
    );
    assert_eq!(dq(&cap2, 2), 0x14); // revision leg does not mask

    // Query-clear semantics (bus.c:258-261 "As a rule, fail only if
    // OSC_QUERY_ENABLE is set..."): masked/request bits are tolerated
    // once the query flag is gone — only INVALID_UUID fails then.
    assert!(!osc::osc_error_check(
        &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    ));
    assert!(osc::osc_error_check(
        &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    ));
    // Query phase + REQUEST_ERROR -> hard fail.
    assert!(osc::osc_error_check(
        &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    ));
    // Zero error bits never fail.
    assert!(!osc::osc_error_check(
        &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[0, 0, 0, 0, 0, 0, 0, 0, 0x14, 0, 0, 0]
    ));
}

#[test]
fn live_pci_negotiate_renders_the_golden_trio() {
    // The F.9c-1 golden contract on the LIVE method
    // (reference-defconfig-boot.log L185-L187 + L196):
    //   "_OSC: OS supports [ExtendedConfig ASPM ClockPM Segments MSI
    //    HPX-Type3]"  (support 0x11f decoded)
    //   "_OSC: platform does not support [LTR]"  (missing 0x20)
    //   "_OSC: OS now controls [PME PCIeCapability]"  (granted 0x14)
    // and #10 "OS native features: SHPCHotplug- PCIeHotplug- PME+
    // AER- DPC- LTR-" from the OSC_OWNER decode of the granted 0x14.
    let ns = live_ns(2048);
    let mut root = osc::PciRootOsc::default();
    let mut events: Vec<OscEvent> = Vec::new();
    let granted =
        osc::pci_osc_control_set(&ns, "_SB_.PCI0._OSC", &mut root, 0x11f, 0x34, &mut |e| {
            events.push(e)
        })
        .expect("negotiation succeeds on q35");
    assert_eq!(events, vec![OscEvent::PlatformDoesNotSupport(0x20)]);
    assert_eq!(granted, 0x14);
    assert_eq!(root.control_set, 0x14);
    assert_eq!(root.support_set, 0x11f);

    // The decode tables render the golden strings in order.
    let mut names = [""; 8];
    let n = osc::decode_names(0x11f, osc::PCI_OSC_SUPPORT_BITS, &mut names);
    assert_eq!(
        &names[..n],
        [
            "ExtendedConfig",
            "ASPM",
            "ClockPM",
            "Segments",
            "MSI",
            "HPX-Type3"
        ]
    );
    let n = osc::decode_names(0x14, osc::PCI_OSC_CONTROL_BITS, &mut names);
    assert_eq!(&names[..n], ["PME", "PCIeCapability"]);
    let n = osc::decode_names(0x20, osc::PCI_OSC_CONTROL_BITS, &mut names);
    assert_eq!(&names[..n], ["LTR"]);

    // OSC_OWNER(#10): native bits from the granted 0x14 — the
    // golden's SHPCHotplug- PCIeHotplug- PME+ AER- DPC- LTR-.
    let native = |bit: u32| (granted & bit) != 0;
    assert!(!native(osc::OSC_PCI_SHPC_NATIVE_HP_CONTROL));
    assert!(!native(osc::OSC_PCI_EXPRESS_NATIVE_HP_CONTROL));
    assert!(native(osc::OSC_PCI_EXPRESS_PME_CONTROL));
    assert!(!native(osc::OSC_PCI_EXPRESS_AER_CONTROL));
    assert!(!native(osc::OSC_PCI_EXPRESS_DPC_CONTROL));
    assert!(!native(osc::OSC_PCI_EXPRESS_LTR_CONTROL));

    // A re-negotiation of the SAME request: upstream re-runs the
    // query loop with ctrl reset to the full request (mask_in |=
    // control_set), so LTR is reported missing AGAIN, then the
    // already-granted early return fires with no set evaluation.
    let mut ev2 = Vec::new();
    let again = osc::pci_osc_control_set(&ns, "_SB_.PCI0._OSC", &mut root, 0x11f, 0x34, &mut |e| {
        ev2.push(e)
    })
    .unwrap();
    assert_eq!(again, 0x14);
    assert_eq!(ev2, vec![OscEvent::PlatformDoesNotSupport(0x20)]);
}

#[test]
fn live_platform_leg_has_no_sb_osc() {
    // Golden fact: `ACPI: \_SB_: platform _OSC: OS support mask
    // [002a7eee]` prints (bus.c:504) and the CONTROL-mask line does
    // NOT: the q35 `\_SB` has no `_OSC`, the handshake fails with
    // AE_NOT_FOUND and acpi_bus_osc_negotiate_platform_control
    // returns early (bus.c:506-508).
    let ns = live_ns(2048);
    assert!(ns.find("_SB_").is_some());
    assert!(ns.find("_SB_._OSC").is_none());
    let mut cap = [0u8; 8];
    put(&mut cap, 1, 0x2a_7eee);
    let r = osc::osc_handshake(&ns, "_SB_._OSC", osc::SB_OSC_UUID, 1, &mut cap);
    assert_eq!(r, Err(OscErr::NoMethod));
    // The feature mask the payload computes from config bits must
    // equal the golden's rendered value.
    assert_eq!(dq(&cap, 1), 0x2a_7eee);
}

/// Build `Scope(_SB){ Method(_OSC, 4) { body } }` for the
/// platform-shape cells (the live q35 DSDT has no `\_SB._OSC`).
fn sb_osc_dsdt(body: &[u8]) -> Vec<u8> {
    // Method := 14 PkgLength(5F4F5343) Flags body; PkgLength counts
    // nameseg+flags+body+itself.
    let mut meth = Vec::new();
    meth.push(0x14);
    let mlen = 4 + 1 + body.len() + 1;
    meth.push(mlen as u8); // 1-byte PkgLength (b0>>6 == 0)
    meth.extend_from_slice(b"_OSC");
    meth.push(0x04);
    meth.extend_from_slice(body);
    // Scope := 10 PkgLength(_SB_) body
    let mut out = Vec::new();
    out.push(0x10);
    out.push((4 + meth.len() + 1) as u8);
    out.extend_from_slice(b"_SB_");
    out.extend_from_slice(&meth);
    out
}

/// Platform-shaped `_OSC`: ack all support bits, no error bits —
/// the handshake's second (query-clear) evaluation and the
/// ACK-intersection legs.
fn sb_grant_all_body() -> Vec<u8> {
    // CreateDWordField(Arg3, 4, CDW2);
    // If(LEqual(Arg0, <SB guid buffer>)) { Store(0xFFFFFFFF, CDW2) }  // grants whatever was requested: CDW2 &= ret leaves cap untouched
    // Return(Arg3)
    let mut b = Vec::new();
    b.extend_from_slice(&[0x8a, 0x6b, 0x0a, 0x04, b'C', b'D', b'W', b'2']);
    // predicate buffer constant (SB uuid)
    let mut pred = Vec::new();
    pred.push(0x11);
    pred.push(0x13); // 1 + 2 + 16
    pred.push(0x0a);
    pred.push(0x10);
    pred.extend_from_slice(&guid(osc::SB_OSC_UUID));
    let mut eq = Vec::new();
    eq.push(0x93);
    eq.push(0x68);
    eq.extend_from_slice(&pred);
    let mut then = Vec::new();
    then.push(0x70); // Store(Ones, CDW2) -> field write keeps 0xFFFFFFFF
    then.push(0xff);
    then.extend_from_slice(b"CDW2");
    let iflen = 1 + eq.len() + then.len();
    b.push(0xa0);
    b.push(iflen as u8);
    b.extend_from_slice(&eq);
    b.extend_from_slice(&then);
    b.extend_from_slice(&[0xa4, 0x6b]);
    b
}

#[test]
fn platform_handshake_with_method_acks_control_line() {
    let body = sb_grant_all_body();
    let aml = sb_osc_dsdt(&body);
    let mut ns = Namespace::new();
    assert!(aml::parse_namespace(&aml, 1, &mut ns).is_ok());
    assert!(ns.find("_SB_._OSC").is_some());
    let mut cap = [0u8; 8];
    put(&mut cap, 1, 0x2a_7eee);
    let complained = osc::osc_handshake(&ns, "_SB_._OSC", osc::SB_OSC_UUID, 1, &mut cap).unwrap();
    assert!(!complained);
    // Everything acknowledged: the payload renders the SECOND
    // ("OS control mask") line from cap[1] — the bus.c:511 leg the
    // live q35 never reaches.
    assert_eq!(dq(&cap, 1), 0x2a_7eee);
}

#[test]
fn platform_handshake_zero_ack_short_circuits() {
    // A platform _OSC that grants NOTHING: CreateDWordField +
    // Store(Zero, CDW2) inside the UUID arm, so the returned ACK
    // bits are all clear; capbuf[i] &= retbuf[i] then zeroes
    // everything, `!test` -> out before the second evaluation
    // (bus.c:370-377). The handshake still Ok's; cap[1] == 0 renders
    // "[00000000]" upstream.
    let mut pred = Vec::new();
    pred.push(0x11);
    pred.push(0x13);
    pred.push(0x0a);
    pred.push(0x10);
    pred.extend_from_slice(&guid(osc::SB_OSC_UUID));
    let mut eq = Vec::new();
    eq.push(0x93);
    eq.push(0x68);
    eq.extend_from_slice(&pred);
    let then = vec![0x70u8, 0x00, b'C', b'D', b'W', b'2']; // Store(Zero, CDW2)
    let iflen = 1 + eq.len() + then.len();
    let mut body = vec![0x8au8, 0x6b, 0x0a, 0x04, b'C', b'D', b'W', b'2'];
    body.push(0xa0);
    body.push(iflen as u8);
    body.extend_from_slice(&eq);
    body.extend_from_slice(&then);
    body.extend_from_slice(&[0xa4, 0x6b]);
    let aml = sb_osc_dsdt(&body);
    let mut ns = Namespace::new();
    assert!(aml::parse_namespace(&aml, 1, &mut ns).is_ok());
    let mut cap = [0u8; 8];
    put(&mut cap, 1, 0x2a_7eee);
    let complained = osc::osc_handshake(&ns, "_SB_._OSC", osc::SB_OSC_UUID, 1, &mut cap).unwrap();
    assert!(!complained);
    assert_eq!(dq(&cap, 1), 0);
}

#[test]
fn out_of_model_opcodes_fail_loud() {
    // While-loop opcode, a missing Return, and a 3-arg method are
    // explicit errors — never a fabricated success.
    let mk = |name: &[u8; 4], nargs: u8, body: &[u8]| -> Vec<u8> {
        let mut m = Vec::new();
        m.push(0x14);
        m.push((4 + 1 + body.len() + 1) as u8);
        m.extend_from_slice(name);
        m.push(nargs);
        m.extend_from_slice(body);
        m
    };
    let mut ns = Namespace::new();
    let aml = mk(b"WHEL", 4, &[0xa2, 0x02, 0x01]); // While(One){}
    assert!(aml::parse_namespace(&aml, 1, &mut ns).is_ok());
    let m = ns.find("WHEL").unwrap();
    let mut g = guid(osc::PCI_OSC_UUID);
    let mut cap = [0u8; 12];
    let mut args = [
        ArgVal::Buf(&mut g[..]),
        ArgVal::Int(1),
        ArgVal::Int(3),
        ArgVal::Buf(&mut cap[..]),
    ];
    assert_eq!(
        exec::eval_method(m, &mut args).err(),
        Some(AcpiErr::AmlBadOpcode(0xA2))
    );

    // No Return in the body -> AmlNoReturnValue (the Store runs, but
    // the method never returns an object).
    let mut ns2 = Namespace::new();
    let aml2 = mk(b"NORE", 4, &[0x70, 0x01, 0x60]); // Store(One, Local0)
    assert!(aml::parse_namespace(&aml2, 1, &mut ns2).is_ok());
    let m2 = ns2.find("NORE").unwrap();
    let mut g2 = guid(osc::PCI_OSC_UUID);
    let mut cap2 = [0u8; 12];
    let mut args2 = [
        ArgVal::Buf(&mut g2[..]),
        ArgVal::Int(1),
        ArgVal::Int(3),
        ArgVal::Buf(&mut cap2[..]),
    ];
    assert_eq!(
        exec::eval_method(m2, &mut args2).err(),
        Some(AcpiErr::AmlNoReturnValue)
    );

    // A 3-arg method is rejected by the osc leg (AE_BAD_PARAMETER
    // family, never evaluated).
    let mut ns3 = Namespace::new();
    let aml3 = mk(b"THRE", 3, &[0xa4, 0x6b]);
    assert!(aml::parse_namespace(&aml3, 1, &mut ns3).is_ok());
    let _ = ns3.find("THRE").unwrap();
    let mut cap3 = [0u8; 12];
    put(&mut cap3, 2, 0x14);
    let mut root = osc::PciRootOsc::default();
    let r = osc::pci_osc_control_set(&ns3, "THRE", &mut root, 0x11f, 0x14, &mut |_| {});
    // THRE is not named _OSC... the leg looks the path up; it exists
    // with 3 args -> EvalFailed (4-arg check in eval_osc).
    assert_eq!(r, Err(OscErr::EvalFailed));

    // Missing method path -> NoMethod.
    let mut cap4 = [0u8; 12];
    put(&mut cap4, 2, 0x14);
    let mut root4 = osc::PciRootOsc::default();
    let r4 = osc::pci_osc_control_set(&ns3, "MISSING._OSC", &mut root4, 0x11f, 0x14, &mut |_| {});
    assert_eq!(r4, Err(OscErr::NoMethod));
}

#[test]
fn req_gate_blocks_without_pcic_cap() {
    // pci_osc_control_set's `req` leg (pci_root.c:402-406): ask for
    // PME ONLY -> the platform grants 0x4 (inside its 0x1e mask),
    // but OSC_PCI_EXPRESS_CAPABILITY_CONTROL is not in ctrl ->
    // "not requesting control; platform does not support" +
    // AE_SUPPORT, and osc_control_set stays untouched.
    let ns = live_ns(512);
    let mut root = osc::PciRootOsc::default();
    let mut ev = Vec::new();
    let r = osc::pci_osc_control_set(
        &ns,
        "_SB_.PCI0._OSC",
        &mut root,
        0x11f,
        osc::OSC_PCI_EXPRESS_PME_CONTROL,
        &mut |e| ev.push(e),
    );
    assert_eq!(r, Err(OscErr::Denied));
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0], OscEvent::NotRequestingControl(0x10));
    assert_eq!(root.control_set, 0);
    assert_eq!(root.support_set, 0x11f); // query DID run & recorded
}
