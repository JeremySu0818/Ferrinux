use drivers_netconsole::*;

#[test]
fn empty_config_is_the_golden_path() {
    let mut nc = Netconsole::new();
    assert_eq!(nc.init_netconsole(b""), Ok(0));
    assert_eq!(nc.n_targets, 0);
    assert!(nc.wq_allocated);
    assert!(nc.notifier_registered);
    assert_eq!(nc.dynamic_netconsole_init(), 0);
    // No console kind is needed with no targets.
    assert_eq!(nc.console_type_needed, 0);
}

#[test]
fn basic_target_parses() {
    let np = netconsole_parser_cmdline(b"1000@192.168.1.2/eth0,6000@192.168.1.1/").expect("parse");
    assert_eq!(np.local_port, 1000);
    assert_eq!(np.remote_port, 6000);
    assert_eq!(np.local_ip, InetAddr::V4([192, 168, 1, 2]));
    assert_eq!(np.remote_ip, InetAddr::V4([192, 168, 1, 1]));
    assert_eq!(&np.dev_name[..np.dev_name_len], b"eth0");
    assert!(!np.ipv6);
    assert!(netpoll_setup_ok(&np));
}

#[test]
fn omitted_ports_and_dev_and_mac() {
    let np =
        netconsole_parser_cmdline(b"@192.168.1.2/,@192.168.1.1/aa:bb:cc:dd:ee:ff").expect("parse");
    assert_eq!(np.local_port, 0);
    assert_eq!(np.remote_port, 0);
    assert_eq!(np.dev_name_len, 0);
    assert_eq!(np.remote_mac, [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]);
    // No dev name and broadcast dev_mac: netpoll setup fails.
    assert!(!netpoll_setup_ok(&np));
}

#[test]
fn ipv6_target_and_version_mismatch() {
    let np = netconsole_parser_cmdline(b"@fe80::1/eth0,@fe80::2/").expect("parse");
    assert!(np.ipv6);
    assert_eq!(
        netconsole_parser_cmdline(b"@192.168.1.2/eth0,@fe80::2/"),
        Err(-1)
    );
}

#[test]
fn malformed_configs_fail() {
    assert_eq!(netconsole_parser_cmdline(b"192.168.1.2"), Err(-1));
    assert_eq!(
        netconsole_parser_cmdline(b"99999@192.168.1.2/eth0,@192.168.1.1/"),
        Err(-1)
    );
    assert_eq!(
        netconsole_parser_cmdline(b"@999.1.1.1/eth0,@192.168.1.1/"),
        Err(-1)
    );
    assert_eq!(
        netconsole_parser_cmdline(b"@192.168.1.2/eth0,@192.168.1.1/zz:bb:cc:dd:ee:ff"),
        Err(-1)
    );
}

#[test]
fn extended_and_release_prefixes() {
    let mut nc = Netconsole::new();
    assert_eq!(
        nc.alloc_param_target(b"+r@192.168.1.2/eth0,@192.168.1.1/", 0),
        Ok(())
    );
    let t = nc.targets[0].unwrap();
    assert!(t.extended && t.release);
    assert_eq!(t.state, TargetState::Enabled);
    assert_eq!(nc.console_type_needed, CONS_EXTENDED);
    // `r` without `+` is an EINVAL configuration error.
    let mut nc2 = Netconsole::new();
    assert_eq!(
        nc2.alloc_param_target(b"r@192.168.1.2/eth0,@192.168.1.1/", 0),
        Err(EINVAL)
    );
}

#[test]
fn failed_target_fails_whole_init_and_cleans_up() {
    let mut nc = Netconsole::new();
    // Second target has no device: non-dynamic init fails entirely.
    let r = nc.init_netconsole(b"@192.168.1.2/eth0,@192.168.1.1/;@192.168.1.2/,@192.168.1.1/");
    assert!(r.is_err());
    assert_eq!(nc.n_targets, 0);
    assert!(!nc.wq_allocated);
    assert!(!nc.notifier_registered);
}

#[test]
fn two_targets_set_both_console_kinds() {
    let mut nc = Netconsole::new();
    let need = nc
        .init_netconsole(b"@192.168.1.2/eth0,@192.168.1.1/;+@192.168.1.2/eth0,@192.168.1.1/")
        .expect("init");
    assert_eq!(need, CONS_BASIC | CONS_EXTENDED);
    assert_eq!(nc.n_targets, 2);
}

#[test]
fn notifier_registration_and_event_transitions() {
    let mut nc = Netconsole::new();
    assert!(nc.register_netdevice_notifier().is_ok());
    assert_eq!(nc.register_netdevice_notifier(), Err(EBUSY));
    assert!(nc.unregister_netdevice_notifier().is_ok());
    assert_eq!(nc.unregister_netdevice_notifier(), Err(ENOENT));

    let mut nc = Netconsole::new();
    nc.init_netconsole(b"@192.168.1.2/eth0,@192.168.1.1/")
        .unwrap();
    let mac = [0x00, 0x11, 0x22, 0x33, 0x44, 0x55];
    assert_eq!(
        nc.netdev_event(NetdevEvent::Unregister, b"eth0", &mac),
        Some("unregistered")
    );
    assert_eq!(nc.targets[0].unwrap().state, TargetState::Deactivated);
    // REGISTER of a deactivated match queues the resume work.
    assert_eq!(nc.netdev_event(NetdevEvent::Register, b"eth0", &mac), None);
    assert!(nc.targets[0].unwrap().resume_queued);
}
