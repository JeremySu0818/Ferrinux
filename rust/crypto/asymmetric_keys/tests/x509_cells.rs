//! Host cells for the shipped regdb certificates: parse
//! both pinned certs and check the proposed descriptions
//! match the golden `Loaded X.509 cert` prints.

use asymmetric_keys::certs::SHIPPED_REGDB_CERTS;
use asymmetric_keys::{parse_certificate, x509_load_certificate_list, Keyring};

#[test]
fn shipped_certs_parse_with_expected_descriptions() {
    let mut keyring = Keyring::alloc(b".builtin_regdb_keys").unwrap();
    let mut descs = [([0u8; 128], 0usize); 8];
    let loaded = x509_load_certificate_list(SHIPPED_REGDB_CERTS, &mut keyring, &mut descs)
        .expect("shipped certs parse");
    assert_eq!(loaded, 2);
    assert_eq!(&descs[0].0[..descs[0].1], b"sforshee: 00b28ddf47aef9cea7");
    assert_eq!(
        &descs[1].0[..descs[1].1],
        b"wens: 61c038651aabdcf94bd0ac7ff06c7248db18c600"
    );
    assert_eq!(keyring.n_entries, 2);
}

#[test]
fn first_cert_fields() {
    let cert = parse_certificate(&SHIPPED_REGDB_CERTS[..680]).unwrap();
    assert_eq!(&cert.subject[..cert.subject_len], b"sforshee");
    assert_eq!(
        &cert.raw_serial[..cert.raw_serial_len],
        &[0x00, 0xb2, 0x8d, 0xdf, 0x47, 0xae, 0xf9, 0xce, 0xa7]
    );
    assert!(cert.raw_skid.is_none());
    assert_eq!(
        &cert.key_algo_oid[..cert.key_algo_len],
        b"1.2.840.113549.1.1.1"
    );
}

#[test]
fn second_cert_fields() {
    let cert = parse_certificate(&SHIPPED_REGDB_CERTS[680..]).unwrap();
    assert_eq!(&cert.subject[..cert.subject_len], b"wens");
    assert_eq!(
        &cert.raw_serial[..cert.raw_serial_len],
        &[
            0x61, 0xc0, 0x38, 0x65, 0x1a, 0xab, 0xdc, 0xf9, 0x4b, 0xd0, 0xac, 0x7f, 0xf0, 0x6c,
            0x72, 0x48, 0xdb, 0x18, 0xc6, 0x00
        ]
    );
}

#[test]
fn empty_list_loads_nothing_and_truncated_is_error() {
    let mut keyring = Keyring::alloc(b"k").unwrap();
    let mut descs = [([0u8; 128], 0usize); 8];
    assert_eq!(
        x509_load_certificate_list(&[], &mut keyring, &mut descs),
        Ok(0)
    );
    assert_eq!(
        x509_load_certificate_list(&SHIPPED_REGDB_CERTS[..100], &mut keyring, &mut descs),
        Err(-22)
    );
    assert_eq!(parse_certificate(&SHIPPED_REGDB_CERTS[..100]), Err(-22));
}
