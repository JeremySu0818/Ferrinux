use security_keys::*;

#[test]
fn register_key_type_once() {
    let mut k = KeyTypes::new();
    assert_eq!(k.register_key_type(b"dns_resolver"), 0);
    assert!(k.is_registered(b"dns_resolver"));
    assert_eq!(k.register_key_type(b"dns_resolver"), -EEXIST);
}

#[test]
fn dns_resolver_init_allocates_keyring_and_registers() {
    let mut k = KeyTypes::new();
    assert_eq!(dns_resolver_init(&mut k), 0);
    assert_eq!(k.n_keyrings, 1);
    assert_eq!(
        &k.keyrings[0].unwrap().name[..k.keyrings[0].unwrap().name_len],
        b".dns_resolver"
    );
    assert!(k.is_registered(b"dns_resolver"));
    // Second init: keyring allocates again (distinct in C)
    // but the key type is a duplicate.
    assert_eq!(dns_resolver_init(&mut k), -EEXIST);
}
