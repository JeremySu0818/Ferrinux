use net_core::families::*;
use net_core::genetlink::GenlRegistry;

#[test]
fn xfrm_init_creates_netlink_socket_once() {
    let mut pernets = Pernets::new();
    let mut netlinks = NetlinkSockets::new();
    assert_eq!(xfrm_user_init(&mut pernets, &mut netlinks), 0);
    assert_eq!(netlinks.count_for(NETLINK_XFRM), 1);
    assert!(pernets.is_registered(b"xfrm_user"));
    assert_ne!(xfrm_user_init(&mut pernets, &mut netlinks), 0);
    assert_eq!(netlinks.netlink_kernel_create(33), Err(22));
}

#[test]
fn seg6_and_ioam_register_genl_families() {
    let mut pernets = Pernets::new();
    let mut genl = GenlRegistry::new();
    assert_eq!(seg6_init(&mut pernets, &mut genl), 0);
    assert_eq!(ioam6_init(&mut pernets, &mut genl), 0);
    assert!(genl.find_by_name(b"SEG6").is_some());
    assert!(genl.find_by_name(b"IOAM6").is_some());
    let seg6 = genl.families[genl.find_by_name(b"SEG6").unwrap()]
        .as_ref()
        .unwrap();
    assert_eq!(seg6.version, 1);
    // Duplicate family registration fails (EEXIST path).
    assert_ne!(seg6_init(&mut pernets, &mut genl), 0);
}

#[test]
fn p9_client_init_allocates_req_cache() {
    let mut client = P9Client::default();
    assert_eq!(p9_client_init(&mut client), 0);
    assert!(client.req_cache_allocated);
    assert_ne!(p9_client_init(&mut client), 0);
    assert_eq!(p9_error_init(), 0);
}

#[test]
fn irc_helper_registers_once() {
    let mut helpers = NfHelpers::new();
    assert_eq!(nf_ct_irc_init(&mut helpers), 0);
    assert_eq!(helpers.n, 1);
    assert_eq!(helpers.helpers[0].unwrap().name_len, 3);
    assert_ne!(nf_ct_irc_init(&mut helpers), 0);
}
