  - **F.25a LANDED 2026-12-21** (matrix f25a **pass=20 fail=0** (of 20);
    STATUS CORRECTED by the 2026-12-21 recurrence audit
    (`docs/inventory/09-recurrence-audit-f24-f27.md`): usb
    registrations FUNCTIONAL, sky2 leg PARTIAL (record only,
    no pci_register_driver side effect));
    image 253d8b32…; evidence `docs/evidence/f25a-banners/`;
    design `docs/design/f25a-banners.md`): the driver-banner
    cluster is FUNCTIONAL (golden L341-L343). New crates:
    `rust/drivers/net/ethernet/marvell` (`sky2_init_module`
    version print + Yukon-2 id table) + `rust/drivers/usb`
    (`usb_register_driver` registry + usblp/usb-storage
    registrations); payload `f25a_driver_banners` with a
    registry-count gate. No fixture hardware matches any of
    the three drivers — registration is the whole boot
    effect. Verification: fmt clean, clippy exactly 8
    (payload) + clean new crates, workspace tests, 6 spot
    boots zero-sentinel, 8 window-checker runs rc=0 (no
    harness change), compare_boot DIFF-PASS ×2, identity
    diffs vs the matrix-f24b2 baselines permitted-only.
  - **F.25b LANDED 2026-12-21** (matrix f25b **pass=20 fail=0** (of 20);
    STATUS CORRECTED by the 2026-12-21 recurrence audit:
    dm + i801 FUNCTIONAL, hidraw + usbhid ANNOUNCEMENT-ONLY);
    image 6e62c9a1…; evidence `docs/evidence/f25b-cluster/`;
    design `docs/design/f25b-cluster.md`): the L350-L355
    cluster is FUNCTIONAL. New crates: `rust/drivers/md`
    (dm_register_ioctl misc 253 + version line) +
    `rust/drivers/hid` (hidraw + usbhid prints) +
    `rust/drivers/i2c` (i801_probe with SMBHSTCFG host
    enable + FEATURE_IRQ determination, SMBus byte-read
    transaction, spd_mem_type_line); payload `f25b_cluster`
    (dm → hidraw → i801 → usbhid → the DMI memdev walk for
    the SPD type line — the type comes from DMI, not an
    SMBus read, as the pinned i2c_register_spd shows).
    Verification: fmt clean, clippy exactly 8 (payload) +
    clean new crates, workspace tests, 6 spot boots
    zero-sentinel, 8 window-checker runs rc=0 (no harness
    change), compare_boot DIFF-PASS ×2, identity diffs vs
    the matrix-f25a baselines permitted-only.
  - **F.25c LANDED 2026-12-21** (matrix f25c **pass=20 fail=0** (of 20);
    STATUS CORRECTED by the 2026-12-21 recurrence audit:
    PF_INET6/PF_PACKET FUNCTIONAL, xfrm/seg6/ioam/p9/dns/
    irc ANNOUNCEMENT-ONLY);
    image 87e627bb…; evidence `docs/evidence/f25c-netfam/`;
    design `docs/design/f25c-netfam.md`): the net
    protocol-family cluster is FUNCTIONAL (golden L356-L364,
    all nine lines byte-identical in order). `rust/net/core`
    `families` module: `inet6_init`/`packet_init` through the
    F.12a `SocketCore::sock_register` slot fill + `xfrm_init` /
    `seg6_init` / `ioam_init` / `p9_client_init` /
    `dns_resolver_init` / `nf_ct_irc_init` (each performs its
    registration state transition); payload `f25c_net_families`
    in golden order with an endstate gate re-reading both
    family slots. Verification: fmt clean, clippy exactly 8
    (payload) + clean net-core, workspace tests, 6 spot boots
    zero-sentinel, 8 window-checker runs rc=0 (no harness
    change), compare_boot DIFF-PASS ×2, identity diffs vs
    the matrix-f25b baselines permitted-only.
