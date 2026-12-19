//! F.13c host cells: `acpi_get_sleep_type_data` (hwxface.c:335-444)
//! — the `\_Sx_` Package validity switch over the FOUR LIVE fixture
//! DSDTs (design §6.1: "sleep-state package validity table from the
//! LIVE fixtures, all 4 mibs") plus the synthetic shapes the switch
//! needs pinioned (single-DWORD form, empty package, non-Package
//! object, non-Integer elements, state bounds, `Zero`-element
//! packages).

use acpi_acpica::hwxface::get_sleep_type_data;
use acpi_acpica::AStatus;
use acpi_parse::aml::{self, Namespace};

const FIX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../tests/fixtures/acpi/"
);

const MIBS: [u32; 4] = [256, 512, 2048, 4096];

fn live_ns(mib: u32) -> Namespace<'static> {
    let t = std::fs::read(format!("{FIX}dsdt-{mib}.aml")).expect("fixture present");
    assert!(acpi_parse::checksum_ok(&t));
    let body: &'static [u8] = Box::leak(t[36..].to_vec().into_boxed_slice());
    let mut ns: Namespace<'static> = Namespace::new();
    assert!(aml::parse_namespace(body, t[8], &mut ns).is_ok());
    ns
}

/// The LIVE fixture table (identical across all four SeaBIOS/q35
/// memory shapes; cross-checked against the boot probe capture
/// docs/evidence/f13-sci-pm1-gpe/probe-capture-boot.log):
/// `\_S0_`/`\_S1_`/`\_S2_` ABSENT (AE_NOT_FOUND — optional);
/// `\_S3_` = Package(4){1,1,0,0} ⇒ SLP_TYP (1,1);
/// `\_S4_` = Package(4){2,2,0,0} ⇒ (2,2);
/// `\_S5_` = Package(4){Zero×4} ⇒ (0,0) — AML `Zero` elements are
/// Integer objects, so the type gate PASSES.
#[test]
fn sleep_type_validity_table_live_fixtures() {
    for mib in MIBS {
        let ns = live_ns(mib);
        // sleep.c never queries S0; the fixture has no \_S0_ anyway.
        assert_eq!(
            get_sleep_type_data(0, &ns, 2),
            Err(AStatus::NotExist),
            "mib {mib}: \\_S0_"
        );
        assert_eq!(
            get_sleep_type_data(1, &ns, 2),
            Err(AStatus::NotExist),
            "mib {mib}: \\_S1_ must be ABSENT (suspend loop stays invalid)"
        );
        assert_eq!(
            get_sleep_type_data(2, &ns, 2),
            Err(AStatus::NotExist),
            "mib {mib}: \\_S2_"
        );
        assert_eq!(get_sleep_type_data(3, &ns, 2), Ok((1, 1)), "mib {mib}: S3");
        assert_eq!(get_sleep_type_data(4, &ns, 2), Ok((2, 2)), "mib {mib}: S4");
        assert_eq!(get_sleep_type_data(5, &ns, 2), Ok((0, 0)), "mib {mib}: S5");
    }
}

/// hwxface.c:343-345: `sleep_state > ACPI_S_STATES_MAX` (5) ⇒
/// AE_BAD_PARAMETER before any namespace touch.
#[test]
fn sleep_type_state_bounds() {
    let ns = live_ns(2048);
    assert_eq!(get_sleep_type_data(6, &ns, 2), Err(AStatus::BadParameter));
    assert_eq!(
        get_sleep_type_data(u8::MAX, &ns, 2),
        Err(AStatus::BadParameter)
    );
}

/// The single-integer DWORD form (hwxface.c:406-415):
/// `a = (u8)value`, `b = (u8)(value >> 8)`.
#[test]
fn sleep_type_single_dword_form() {
    // Name(\_S1_, Package(0x01) { DWordData(0x0C, AML_DWORD_OP) 0x0102 })
    let aml: &[u8] = &[
        0x08, b'_', b'S', b'1', b'_', 0x12, 0x07, 0x01, 0x0C, 0x02, 0x01, 0x00, 0x00,
    ];
    let mut ns = Namespace::new();
    amlmod_parse(aml, &mut ns);
    assert_eq!(get_sleep_type_data(1, &ns, 2), Ok((0x02, 0x01)));
}

