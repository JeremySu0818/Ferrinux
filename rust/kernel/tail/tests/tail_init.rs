use kernel_tail::*;

#[test]
fn ipi_shorthand_lines() {
    assert_eq!(
        ipi_shorthand_line(false),
        "IPI shorthand broadcast: enabled"
    );
    assert_eq!(
        ipi_shorthand_line(true),
        "IPI shorthand broadcast: disabled"
    );
}

#[test]
fn sched_clock_marking_stable_golden_shape() {
    // The golden's values (measurement class): offset must equal
    // tick_gtod + gtod_offset - tick_raw.
    let (offset, line, n) = sched_clock_marking_stable(1_107_208_135, 26_641_693, 1_238_366_385);
    assert_eq!(offset, 1_107_208_135i64 + 26_641_693 - 1_238_366_385);
    assert_eq!(
        &line[..n],
        b"sched_clock: Marking stable (1107208135, 26641693)->(1238366385, -104516557)"
    );
}

#[test]
fn magic_number_golden() {
    // 2026-12-17 03:09:21 -> tm_year 126, tm_mon 11 (0-based).
    let hash = read_magic_time(126, 11, 17, 3, 9);
    let (line, n) = magic_number_line(hash);
    assert_eq!(&line[..n], b"  Magic number: 6:247:159");
}

#[test]
fn rtc_time_line_golden() {
    let (line, n) = rtc_time_line(126, 11, 17, 3, 9, 21);
    assert_eq!(&line[..n], b"RTC time: 03:09:21, date: 2026-12-17");
}

#[test]
fn demotion_single_node() {
    assert_eq!(
        demotion_targets_line(1),
        Some("Demotion targets for Node 0: null")
    );
    assert_eq!(demotion_targets_line(2), None);
}

#[test]
fn check_stack_usage_golden() {
    let (line, n) = check_stack_usage_line("kworker/u16:1", 89, 15128);
    assert_eq!(
        &line[..n],
        b"kworker/u16:1 (89) used greatest stack depth: 15128 bytes left"
    );
}

#[test]
fn firmware_load_failed_golden() {
    let (line, n) = firmware_load_failed_line("regulatory.db", -2);
    assert_eq!(
        &line[..n],
        b"faux_driver regulatory: Direct firmware load for regulatory.db failed with error -2"
    );
    assert_eq!(alsa_device_list_lines()[1], "  No soundcards found.");
}
#[test]
fn taskstats_and_certs_and_netconsole_and_cfg80211() {
    // taskstats registers the real genl family (id 19 after
    // nlctrl at 16) and prints only on success.
    let mut reg = net_core::genetlink::GenlRegistry::new();
    net_core::genetlink::genl_init(&mut reg).unwrap();
    let mut fam = taskstats_family();
    assert_eq!(
        taskstats_init(&mut reg, &mut fam),
        Some("registered taskstats version 1")
    );
    assert_eq!(fam.id, 19);
    assert_eq!(taskstats_init(&mut reg, &mut fam), None);
    let mut c = CertsState::default();
    assert_eq!(
        certs_init(&mut c),
        Some("Loading compiled-in X.509 certificates")
    );
    let mut nc = NetconsoleState::default();
    assert_eq!(
        netconsole_init(&mut nc),
        Some("netconsole: network logging started")
    );
    let mut cfg = Cfg80211State::default();
    let lines = cfg80211_reg_init(&mut cfg).unwrap();
    assert_eq!(
        lines[0],
        "cfg80211: Loading compiled-in X.509 certificates for regulatory database"
    );
    assert_eq!(lines.len(), 3);
    assert_eq!(
        cfg80211_reg_load_failed(),
        "cfg80211: failed to load regulatory.db"
    );
}