/// An empty Package ⇒ AE_AML_PACKAGE_LIMIT (hwxface.c:401-404).
#[test]
fn sleep_type_empty_package_is_limit() {
    // Name(\_S2_, Package(0x00) {})
    let aml: &[u8] = &[0x08, b'_', b'S', b'2', b'_', 0x12, 0x02, 0x00];
    let mut ns = Namespace::new();
    amlmod_parse(aml, &mut ns);
    assert_eq!(get_sleep_type_data(2, &ns, 2), Err(AStatus::Limit));
}

/// A non-Package `\_Sx_` object ⇒ AE_AML_OPERAND_TYPE
/// (hwxface.c:385-391).
#[test]
fn sleep_type_non_package_object_is_operand_type() {
    // Name(\_S2_, One)
    let aml: &[u8] = &[0x08, b'_', b'S', b'2', b'_', 0x01];
    let mut ns = Namespace::new();
    amlmod_parse(aml, &mut ns);
    assert_eq!(get_sleep_type_data(2, &ns, 2), Err(AStatus::OperandType));
}

/// Element type gate: count 1 validates element[0], count >= 2
/// validates elements[0..2] ONLY (hwxface.c:406-427) — a NameSeg
/// element is not an Integer; a BAD element [2] must NOT be seen.
#[test]
fn sleep_type_non_integer_element_gates() {
    // Name(\_S3_, Package(0x01) { \FOO_ })
    let a1: &[u8] = &[
        0x08, b'_', b'S', b'3', b'_', 0x12, 0x06, 0x01, b'F', b'O', b'O', b'_',
    ];
    let mut ns = Namespace::new();
    amlmod_parse(a1, &mut ns);
    assert_eq!(
        get_sleep_type_data(3, &ns, 2),
        Err(AStatus::OperandType),
        "count-1 element[0] non-Integer"
    );

    // Name(\_S3_, Package(0x02) { One, \FOO_ })
    let a2: &[u8] = &[
        0x08, b'_', b'S', b'3', b'_', 0x12, 0x07, 0x02, 0x01, b'F', b'O', b'O', b'_',
    ];
    let mut ns = Namespace::new();
    amlmod_parse(a2, &mut ns);
    assert_eq!(
        get_sleep_type_data(3, &ns, 2),
        Err(AStatus::OperandType),
        "count-2 element[1] non-Integer"
    );

    // Name(\_S3_, Package(0x03) { One, Byte 0x07, \FOO_ }) — valid
    // [0..2] ⇒ Ok((1,7)); the BAD element [2] is never validated.
    let a3: &[u8] = &[
        0x08, b'_', b'S', b'3', b'_', 0x12, 0x09, 0x03, 0x01, 0x0A, 0x07, b'F', b'O', b'O', b'_',
    ];
    let mut ns = Namespace::new();
    amlmod_parse(a3, &mut ns);
    assert_eq!(get_sleep_type_data(3, &ns, 2), Ok((1, 7)));
}

/// The S5 fixture shape as a synthetic pin: FOUR `Zero` elements
/// (AML opcode 0x00) are Integer(0) objects ⇒ Ok((0,0)).
#[test]
fn sleep_type_zero_elements_are_integers() {
    // Name(\_S5_, Package(0x04) { Zero, Zero, Zero, Zero })
    let aml: &[u8] = &[
        0x08, b'_', b'S', b'5', b'_', 0x12, 0x06, 0x04, 0x00, 0x00, 0x00, 0x00,
    ];
    let mut ns = Namespace::new();
    amlmod_parse(aml, &mut ns);
    assert_eq!(get_sleep_type_data(5, &ns, 2), Ok((0, 0)));
}

fn amlmod_parse<'a>(aml_body: &'a [u8], ns: &mut Namespace<'a>) {
    aml::parse_namespace(aml_body, 2, ns).expect("synthetic term parses");
}
