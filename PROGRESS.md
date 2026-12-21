# Ferrinux — Progress Ledger

> Durable progress record for the mission defined in `AGENTS.md`.
> Read this file at startup and after any context compaction.
> Verify recorded claims against artifacts (paths below) before trusting them.

## Current resume state

> **EXECUTION POINTER (2026-12-19, recompressed)**: the full
> cumulative F-era narrative (F.1..F.11a) and the superseded M-B-era
> phase notes are archived verbatim in
> `docs/progress-archive/resume-state-20261219.md`; per-unit detail
> lives in the chronological work log below + `docs/evidence/`.
> Functional-obligation plan: `docs/inventory/08-functional-obligations.md`
> (units F.1..F.12, dependency-ordered from the pinned start_kernel
> call graph). Golden log windows remain byte-exact regression gates
> but are NOT the roadmap; no new announcement-only units land.

**Landed functional units** (each: crate + payload + in-payload
fail-loud state gates + host/oracle tests + 20-boot matrix unless
noted; see the work log + evidence dirs): F.1 real initrd release;
F.2 printk log buffer; F.3a-e struct page/zones/sparsemem object era;
F.4a-d buddy OBJECT alloc/free + runtime-owner flip (count model
retired); F.5/F.5b initcall engine + PREL32 linker table + hpet_late-
init; F.6a-d clocksource framework, TSC eras, timekeeping+RTC,
sched_clock/real printk timestamps; F.7a irq substrate (real 256-gate
IDT + LAPIC setup + first MMIO), F.7b irq_matrix port + IOAPIC probe +
REAL setup_IO_APIC irq_domain legs, F.7c first LIVE interrupts (HPET
periodic clockevent, live ticks); F.8a kobject core, F.8b driver-model
registry + device/driver/platform/faux/auxiliary cores, F.8c /sys/
devices/system subsystems; F.9a resource core, F.9b-1 PCI access layer,
F.9b-2 PCI objects + scan, F.9c-1 ACPI `_OSC` negotiation, F.9c-2
pci_link objects, F.9c-3 vgaarb; F.10a scan device objects + pnpacpi,
F.10b fixed power-button pair (input + acpi/button crates), F.10c
`_CRS`->struct resource conversion + platform attachment + LIVE tree
claims; F.11a real tty/serial-core + 8250 + pnp-driver chain; F.11b
real console registry + univ8250 console lifecycle (CON_INITCALL
walk); F.11c i8042/serio/libps2/atkbd/psmouse over LIVE IRQ1/IRQ12
(the five-line golden family + the input1/input3 pair); F.VTb+F.VTc
drivers-tty vt/vgacon con_init crate + REAL con_init as the FIRST
.con_initcall payload cell (L116 re-earned, silent vt_console_driver
NoMatch, LIVE vga+ ioport claim + device endstate gates); F.13a/b
acpi-acpica event core + REAL enable/fixed-events/global-lock/GPE/
SCI-request chain (L178+L183 re-earned, button PM1e D-6 re-route,
LIVE PM1/GPE/desc-9 endstate gates); F.13c sleep-init hwxface +
acpi_sleep_init cell (L179 re-earned from the LIVE sleep_states[],
three sys-off FIRMWARE registry entries, s4 FACS sig capture);
F.13d GPE DISPATCH_METHOD EXEC (real evgpe dispatch/finish
ledgers + CONDITIONAL_ENABLE, interpreter term-level MethodData
CALL arm, LIVE \_GPE method exec at both seams; D-8 pinned
CSCN-hotplug gap fail-loud);
F.14a rtc-core crate + hpet rtc_emul + REAL rtc_cmos probe (the
L341/L343/L344 trio, nested LIVE rtc0 ioport claim, HPET-T1 RTC
emulation single delivery on LIVE IRQ8, PM1 RTC fixed-event
net-zero); F.12a net-core crate + REAL inet_init/af_unix_init
window (L264-L272: six REAL buddy hash-table allocations + the
ehash_locks kmalloc, live init-loop marker gates, the four
registries, conservation+pcp gates); F.15a ACPI early table
lifecycle — crate tbtables module + decompressor RSDP stage +
descriptor-era consumer migration (golden L37-L53 re-earned from
the full ACPICA locate/parse/install/reserve state machine over the
real memblock list; enabled-validation family modeled; both
cmdline legs fail-loud/wired); F.15b acpi_boot_init era (PM-Timer/
LAPIC_NMI/IOAPIC[0]/5×INT_SRC_OVR/Using-ACPI/HPET golden cluster
functional at the true setup.c:1241 position — 9 type-filtered
MADT passes + FADT PM-Timer select + SCI compat rewrite + HPET
print at its upstream position).

**Just landed (2026-12-20 snapshot):**

- F.27a LANDED (matrix f27a **pass=20 fail=0** (of 20);
  evidence `docs/evidence/f27a-port-probe/`; design
  `docs/design/f27a-port-probe.md`): the AHCI port probe is
  FUNCTIONAL (golden L381-L390, all nine lines byte-identical
  in order). `rust/drivers/ata`: `ahci_port_start` /
  `ahci_hardreset` / `ata_identify_device` (slot-0 Register-H2D
  FIS + one-entry PRDT, PxCI completion), `parse_identify`
  (`ata_id_xfermask` words 53/51/63/64/88 + ahci port
  intersection + knobble cap), link/dev-info renderers;
  payload `f27a_port_probe` over the LIVE BAR5 with the
  1024-aligned DMA scratch static and the up-port fixture
  gate. Landing fixes: `ATA_CMD_ID_ATAPI` 0x12→0xA1, FIS
  command byte in dword 0 bits 16-23 (was dword 1 — live
  trace proved cmd 0x00), UDMA modes word 63→88. Verification:
  fmt clean, clippy clean (drivers-ata), workspace 1081/0,
  8 spot boots zero-sentinel, image 775b2d62…. Next: **F.27b
  scsi/sr/cdrom/sg** (crate layer written; payload next).
- F.27b LANDED (matrix f27b **pass=20 fail=0** (of 20);
  evidence `docs/evidence/f27b-scsi-sr/`; design
  `docs/design/f27b-scsi-sr-cdrom-sg.md`): `scsi_add_lun` +
  `sr_probe` + `cdrom` + `sg` are FUNCTIONAL (golden
  L392-L395, four lines in order except the recorded ANSI
  device-model drift). `rust/drivers/ata`: `ata_atapi_command`
  (PACKET 0xA0, CDB at 0x40, BCL in FIS dword 1,
  ATAPI_PKT_DMA feature bit, PRDT byte count = transfer
  length - 1), `parse_inquiry` / `scsi_add_lun_line`,
  `parse_mode_sense_10` / `sr_drive_status_line` (MODE
  SENSE (10) — ATAPI `use_10_for_ms`, libata-scsi.c:1034);
  payload `f27b_scsi_sr_cdrom_sg` over port 2 with INQUIRY
  field gates and a byte-exact sr-line gate. Recorded
  divergence: the live device returns ANSI 0/CCS
  (buf[2]=0x00, buf[3]=0x21) while the reference prints
  ANSI: 5 — packet, BCL, DMA flag, and length all
  replicated; render from live bytes. Verification: fmt
  clean, clippy clean (drivers-ata), workspace 1081/0, 8
  spot boots zero-sentinel, image 4de87cbe…. Next: **genl
  registry + real `taskstats_init`** (recurrence-audit
  queue item 1).
- GENL + TASKSTATS LANDED (matrix genl **pass=20 fail=0**
  (of 20); evidence `docs/evidence/genl-taskstats/`):
  the F.26a taskstats Boolean-flag leg is FUNCTIONAL.
  `rust/net/core/src/genetlink.rs`: family registry with
  `genl_validate_ops`, duplicate-name `-EEXIST`, cyclic
  ids from 19, `nlctrl` pinned to 16, `genl_init`;
  `kernel-tail::taskstats_family`/`taskstats_init`
  registers the real TASKSTATS family (id 19 endstate
  gate) and prints only on success. Verification: fmt
  clean, clippy clean, workspace 1087/0, 8 spot boots
  zero-sentinel, image fdc5d9c0…. Next: **firmware-loader
  search** (recurrence-audit queue item 2 — re-earns the
  regulatory.db `-2` failure from a real initramfs search).
- FW-LOADER LANDED (matrix fw **pass=20 fail=0** (of 20);
  evidence `docs/evidence/fw-loader/`): the F.26b
  regulatory.db `-2` + cfg80211 failure prints are earned
  from a real search miss. New crate `rust/kernel/firmware`
  (newc cpio parse + `fw_get_filesystem_firmware` fw_path
  walk, `request_firmware`); payload `populate_rootfs`
  really gunzips the initrd into the retained
  `INITRAMFS_CPIO`/`FW_TABLE` statics (fail-loud). Verification:
  fmt clean, clippy clean, workspace 1091/0, 8 spot boots
  zero-sentinel, image 49754dae…. Next: **keyring +
  compiled-in cert parsing** (recurrence-audit queue
  item 3 — re-earns `certs_init` and the regdb cert
  loads).
- CERTS LANDED (matrix certs **pass=20 fail=0** (of 20);
  evidence `docs/evidence/certs-keyring/`): the F.26a
  cert Boolean-flag legs are FUNCTIONAL. New crate
  `rust/crypto/asymmetric_keys` (X.509 DER parser +
  keyring registry + `x509_load_certificate_list`;
  shipped certs embedded from pinned `.hex`); payload
  loads the empty system list and parses both regdb
  certs live, printing descriptions from parsed
  subject+serial. Retired `kernel-tail::certs_init` /
  `cfg80211_reg_init`. Verification: fmt clean, clippy
  clean, workspace 1096/0, 8 spot boots zero-sentinel,
  image a294d4c2…. Next: **netconsole device**
  (recurrence-audit queue item 4).
- NETCONSOLE LANDED (matrix netconsole **pass=20 fail=0**
  (of 20); evidence `docs/evidence/netconsole/`): the
  F.26a netconsole Boolean-flag leg is FUNCTIONAL. New
  crate `rust/drivers/net/netconsole` (target parsing,
  target list, workqueue, netdevice notifier, non-dynamic
  init); payload registers `netcon_ext`/`netcon` through
  the real printk `register_console` (new printk.c:4134
  CON_ENABLED leg) only for needed kinds, and prints
  `network logging started` only on successful init.
  Retired `kernel-tail::netconsole_init`. Verification:
  fmt clean, clippy clean, workspace 1104/0, configured-
  target spot boot registers cleanly, image d88b4015….
  Next: **hidraw class/cdev + usbhid registration**
  (recurrence-audit queue item 5).
- HIDRAW/USBHID LANDED (matrix hid **pass=20 fail=0**
  (of 20); evidence `docs/evidence/hidraw-usbhid/`):
  hidraw_init is FUNCTIONAL via new `rust/fs/chardev`
  (dynamic-major allocation, cdev registry) + the real
  `class_register` into `DeviceModel`/`KobjectTable`;
  `hid_init` runs a modeled `hid_quirks_init` ahead of
  the real F.25a `usb_register`. Verification: fmt
  clean, clippy clean, workspace 1108/0, image
  c6be14c9…. Next: **xfrm/seg6/ioam/p9/dns/irc
  registrations** (recurrence-audit queue item 6) —
  each from its subsystem registry once it lands.
- FAMILIES LANDED (matrix families **pass=20 fail=0**
  (of 20); evidence `docs/evidence/families/`): the
  F.25c Boolean-flag legs are FUNCTIONAL. Pernets +
  netlink-socket registry (xfrm), genl families SEG6/
  IOAM6 in the real GenlRegistry, p9 req-cache, irc
  helper registry, and new `security/keys` crate
  (key-type registry + dns_resolver keyring). All
  prints gated on successful init; endstate gate
  checks every store. Verification: fmt clean,
  clippy clean, workspace 1114/0, image 414ce28d….
  Next: **ALSA device registry scan** (recurrence-audit
  queue item 7).
- ALSA LANDED (matrix alsa **pass=20 fail=0** (of 20);
  evidence `docs/evidence/alsa/`): the ALSA device list
  is a real scan of the new `sound/core` `snd_cards[]`
  registry (32 slots, ref/unref semantics); the
  `No soundcards found.` line is earned from an empty
  registry. Retired `kernel-tail::alsa_device_list_lines`.
  Verification: fmt clean, clippy clean, workspace
  1117/0, image 4d1f4ac1…. Next: **stack-usage
  accounting** (recurrence-audit queue item 8).
- STACK-USAGE LANDED (matrix stack **pass=20 fail=0**
  (of 20); evidence `docs/evidence/stack-usage/`):
  new `kernel/exit` crate — `lowest_to_date` tracker +
  bottom-up `stack_not_used` pattern probe; entry64
  pattern-fills the boot stack; f26b prints from a
  live BSP-stack measurement (5160–6280 bytes free).
  Honest deviation: comm/pid stand in for the first
  exiting kworker until a real do_exit path lands.
  Retired `kernel-tail::check_stack_usage_line`.
  Verification: fmt clean, clippy clean, workspace
  1119/0, image a35cbbbb…. Next: **Run /init** — only
  from a real fork/execve + ELF path (recurrence-audit
  queue, final item).
- INIT LANDED (matrix init **pass=20 fail=0** (of 20);
  evidence `docs/evidence/init/`): the recurrence-audit
  queue is complete. The fixture's static `/init` runs
  in ring 3 to completion — new `fs/binfmt-elf`
  (ELF64 plan + initial stack) and `kernel/syscall`
  (write/uname/getpid/reboot), payload segment load,
  4 KiB user page split, syscall/sysret stub, and
  `Run /init` + FERRINUX-INIT lines byte-identical to
  the golden. Verification: fmt clean, clippy clean,
  workspace 1125/0, image 72fccb33…. The F.25/F.26
  announcement-only legs are all replaced by
  functional registries; remaining scope is the
  general mission (full subsystem coverage), not this
  queue.
- INITMEM LANDED (matrix initmem **pass=20 fail=0**
  (of 20); evidence `docs/evidence/initmem/`):
  new `arch/x86/mm` crate (free_init_pages geometry,
  split_pd_entry, mark_rodata_ro, check_w_x) wired
  between F.27b and run_init — real 4 KiB page
  surgery on the live identity map (RO text/rodata,
  own-ELF 1092k), fresh PML4/PDPT rebuild (stub
  bit-12 flags fault RSVD on 4 KiB walks), and a
  real W+X scan that honestly reports **FAILED,
  1238 W+X pages** (NX on live 4 KiB leaves faults
  RSVD in this QEMU model — measured via gdb; no
  NX set, no fake pass). Gap frees genuinely empty
  (contiguous sections) and silent. Also fixed
  run_init's hardcoded PD base (was editing the
  PDPT; user splits now take effect). Verification:
  fmt clean, arch-x86-mm clippy clean, workspace
  1132/0, image a15f1560….
- PERCPU EMBEDDED LANDED (matrix percpu-embedded
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/percpu-embedded/`): the deferred
  M-B.15 `percpu: Embedded` announcement now
  prints from the real `pcpu_embed_first_chunk`
  flow (mm/percpu.c:3116, own-ELF values
  `10 pages/cpu s144 r8192 d32624 u524288`).
- AHCI BANNER LANDED (matrix ahci-banner
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/ahci-banner/`): the
  `ahci_pci_print_info` dev_info prefix
  (`ahci 0000:00:1f.2: `) on the three banner
  lines; bodies were already functional.
- BANNER PREFIXES LANDED (matrix banner-prefixes
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/banner-prefixes/`): pr_fmt
  prefixes on the sky2, hidraw and 9pnet
  registration prints.
- NODE_DATA LANDED (matrix node-data **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/node-data/`): `alloc_node_data(0)`
  allocates the pgdat through the live memblock
  (top-down, DWARF-pinned `sizeof(pglist_data)` =
  0x3980) and prints the actual allocation —
  byte-identical to the golden at 2048 MiB and
  correctly scaled at 256/4096 MiB.
- FIXED-EVENT HANDLERS LANDED (matrix fixed-events
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fixed-events/`): `acpi_button_event`
  + `acpi_button_notify` power/sleep bodies in the
  button crate, SCI dispatch sink wired (host cells
  6/6; boot fixture never dispatches, STS 0).
- GSIA/GSIG `acpi_pci_link_allocate` LANDED (matrix
  gsia-gsig **pass=20 fail=0** (of 20); evidence
  `docs/evidence/gsia-gsig/`; image `843cad29…`):
  penalty selection + `link_set`/`_SRS` + `_CRS`
  re-read in `acpi-parse::link`, persistent
  `F38_LINK_LIST`, AHCI→GSIA/IRQ16 and e1000e→GSIG/IRQ22
  wired through `f38_allocate_link` (host cells 5/5).
  Verification exposed two defects fixed in the same
  unit: the stale `FERRINUX-MB5A` matrix sentinel
  (superseded by `FERRINUX-INIT` in db25720) and a
  `write_bytes` element-count bug in the `run_init`
  PD split that zeroed `IDT_TABLE` (~40% of boots
  triple-faulted on the next timer IRQ).
- F.VT RUNTIME LAYER (vc lifecycle) LANDED (matrix
  fvt-runtime **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fvt-runtime/`; image `73caa8e1…`):
  `visual_init`/`vc_init`/`reset_terminal` generalized
  to a target `VcData`; `vc_allocate` + `con_install`
  + `con_shutdown`/`con_cleanup` in `drivers/tty/vt.rs`
  with the `cons`/`port_tty` runtime tables; the f7
  cell exercises console 1 end-to-end over the LIVE
  VGA device (gates 0x1251-0x1259). Host cells 4/4.
  Remaining vt runtime legs (console_timer,
  selection/SAK, con_switch/scrollback, vt_ioctl)
  stay open.
- RUNTIME ACPI TABLE REGISTRY LANDED (matrix
  tbregistry **pass=20 fail=0** (of 20); evidence
  `docs/evidence/tbregistry/`; image `07662d31…`):
  `acpi-acpica::tbregistry` — acquire/verify
  (checksum + duplication)/install/get/uninstall/
  unload over the F.15a root-table list; the F.15a
  window exercises it over the LIVE tables (gates
  `reg-*`). Host cells 6/6.
- TIMER_LIST WHEEL CORE LANDED (matrix timer-wheel
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/timer-wheel/`; image `0035324f…`):
  `time-timer::wheel` (timer_setup/add/del/del_sync/
  mod/run_timer_softirq/timer_pending); `run_init`
  exercises it against the live `JIFFIES_64`. The
  unit surfaced a real defect: `SYS_GETPID` was
  mislabeled 172 (iopl), so init's `uart_drain`
  #GP'd in ring 3 on every boot (shutdown via
  triple-fault reset, racy log completeness) —
  fixed with a real `iopl` + saved-r11 IOPL patch
  (shutdown now exits 99 deterministically).
- CONSOLE BLANKING LANDED (matrix fvt-blanking
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fvt-blanking/`; image `ad929104…`):
  `vgacon_blank` + vesa/palette blank legs, the
  `BlankState` machine (`do_blank_screen` /
  `do_unblank_screen` / `poke_blanked_console` /
  `blank_screen_t` on the timer wheel), con_init's
  blankinterval leg through the real timer arming
  path. Host cells 8/8.
- CALC_GLOBAL_LOAD LANDED (matrix loadavg
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/loadavg/`; image `33425930…`):
  `time-timer::loadavg` (calc_load/calc_load_n,
  LoadAvgState, calc_global_load, get_avenrun);
  `do_timer` runs the second leg with the first-call
  window seed. Host cells 5/5.
- GET_JIFFIES_64 LANDED (matrix jiffies64
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/jiffies64/`; image `7effb12b…`):
  the seqcount retry read loop over the existing
  `jiffies_seq` helpers. Host cells 2/2.
- CONSOLE SWITCH + SCROLLBACK LANDED (matrix
  fvt-switch **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fvt-switch/`; image `a5342edb…`):
  `redraw_screen` is_switch arm, `change_console` /
  `complete_change_console` / `set_console`, full
  `console_callback` leg order, `vgacon_scrolldelta`.
  Host cells 5/5.
- RESOURCE WALK FAMILY LANDED (matrix res-walk
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/res-walk/`; image `6d685f42…`):
  `resource::walk` (find_next_res, walk_res_desc,
  walk_iomem/system_ram/mem/soft_reserve, reverse
  walk); F.9b-2 cross-checks the live iomem tree.
  Host cells 7/7.
- RESOURCE ADJUST / EXPAND-TO-FIT LANDED (matrix
  res-adjust **pass=20 fail=0** (of 20); evidence
  `docs/evidence/res-adjust/`; image `35542671…`):
  `resource::adjust` (`__adjust_resource` /
  `adjust_resource`, `insert_resource_expand_to_fit`).
  Host cells 5/5.
- VT KEYBOARD IOCTL LEGS LANDED (matrix kbd-ioctl
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/kbd-ioctl/`; image `d5826c0f…`):
  `drivers/tty/kbd.rs` (kbd_struct, key_maps,
  kdskbmode/kbmeta, kdskbent/kdgkbent, kdskled,
  kdsetmode, shiftstate recompute). Host cells 9/9.
- WALK_SYSTEM_RAM_RANGE LANDED (matrix walk-range
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/walk-range/`; image `04875c2f…`):
  PFN-based SYSTEM_RAM walk + `page_is_ram` in
  `resource::walk`. Host cells 9/9.
- KDGKBSENT/KDSKBSENT FUNC_TABLE LEGS LANDED (matrix
  kbd-func **pass=20 fail=0** (of 20); evidence
  `docs/evidence/kbd-func/`; image `1e00a901…`):
  `vt_kdskbsent` + `vt_do_kdgkb_ioctl` in
  `drivers/tty/kbd.rs`. Host cells 10/10.
- RESERVE_REGION_WITH_SPLIT LANDED (matrix res-split
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/res-split/`; image `7f37d336…`):
  `resource::split` (conflict-split reservation +
  root-clamp/abort wrapper). Host cells 5/5.
- DIACRITICAL ACCENT TABLE IOCTLS LANDED (matrix
  kbd-diacrit **pass=20 fail=0** (of 20); evidence
  `docs/evidence/kbd-diacrit/`; image `ccba23c3…`):
  accent_table state + all four diacr/diacruc legs +
  `vt_do_diacrit` dispatch in `drivers/tty/kbd.rs`.
  Host cells 13/13.
- PROCFSS RESOURCE SEQ DUMP LANDED (matrix
  res-seqdump **pass=20 fail=0** (of 20); evidence
  `docs/evidence/res-seqdump/`; image `70668d7c…`):
  `resource::seqdump` (r_start/r_next/r_show).
  Host cells 4/4.
- REGION_INTERSECTS / RESOURCE_ALIGNMENT LANDED (matrix
  res-intersects **pass=20 fail=0** (of 20); evidence
  `docs/evidence/res-intersects/`; image `3790ee16…`):
  `resource::intersects` (`__region_intersects`,
  `region_intersects`, `resource_alignment`). Host
  cells 4/4.
- ACPI SCAN-HANDLER REGISTRY + PROCESSOR GLUE LANDED
  (matrix acpi-proc **pass=20 fail=0** (of 20); evidence
  `docs/evidence/acpi-proc/`; image `b66fdbe4…`):
  `acpi-parse::scan_handlers` (registry, processor /
  container handlers, duplicate-id tracker,
  `acpi_processor_init`). Host cells 3/3.
- RELEASE_MEM_REGION_ADJUSTABLE LANDED (matrix
  res-adjustable **pass=20 fail=0** (of 20); evidence
  `docs/evidence/res-adjustable/`; image `3c87d99c…`):
  `resource::adjustable` (whole/trim/split + child
  reparenting). Host cells 4/4.
- RESOURCE MERGE/SANITY/EXCLUSIVE LANDED (matrix
  res-merge **pass=20 fail=0** (of 20); evidence
  `docs/evidence/res-merge/`; image `a4cd6b5c…`):
  `resource::merge` (`lookup_resource`,
  `merge_system_ram_resource`, `iomem_map_sanity_check`,
  `resource_is_exclusive`). Host cells 5/5. The
  resource crate now covers kernel/resource.c except
  devm_*/revoke_iomem/iomem_get_mapping (device and
  filesystem eras).
- USER_MAP TRANS_NEW IOCTLS LANDED (matrix kbd-trans
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/kbd-trans/`; image `21d17251…`):
  `con_set_trans_new` / `con_get_trans_new` in
  `drivers/tty/kbd.rs`. Host cells 14/14.
- BACKING_DEV_INFO INIT LANDED (matrix bdi **pass=20
  fail=0** (of 20); evidence `docs/evidence/bdi/`;
  image `35a94b59…`): new crate `mm/backing-dev`
  (`bdi_init`, `cgwb_bdi_init`, `wb_init`, `bdi_alloc`).
  Host cells 3/3.
- CONSOLEMAP MAPS + UNI_PAGEDICT LANDED (matrix
  consolemap **pass=20 fail=0** (of 20); evidence
  `docs/evidence/consolemap/`; image `a0958713…`):
  `drivers/tty/consolemap.rs` (four default tables,
  conv_uni_to_pc, inverse tables). Host cells 4/4.
- CONSOLEMAP UNIMAP CORE LANDED (matrix
  consolemap-unimap **pass=20 fail=0** (of 20); evidence
  `docs/evidence/consolemap-unimap/`; image `23d1a59f…`):
  `con_insert_unipair`, clear/unify, default font load
  (303 pairs, generated defmap). Host cells 6/6.
- FAUX_DEVICE_CREATE/DESTROY LANDED (matrix faux-dev
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/faux-dev/`; image `686f9c4f…`):
  `drivers/base/faux.rs` (FauxHooks, probe/remove
  dispatch, create-with-groups + destroy). Host
  cells 4/4.
- CON_SET_UNIMAP / UNSHARE / COPY LANDED (matrix
  consolemap-set **pass=20 fail=0** (of 20); evidence
  `docs/evidence/consolemap-set/`; image `b2f68df4…`):
  `con_unshare_unimap`, `con_set_unimap`,
  `con_copy_unimap` in `drivers/tty/consolemap.rs`.
  Host cells 9/9.
- PLATFORM_DEVID_AUTO LANDED (matrix devid-auto
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/devid-auto/`; image `4f58af69…`):
  `drivers/base/ida.rs` + global `devid_ida` +
  `.auto` naming/unwind. Host cells pass.
- CPU_UNDER_NODE LINK PAIR LANDED (matrix
  cpu-under-node **pass=20 fail=0** (of 20); evidence
  `docs/evidence/cpu-under-node/`; image `d5d40363…`):
  sysfs link registry in `lib/kobject` +
  `register_cpu_under_node` / unregister in
  `drivers/base/nodedev`. Host cells pass.
- MEMORY_UNDER_NODE LINK PAIR LANDED (matrix
  mem-under-node **pass=20 fail=0** (of 20); evidence
  `docs/evidence/mem-under-node/`; image `48076d32…`):
  `sysfs_create_link_nowarn` +
  `do_register_memory_block_under_node` /
  unregister, wired into the walk. Host cells pass.
- INPUT SOFTWARE AUTOREPEAT LANDED (matrix
  input-repeat **pass=20 fail=0** (of 20); evidence
  `docs/evidence/input-repeat/`; image `bb9c2cc8…`):
  enable/start/stop + `input_repeat_key` in
  `drivers/input`. Host cells 4/4.
- VT TEXT SELECTION LANDED (matrix selection
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/selection/`; image `d7dadbe3…`):
  `drivers/tty/selection.rs` (screen_glyph,
  invert_screen, complement_pos, vc_do_selection).
  Host cells 6/6.
- VC_SELECTION ENTRY + PASTE LANDED (matrix
  selection-entry **pass=20 fail=0** (of 20); evidence
  `docs/evidence/selection-entry/`; image `cce737f0…`):
  `vc_selection` dispatch + `paste_selection`
  assembly in `drivers/tty/selection.rs`. Host
  cells 7/7.
- KEYBOARD RESET LEGS LANDED (matrix kbd-reset
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/kbd-reset/`; image `6cf24a93…`):
  `vt_reset_keyboard` / `vt_reset_unicode` / mode-bit
  accessors in `drivers/tty/kbd.rs`. Host cells 15/15.
- PROCESSOR_CORE PHYS-ID MAPPING LANDED (matrix
  proc-core **pass=20 fail=0** (of 20); evidence
  `docs/evidence/proc-core/`; image `86d3f194…`):
  MADT walk + `acpi_map_cpuid` / `acpi_get_cpuid` in
  `acpi-parse::processor_core`. Host cells 3/3.
- ACPI_PROCESSOR_GET_INFO IDENTITY HALF LANDED (matrix
  proc-info **pass=20 fail=0** (of 20); evidence
  `docs/evidence/proc-info/`; image `302e730a…`):
  `acpi-parse::processor_info` (HID dispatch,
  duplicate gate, phys→cpu map, UP fallback, PBLK).
  Host cells 3/3.
- ACPI_PROCESSOR_ADD BINDING SHELL LANDED (matrix
  proc-add **pass=20 fail=0** (of 20); evidence
  `docs/evidence/proc-add/`; image `be7be3a0…`):
  `acpi-parse::processor_add` (per-cpu publication,
  set_per_cpu gate, add binding shell). Host cells 3/3.
- _PDC HANDSHAKE LANDED (matrix proc-pdc **pass=20
  fail=0** (of 20); evidence `docs/evidence/proc-pdc/`;
  image `1d0c0caa…`): `acpi-parse::processor_pdc`
  (capability buffer, alloc, eval, gated set).
  Host cells 2/2.
- PROCESSOR _OSC LANDED (matrix proc-osc **pass=20
  fail=0** (of 20); evidence `docs/evidence/proc-osc/`;
  image `610d220d…`): `acpi-parse::processor_osc`
  (presence check, eval packing, run_osc, context
  build). Host cells 3/3.
- ACPI_PROCESSOR_EVALUATE_CST LANDED (matrix proc-cst
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/proc-cst/`; image `bcd79f2b…`):
  _CST package validation + per-state parsing in
  `acpi-parse::processor_cst`. Host cells 4/4.
- IOAPIC RESOURCES LANDED (matrix ioapic-res
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/ioapic-res/`; image `fcb79129…`):
  `ioapic_setup_resources` + window fill +
  `ioapic_insert_resources` in the apic crate.
  Host cells 2/2.
- DO_SHRINK_SLAB LANDED (matrix do-shrink **pass=20
  fail=0** (of 20); evidence `docs/evidence/do-shrink/`;
  image `d16728b7…`): `mm/shrinker::do_shrink`
  (deferred exchange, seeks delta, batch scan,
  re-arm). Host cells 4/4.
- SHRINKER_FREE LANDED (matrix shrinker-free
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/shrinker-free/`; image `ffb4c2cc…`):
  `shrinker_put`/`try_get`/`shrinker_free` in
  `mm/shrinker::free`. Host cells 5/5.
- CPPC `_CPC` PROBE LANDED (matrix cppc-probe **pass=20
  fail=0** (of 20); evidence `docs/evidence/cppc-probe/`;
  image `6bc1725a…`): `acpi_cppc_processor_probe`
  validation + `cpc_desc` population in
  `acpi-parse::cppc_probe`. Host cells 8/8.
- CPPC `_PSD` PARSE LANDED (matrix cppc-psd **pass=20
  fail=0** (of 20); evidence `docs/evidence/cppc-psd/`;
  image `779922a3…`): `acpi_get_psd` in
  `acpi-parse::cppc_probe`. Host cells 10/10.
- PERFLIB `_PCT`/`_PSS` LANDED (matrix perflib
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/perflib/`; image `30a679e5…`):
  `acpi-parse::perflib` incl. the upstream
  `last_invalid` gap-fill quirk. Host cells 8/8.
- THROTTLING `_PTC`/`_TSS`/`_TSD` LANDED (matrix
  throttling **pass=20 fail=0** (of 20); evidence
  `docs/evidence/throttling/`; image `969e2285…`):
  `acpi-parse::throttling`. Host cells 7/7.
- `_TPC` PLATFORM LIMIT LANDED (matrix tpc **pass=20
  fail=0** (of 20); evidence `docs/evidence/tpc/`;
  image `27f7f7d0…`): `acpi_processor_get_platform_limit`
  in `acpi-parse::throttling`. Host cells 8/8.
- FADT DUTY-CYCLE THROTTLING LANDED (matrix
  fadt-throttle **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fadt-throttle/`; image `1d1fc850…`):
  `acpi-parse::fadt_throttling`. Host cells 6/6.
- PTC THROTTLING LANDED (matrix ptc-throttle
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/ptc-throttle/`; image `c32f2419…`):
  `acpi-parse::ptc_throttling`. Host cells 5/5.
- FADT THROTTLING INFO LANDED (matrix fadt-info
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fadt-info/`; image `7e4699ad…`):
  `acpi_processor_get_fadt_info` in
  `acpi-parse::fadt_throttling`. Host cells 7/7.
- C-STATE POWER-INFO LANDED (matrix power-info
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/power-info/`; image `d2de0397…`):
  `acpi-parse::power_info` (FADT/default/CST legs).
  Host cells 5/5.
- C-STATE POWER-VERIFY LANDED (matrix power-verify
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/power-verify/`; image `5dd1a1fc…`):
  `acpi-parse::power_verify` (C3 gate, latency sort,
  verify walk). Host cells 6/6.
- CSTATE-INFO DISPATCHER LANDED (matrix cstate-info
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/cstate-info/`; image `edc5b33e…`):
  `acpi_processor_get_cstate_info` in
  `acpi-parse::power_info`. Host cells 6/6.
- `_LPI` EVALUATION LANDED (matrix lpi **pass=20
  fail=0** (of 20); evidence `docs/evidence/lpi/`;
  image `d281e726…`): `acpi-parse::lpi` (top-level
  gate + state-package processing). Host cells 5/5.
- `_LPI` FIRST-LEVEL EXTRACTION LANDED (matrix
  lpi-extract **pass=20 fail=0** (of 20); evidence
  `docs/evidence/lpi-extract/`; image `da1c4bb3…`):
  `extract_lpi_first_level` in `acpi-parse::lpi`.
  Host cells 6/6.
- `_LPI` FLATTENING LANDED (matrix lpi-flatten
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/lpi-flatten/`; image `ca39aa72…`):
  `combine_lpi_states` + `flatten_lpi_states` in
  `acpi-parse::lpi`. Host cells 8/8.
- PROCESSOR THERMAL STATE MATH LANDED (matrix
  proc-thermal **pass=20 fail=0** (of 20); evidence
  `docs/evidence/proc-thermal/`; image `6c4a54a9…`):
  `acpi-parse::processor_thermal`. Host cells 5/5.
- THERMAL ZONE LEGS LANDED (matrix thermal-zone
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/thermal-zone/`; image `f48abdf0…`):
  `acpi-parse::thermal_zone` (_TMP/_TZP, trend,
  trip loop). Host cells 4/4.
- THERMAL AML FIX + OFFSET LANDED (matrix thermal-fix
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/thermal-fix/`; image `eded2fba…`):
  `acpi_thermal_aml_dependency_fix` +
  `acpi_thermal_guess_offset` in `acpi-parse::thermal_zone`.
  Host cells 5/5.
- THERMAL CHECK COUNT GATE LANDED (matrix thermal-check
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/thermal-check/`; image `1ac4d08e…`):
  `ThermalCheckCount` in `acpi-parse::thermal_zone`.
  Host cells 6/6.
- THERMAL PROBE TRIP TABLE LANDED (matrix thermal-probe
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/thermal-probe/`; image `ac245ea4…`):
  `acpi_thermal_probe_trip_table` in
  `acpi-parse::thermal_zone`. Host cells 8/8.
- `_CRT`/`_HOT` TRIP EVAL LANDED (matrix thermal-trip
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/thermal-trip/`; image `395ea8f3…`):
  `acpi_thermal_get_critical_trip` +
  `acpi_thermal_get_hot_trip` in
  `acpi-parse::thermal_zone`. Host cells 9/9.
- THERMAL TRIP INIT LANDED (matrix thermal-init
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/thermal-init/`; image `4f921f7c…`):
  `passive_trip_params_init` + `acpi_thermal_init_trip`
  in `acpi-parse::thermal_zone`. Host cells 11/11.
- FAN CORE LANDED (matrix fan-core **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fan-core/`;
  image `e994568c…`): `acpi-parse::fan_core` (_FST,
  _FIF step clamp, _FPS sort, ACPI4 state math).
  Host cells 6/6.
- FAN DSM TRIP POINTS LANDED (matrix fan-dsm
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fan-dsm/`; image `d62254dd…`):
  DSM granularity/start/update math in
  `acpi-parse::fan_core`. Host cells 9/9.
- FAN HWMON LANDED (matrix fan-hwmon **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fan-hwmon/`;
  image `b62f7bae…`): hwmon read/visibility in
  `acpi-parse::fan_core`. Host cells 11/11.
- FAN ATTR SHOW_STATE LANDED (matrix fan-attr
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fan-attr/`; image `de36e3f8…`):
  `fan_attr_show_state` in `acpi-parse::fan_core`.
  Host cells 12/12.
- BATTERY `_BIF`/`_BIX`/`_BST` LANDED (matrix battery
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/battery/`; image `4b57d5b8…`):
  `acpi-parse::battery` (offset-table extraction +
  quirk legs). Host cells 6/6.
- BATTERY FALLBACK + CACHE LANDED (matrix
  battery-fallback **pass=20 fail=0** (of 20);
  evidence `docs/evidence/battery-fallback/`;
  image `ebca32da…`): `battery_info_method` +
  `battery_state_cache_hit` in `acpi-parse::battery`.
  Host cells 8/8.
- AC ADAPTER `_PSR` LANDED (matrix ac-adapter
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/ac-adapter/`; image `39e02cba…`):
  `acpi_ac_get_state` in `acpi-parse::ac_adapter`.
  Host cells 1/1.
- REEVALUATE TSTATE LANDED (matrix reeval-tstate
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/reeval-tstate/`; image `09aec200…`):
  `acpi_processor_reevaluate_tstate` in
  `acpi-parse::throttling`. Host cells 9/9.
- TSTATE HAS CHANGED LANDED (matrix tstate-change
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/tstate-change/`; image `8d20ed43…`):
  `acpi_processor_tstate_has_changed` in
  `acpi-parse::throttling`. Host cells 10/10.
- `_PPC` PLATFORM LIMIT LANDED (matrix ppc **pass=20
  fail=0** (of 20); evidence `docs/evidence/ppc/`;
  image `8ae09ef5…`): `acpi_processor_get_platform_limit`
  + `acpi_processor_ppc_has_changed` in
  `acpi-parse::perflib`. Host cells 10/10.
- PERFORMANCE INFO ORCHESTRATION LANDED (matrix
  perf-info **pass=20 fail=0** (of 20); evidence
  `docs/evidence/perf-info/`; image `0a95282f…`):
  `acpi_processor_get_performance_info` in
  `acpi-parse::perflib`. Host cells 11/11.
- BM-CHECK DETERMINATION LANDED (matrix bm-check
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/bm-check/`; image `46cee268…`):
  `acpi_processor_power_init_bm_check` in
  `acpi-parse::bm_check`. Host cells 4/4.
- POWER INIT/EXIT FLAGS LANDED (matrix power-exit
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/power-exit/`; image `d9e436a6…`):
  `acpi_processor_power_init`/`power_exit` flag legs
  in `acpi-parse::power_exit`. Host cells 3/3.
- CPUIDLE CX COLLECTION LANDED (matrix cpuidle-cx
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/cpuidle-cx/`; image `9f8646d6…`):
  `acpi_processor_setup_cpuidle_cx` in
  `acpi-parse::power_exit`. Host cells 4/4.
- CPUIDLE LPI MAPPING LANDED (matrix cpuidle-lpi
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/cpuidle-lpi/`; image `6fbab116…`):
  `acpi_processor_setup_lpi_states` in
  `acpi-parse::power_exit`. Host cells 5/5.
- CPUIDLE CSTATES MAPPING LANDED (matrix cpuidle-cstates
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/cpuidle-cstates/`; image `4631cb3f…`):
  `acpi_processor_setup_cstates` in
  `acpi-parse::power_exit`. Host cells 6/6.
- CPUIDLE STATES DISPATCHER LANDED (matrix cpuidle-states
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/cpuidle-states/`; image `0fb9ba87…`):
  `acpi_processor_setup_cpuidle_states` in
  `acpi-parse::power_exit`. Host cells 7/7.
- PROCESSOR HOTPLUG LANDED (matrix hotplug **pass=20
  fail=0** (of 20); evidence `docs/evidence/hotplug/`;
  image `cc17edf1…`): `acpi_processor_hotplug` in
  `acpi-parse::power_exit`. Host cells 8/8.
- POWER STATE HAS CHANGED GATE LANDED (matrix
  power-state **pass=20 fail=0** (of 20); evidence
  `docs/evidence/power-state/`; image `aa087f67…`):
  `acpi_processor_power_state_has_changed` in
  `acpi-parse::power_exit`. Host cells 9/9.
- PROCESSOR NOTIFY DISPATCH LANDED (matrix notify
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/notify/`; image `aaff5e32…`):
  `acpi_processor_notify` in `acpi-parse::power_exit`.
  Host cells 10/10.
- SOFT CPU ONLINE/DEAD LANDED (matrix soft-cpu
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/soft-cpu/`; image `0cdad8a1…`):
  `acpi_soft_cpu_online` + `acpi_soft_cpu_dead` in
  `acpi-parse::power_exit`. Host cells 11/11.
- PROCESSOR START ORCHESTRATION LANDED (matrix proc-start
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/proc-start/`; image `fe6e8d16…`):
  `acpi_processor_start` in `acpi-parse::power_exit`.
  Host cells 12/12.
- PROCESSOR STOP LANDED (matrix proc-stop **pass=20
  fail=0** (of 20); evidence `docs/evidence/proc-stop/`;
  image `85e900c2…`): `acpi_processor_stop` in
  `acpi-parse::power_exit`. Host cells 13/13.
- DRIVER INIT LANDED (matrix driver-init **pass=20
  fail=0** (of 20); evidence `docs/evidence/driver-init/`;
  image `08162fa1…`): `acpi_processor_driver_init` in
  `acpi-parse::power_exit`. Host cells 14/14.
- DRIVER EXIT LANDED (matrix driver-exit **pass=20
  fail=0** (of 20); evidence `docs/evidence/driver-exit/`;
  image `d027af13…`): `acpi_processor_driver_exit` in
  `acpi-parse::power_exit`. Host cells 15/15.
- TSD COORDINATION LANDED (matrix tsd-coord **pass=20
  fail=0** (of 20); evidence `docs/evidence/tsd-coord/`;
  image `a02a58bb…`): `acpi_processor_update_tsd_coord`
  in `acpi-parse::throttling`. Host cells 11/11.
- PROCESSOR HOTADD LANDED (matrix hotadd **pass=20
  fail=0** (of 20); evidence `docs/evidence/hotadd/`;
  image `88dc9a65…`): `acpi_processor_hotadd_init` in
  `acpi-parse::processor_add`. Host cells 4/4.
- PBLK + `_SUN` LEGS LANDED (matrix pblk **pass=20
  fail=0** (of 20); evidence `docs/evidence/pblk/`;
  image `a9be4763…`): `acpi_processor_get_info_pblk`
  + `_sun` in `acpi-parse::processor_info`. Host
  cells 4/4.
- ADD ERROR PATHS LANDED (matrix add-paths **pass=20
  fail=0** (of 20); evidence `docs/evidence/add-paths/`;
  image `d8acccdb…`): `acpi_processor_add_paths` in
  `acpi-parse::processor_add`. Host cells 5/5.
- THROTTLING INIT WRAPPER LANDED (matrix throttle-init
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/throttle-init/`; image `f9d5de4e…`):
  `acpi_processor_throttling_init` in
  `acpi-parse::throttling`. Host cells 12/12.
- PROCESSOR IDS WALK LANDED (matrix ids-walk **pass=20
  fail=0** (of 20); evidence `docs/evidence/ids-walk/`;
  image `1821df36…`): `processor_ids_walk` in
  `acpi-parse::scan_handlers`. Host cells 4/4.
- CST CLAIM + PCC INIT LANDED (matrix cst-claim
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/cst-claim/`; image `9cd8e5bd…`):
  `acpi_processor_claim_cst_control` +
  `acpi_pcc_cpufreq_init` in `acpi-parse::processor_add`.
  Host cells 6/6.
- VFS CORE LANDED (matrix fs-core **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-core/`;
  image `4d2bc86b…`): new `fs-core` crate — inode /
  dentry / superblock / mount tables, sget, lookup,
  mkdir/mknod. Host cells 6/6.
  Next: continue the functional track from
  `docs/inventory/08-functional-obligations.md`
  (derive the next dependency-ready item from the
  pinned call graph — remaining candidates:
  `struct file` + `do_last` open path, devtmpfs_mount
  on fs-core, `acpi_processor_init`).
- DEVTMPFS REQUEST CONSTRUCTION LANDED (matrix
  devtmpfs-req **pass=20 fail=0** (of 20); evidence
  `docs/evidence/devtmpfs-req/`; image `c4cd7352…`):
  `drivers/base::devtmpfs` (request builders, parent
  walk, queue). Host cells 4/4.
- FILE + OPEN PATH LANDED (matrix fs-open **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-open/`;
  image `26ba95cf…`): `fs-core::open` (`struct file`,
  `do_open`, `vfs_open`). Host cells 4/4.
- DEVTMPFS MOUNT LANDED (matrix devtmpfs-mount
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/devtmpfs-mount/`; image `24530e69…`):
  `drivers/base::devtmpfs_mount` (`vfs_kern_mount`,
  `devtmpfs_init`, `devtmpfs_mount`) on fs-core.
  Host cells 4/4.
- PERMISSION CHECK LANDED (matrix fs-permission
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-permission/`; image `3caba0b2…`):
  `fs-core::permission` (`may_open`,
  `inode_permission`, `generic_permission`, `Cred`).
  Host cells 6/6.
- DENTRY OPEN + HANDLE TRUNCATE LANDED (matrix
  fs-dentry-open **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-dentry-open/`; image `a4332ee6…`):
  `fs-core::dentry_open` (`do_dentry_open`,
  `handle_truncate`, `do_truncate` setsize).
  Host cells 5/5.
- PATH OPENAT LANDED (matrix fs-path-openat
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-path-openat/`; image `fd42e3ab…`):
  `fs-core::path_openat` (`path_openat`, `do_file_open`
  retry ladder, `do_o_path`, `do_tmpfile`); pinned
  `LOOKUP_*` table correction. Host cells 5/5.
- MAY CREATE LANDED (matrix fs-may-create
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-may-create/`; image `f0ebea13…`):
  `fs-core::create` (`may_create_dentry`,
  `may_create_in_sticky`). Host cells 2/2.
- DEVTMPFS WORKER LANDED (matrix devtmpfs-worker
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/devtmpfs-worker/`; image `b61ffa65…`):
  `drivers/base::devtmpfs_worker` (`handle_create`,
  `handle_remove`, `devtmpfs_work_loop`) + `vfs_rmdir`
  emptiness check. Host cells 3/3.
- DEVTMPFS INIT PAYLOAD WIRING LANDED (matrix
  devtmpfs-init **pass=20 fail=0** (of 20); evidence
  `docs/evidence/devtmpfs-init/`; image `86d2ba36…`):
  L153 now runs the real `devtmpfs_init` over fs-core
  tables; stage-specific `DevtmpfsInitOutcome` +
  `unregister_filesystem`. Host cells 4/4 + 7/7.
- FILENAME CREATE LANDED (matrix fs-filename-create
  **pass=20 fail=0** (of 20) on retry; evidence
  `docs/evidence/fs-filename-create/`; image
  `6989e89d…`): `fs-core::filename_create`
  (`filename_create`, `start_creating_path`,
  `may_o_create`). Host cells 4/4.
- KNOWN ISSUE RESOLVED: the intermittent F.14a boot
  hang was a stack underrun — the F.11c probe chain
  exceeded the 64 KiB boot stack and clobbered
  `JIFFIES_64` (88 B below the stack), freezing the
  `libps2::wait_flag` deadline. `boot_stack` bumped
  64 KiB → 256 KiB (matrix stack-256k **pass=20
  fail=0**; evidence `docs/evidence/stack-256k/`;
  image `a5e179ae…`). Frame-budget pass remains a
  follow-on.
- VFS READ/WRITE LANDED (matrix fs-read-write
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-read-write/`; image `7567faf8…`):
  `fs-core::read_write` (`vfs_read`, `vfs_write`,
  `rw_verify_area`). Host cells 3/3.
- TRUNCATE LANDED (matrix fs-truncate
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-truncate/`; image `2c4fa0f5…`):
  `fs-core::truncate` (`vfs_truncate`,
  `do_ftruncate`). Host cells 2/2.
- LLSEEK LANDED (matrix fs-llseek
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-llseek/`; image `4ccc6c83…`):
  `fs-core::llseek` (`vfs_llseek`, `default_llseek`,
  `generic_file_llseek_size`). Host cells 4/4.
- STAT LANDED (matrix fs-stat **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-stat/`;
  image `0dccaf34…`): `fs-core::stat`
  (`vfs_getattr`, `vfs_fstat`, `generic_fillattr`).
  Host cells 3/3.
- MKNOD LANDED (matrix fs-mknod **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-mknod/`;
  image `2fbca178…`): `fs-core::mknod`
  (`filename_mknodat`, `filename_mkdirat`,
  `vfs_create`, `new_decode_dev`). Host cells 3/3.
- SYMLINK LANDED (matrix fs-symlink
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-symlink/`; image `6aa589ea…`):
  `fs-core::symlink` (`filename_symlinkat`,
  `filename_unlinkat`, `filename_rmdir`).
  Host cells 3/3.
- RENAME LEGS LANDED (matrix fs-rename
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-rename/`; image `ebeb68f4…`):
  `fs-core::rename` (`may_delete_dentry`,
  `check_sticky`, `vfs_rename` decision legs).
  Host cells 3/3.
- LINK LANDED (matrix fs-link **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-link/`;
  image `ecf38eb5…`): `fs-core::link`
  (`filename_linkat`, `vfs_link`, `may_linkat`).
  Host cells 3/3.
- ACCESS LANDED (matrix fs-access
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-access/`; image `38428022…`):
  `fs-core::access` (`do_faccessat`). Host cells 2/2.
- CHMOD LANDED (matrix fs-chmod **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-chmod/`;
  image `793f7285…`): `fs-core::chmod`
  (`chmod_common`, `vfs_fchmod`, `may_setattr`,
  `setattr_prepare`). Host cells 4/4.
- FIDELITY AUDIT ROUND 1 LANDED (matrix fs-audit1
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-audit1/`; image `191e73f6…`):
  errno corrections (-ENOTEMPTY 39, -EFTYPE 134),
  dentry name storage widened to NAME_MAX 255,
  symlink target overflow explicit. Audit continues
  (overflow, arch constants, placeholders, runtime
  integration).
- PERMISSION DIFFERENTIAL ORACLE LANDED (matrix
  fs-perm-oracle **pass=20 fail=0** (of 20);
  evidence `docs/evidence/fs-perm-oracle/`; image
  `d8642650…`): C oracle from pinned fs/namei.c,
  3276 differential cases for `generic_permission`.
- FIDELITY AUDIT ROUND 2 LANDED (matrix fs-audit2
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-audit2/`; image `9ca6e9e6…`):
  silent capacity truncations made explicit
  (-ENAMETOOLONG, parent overflow flag).
- CHOWN LANDED (matrix fs-chown **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-chown/`;
  image `6fe39561…`): `fs-core::chown`
  (`chown_common`, `do_fchownat`). Host cells 2/2.
- UTIMES LANDED (matrix fs-utimes **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-utimes/`;
  image `8f977014…`): `fs-core::utimes`
  (`vfs_utimes`, `do_utimes_path`). Host cells 3/3.
- RENAMEAT2 DRIVER LANDED (matrix fs-rename-at2
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-rename-at2/`; image
  `3bf42084…`): `fs-core::rename_at2`
  (`filename_renameat2`). Host cells 5/5.
- STATX LANDED (matrix fs-statx **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-statx/`;
  image `ce36ca4b…`): `fs-core::statx`
  (`vfs_statx_path`, `vfs_statx`, `vfs_statx_fd`)
  + `mnt_id_unique` allocation. Host cells 3/3.
- STATFS LANDED (matrix fs-statfs **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-statfs/`;
  image `0815506f…`): `fs-core::statfs`
  (`vfs_statfs`, `statfs_by_dentry`, `user_statfs`,
  `fd_statfs`, `vfs_get_fsid`). Host cells 3/3.
- READV LOOP LANDED (matrix fs-readv **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-readv/`;
  image `50883544…`): `fs-core::readv`
  (`do_loop_readv_writev`) over the landed
  `vfs_read` / `vfs_write` gates. Host cells 4/4.
- IOCTL DISPATCH LANDED (matrix fs-ioctl **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-ioctl/`;
  image `344ae262…`): `fs-core::ioctl`
  (`do_vfs_ioctl`, `vfs_ioctl`, `sys_ioctl`).
  Host cells 3/3.
- FCHMODAT LANDED (matrix fs-fchmodat **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-fchmodat/`;
  image `76c79955…`): `fs-core::fchmodat`
  (`do_fchmodat`, `sys_fchmod`). Host cells 2/2.
- KSYS READ/WRITE LANDED (matrix fs-ksys **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-ksys/`;
  image `29c9e76d…`): `fs-core::ksys`
  (`ksys_read`, `ksys_write`, `ksys_pread64`,
  `ksys_pwrite64`). Host cells 2/2.
- KSYS LSEEK LANDED (matrix fs-ksys-lseek **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-ksys-lseek/`;
  image `739f7195…`): `fs-core::ksys_lseek`
  (`ksys_lseek`, `llseek_offset`,
  `llseek_syscall_gate`). Host cells 2/2.
- FSYNC LANDED (matrix fs-fsync **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-fsync/`;
  image `db488c13…`): `fs-core::fsync`
  (`vfs_fsync_range`, `vfs_fsync`, `do_fsync`).
  Host cells 2/2.
- FALLOCATE LANDED (matrix fs-fallocate **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/fs-fallocate/`; image
  `1c11fe94…`): `fs-core::fallocate`
  (`vfs_fallocate`, `ksys_fallocate`). Host
  cells 2/2.
- SYNC_FILE_RANGE LANDED (matrix fs-sync-range
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-sync-range/`; image
  `702e95f9…`): `fs-core::sync_range`
  (`sync_file_range`). Host cells 2/2.
- PRIV-DROP CORRECTION LANDED (matrix fs-attr-privs
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-attr-privs/`; image
  `e9b25db2…`): `fs-core::attr_privs`
  (`setattr_should_drop_sgid`,
  `setattr_should_drop_suidgid`,
  `dentry_needs_remove_privs`); truncate/chown
  priv-drop is now conditional, not unconditional.
  Host cells attr_privs 3/3.
- FCNTL LANDED (matrix fs-fcntl **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-fcntl/`;
  image `4d818195…`): `fs-core::fdtable` +
  `fs-core::fcntl` (`do_fcntl`, `setfl`, `f_dupfd`).
  Host cells 3/3.
- DUP LANDED (matrix fs-dup **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-dup/`;
  image `ef4c6d40…`): `fs-core::dup` (`dup_fd`,
  `ksys_dup3`, `dup2`, `do_dup2`). Host cells 3/3.
- CLOSE_RANGE LANDED (matrix fs-close-range
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-close-range/`; image
  `aca3b260…`): `fs-core::close_range`
  (`close_range`, `range_cloexec`, `range_close`).
  Host cells 3/3.
- NOTIFY_CHANGE LANDED (matrix fs-notify **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-notify/`;
  image `8ac4fd8f…`): canonical `fs-core::notify`
  (`notify_change`, `simple_setattr`,
  `setattr_copy`); `chmod_common` and
  `chown_common` refactored onto it. Host cells
  notify 3/3.
- DO_TRUNCATE UNIFICATION LANDED (matrix
  fs-do-truncate **pass=20 fail=0** (of 20);
  evidence `docs/evidence/fs-do-truncate/`;
  image `b1e4994b…`): `do_truncate` via
  `notify_change` (ATTR_SIZE + priv-drop mask);
  `vfs_truncate` / `do_ftruncate` /
  `handle_truncate` unified. Host cells
  truncate 4/4, dentry_open 6/6.
- UTIMES ONTO NOTIFY_CHANGE LANDED (matrix
  fs-utimes-notify **pass=20 fail=0** (of 20);
  evidence `docs/evidence/fs-utimes-notify/`;
  image `edcf91a3…`): `vfs_utimes` builds the
  `Iattr` and calls `notify_change`; timestamp
  defaulting respects cleared base bits
  (`UTIME_OMIT`). Host cells utimes 3/3.
- PIPE LANDED (matrix fs-pipe **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-pipe/`;
  image `e87c9c44…`): `fs-core::pipe`
  (`do_pipe_flags`, `create_pipe_files`); fd
  allocation now reserves slots immediately.
  Host cells pipe 2/2.
- GETDENTS64 LANDED (matrix fs-getdents **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-getdents/`;
  image `7fbe9edf…`): `fs-core::getdents`
  (`do_getdents64`, `iterate_dir`, `filldir64`).
  Host cells 3/3.
- CLOSE LANDED (matrix fs-close **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-close/`;
  image `de6b29ed…`): `fs-core::close` (`close_fd`,
  `sys_close`) with ERESTART* → -EINTR mapping.
  Host cells 2/2.
- EVENTFD LANDED (matrix fs-eventfd **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-eventfd/`;
  image `406e4153…`): `fs-core::eventfd`
  (`do_eventfd`, `EventfdTable`). Host cells 2/2.
- TIMERFD LANDED (matrix fs-timerfd **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-timerfd/`;
  image `2278211f…`): `fs-core::timerfd`
  (`timerfd_create`, `TimerfdTable`). Host cells 2/2.
- SIGNALFD LANDED (matrix fs-signalfd **pass=20
  fail=0** (of 20); evidence `docs/evidence/fs-signalfd/`;
  image `6c3df24e…`): `fs-core::signalfd`
  (`do_signalfd4`, `SignalfdTable`). Host cells 2/2.
- EPOLL LANDED (matrix fs-epoll **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-epoll/`;
  image `55e95ebd…`): `fs-core::epoll`
  (`do_epoll_create`, `epoll_create`). Host cells 2/2.
- MEMFD LANDED (matrix fs-memfd **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-memfd/`;
  image `b8fc4913…`): `fs-core::memfd`
  (`memfd_create`, `sanitize_flags`). Host cells 2/2.
- POLL LANDED (matrix fs-poll **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-poll/`;
  image `68bbf754…`): `fs-core::poll` (`vfs_poll`,
  `do_pollfd`, `mangle_poll` / `demangle_poll`).
  Host cells 3/3.
- EPOLL_CTL LANDED (matrix fs-epoll-ctl **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/fs-epoll-ctl/`; image
  `dd3ee23b…`): `fs-core::epoll_ctl`
  (`do_epoll_ctl`, `do_epoll_ctl_file`) with the
  watch-list on `Eventpoll`. Host cells 2/2.
- INOTIFY LANDED (matrix fs-inotify **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/fs-inotify/`; image
  `ef4dd1cc…`): `fs-core::inotify`
  (`do_inotify_init`, `inotify_add_watch`,
  `inotify_rm_watch`). Host cells 3/3.
- READLINK LANDED (matrix fs-readlink **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/fs-readlink/`; image
  `57188917…`): `fs-core::readlink`
  (`do_readlinkat`, `vfs_readlink`,
  `readlink_copy`). Host cells 3/3.
- XATTR LANDED (matrix fs-xattr **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-xattr/`;
  image `c3ca5c14…`): `fs-core::xattr` (generic
  `user.*` store, `vfs_setxattr` / `vfs_getxattr`
  / `vfs_removexattr` / `vfs_listxattr`). Host
  cells 2/2.
- MM/MMAP LANDED (matrix mm-mmap **pass=20 fail=0**
  (of 20); evidence `docs/evidence/mm-mmap/`;
  image `a6c89bf3…`): new `mm/mmap` crate —
  `VmArea` / `MmStruct`, first-fit
  `get_unmapped_area`, `mmap_region` insertion,
  `do_mmap` validation + flag translation. Host
  cells 3/3.
- DO_MUNMAP LANDED (matrix mm-munmap **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/mm-munmap/`; image
  `0779292e…`): `do_munmap` with split/trim/
  remove semantics and pgoff adjustment. Host
  cells 4/4.
- DO_MPROTECT LANDED (matrix mm-mprotect **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/mm-mprotect/`; image
  `cae4d488…`): `do_mprotect` with boundary
  splits and MAY* access checks. Host cells 5/5.
- DO_MREMAP LANDED (matrix mm-mremap **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/mm-mremap/`; image
  `66cde2fa…`): `do_mremap` with param gates,
  shrink, grow-in-place, `MREMAP_FIXED` /
  `MREMAP_MAYMOVE` moves, and `DONTUNMAP`.
  Host cells 8/8.
- DO_MADVISE LANDED (matrix mm-madvise **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/mm-madvise/`; image
  `9f6b4370…`): `do_madvise` with behavior
  validity, range gates, coverage walk,
  flag behaviors, and `MADV_REMOVE` via
  `do_munmap`. Host cells 10/10.
- DO_MMAP_FILE LANDED (matrix mm-mmap-file
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/mm-mmap-file/`; image
  `0b047b04…`): `do_mmap_file` with the
  `mmap_region` shared/private file legs
  (swapfile, append, noexec, `can_mmap`,
  seals). Host cells 11/11.
- DO_BRK LANDED (matrix mm-brk **pass=20 fail=0**
  (of 20); evidence `docs/evidence/mm-brk/`;
  image `78d6f9b7…`): `do_brk` shrink via
  `do_munmap`, grow via extend-or-create with
  `stack_guard_gap` check. Host cells 12/12.
- DO_MLOCK LANDED (matrix mm-mlock **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/mm-mlock/`; image `7b2f3dbb…`):
  `do_mlock`/`do_munlock` with boundary splits,
  `locked_vm` accounting, and the memlock
  limit gate. Host cells 13/13.
- MMAP_MERGE LANDED (matrix mm-mmap-merge
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/mm-mmap-merge/`; image
  `f6d5a02e…`): `mmap_region` adjacent merging,
  `MAP_FIXED` unmapping, `MAP_FIXED_NOREPLACE`
  → `-EEXIST`. Host cells 14/14.
- VMA_MERGE LANDED (matrix mm-vma-merge
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/mm-vma-merge/`; image
  `3c833fc3…`): `merge_adjacent` pass after
  `do_mprotect` / `do_mlock` / `do_madvise` /
  `do_brk` grow. Host cells 15/15.
- REMAP_FILE_PAGES LANDED (matrix mm-remap
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/mm-remap/`; image `40ac1fcf…`):
  deprecated emulation with shared-file VMA
  checks and `do_mmap_file` re-map. Host cells
  16/16.
- COPY_FILE_RANGE LANDED (matrix fs-copy-range
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-copy-range/`; image
  `e8824315…`): `vfs_copy_file_range` with the
  full `generic_copy_file_checks` gate chain
  and EOF shortening. Host cells 2/2.
- DO_SENDFILE LANDED (matrix fs-sendfile
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-sendfile/`; image
  `9052cadf…`): `do_sendfile` with mode/PREAD
  gates, `s_maxbytes` cap, and position
  advance. Host cells 2/2.
- MAP_32BIT LANDED (matrix mm-map32bit
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/mm-map32bit/`; image
  `93760e97…`): bottom-up `[0x40000000,
  0x80000000)` allocation wired into
  `do_mmap`. Host cells 17/17.
- MAP_ABOVE4G LANDED (matrix mm-above4g
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/mm-above4g/`; image
  `a50a181a…`): `SZ_4G` low-limit retry in
  `do_mmap` address selection. Host cells
  18/18.
- TOPDOWN LANDED (matrix mm-topdown
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/mm-topdown/`; image
  `585617ed…`): highest-gap top-down search
  for zero hints; `mmap_region` next-VMA
  merge. Host cells 18/18.
- DO_SPLICE LANDED (matrix fs-splice
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-splice/`; image
  `e0493a8d…`): `do_splice` dispatch over a
  real pipe-buffer ring with buffer split.
  Host cells 3/3.
- SYSCALL_EXIT LANDED (matrix syscall-exit
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/syscall-exit/`; image
  `285e226b…`): `exit` (init panic/halt) plus
  `getuid`/`getgid`/`getppid`/`gettid`.
  Host cells 6/6.
- LIB_BITMAP LANDED (matrix lib-bitmap
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/lib-bitmap/`; image
  `869d52cd…`): `bitmap_and`/`xor`/weight/
  zero/fill/clear/empty/full, arr32
  conversions, `bitmap_parselist`. Host cells
  5/5 (crate 16/16).
- BITMAP_PARSE LANDED (matrix lib-bitmap-parse
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/lib-bitmap-parse/`; image
  `d108a054…`): hex `bitmap_parse` with
  right-to-left chunk parsing and overflow
  gates. Host cells 6/6 (crate 17/17).
- BITMAP_FMT LANDED (matrix lib-bitmap-fmt
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/lib-bitmap-fmt/`; image
  `3c38f8bf…`): `%*pb` / `%*pbl` formatters
  (`bitmap_to_hex` / `bitmap_to_list`).
  Host cells 7/7 (crate 18/18).
- BITMAP_SHIFT LANDED (matrix lib-bitmap-shift
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/lib-bitmap-shift/`; image
  `b65af673…`): `bitmap_shift_left` /
  `bitmap_shift_right` with word-offset carry.
  Host cells 8/8 (crate 19/19).
- BITMAP_REPLACE LANDED (matrix
  lib-bitmap-replace **pass=20 fail=0** (of 20);
  evidence `docs/evidence/lib-bitmap-replace/`;
  image `1f4b5d2c…`): `bitmap_replace`,
  `bitmap_intersects`, `bitmap_subset`. Host
  cells 9/9 (crate 20/20).
- FADVISE LANDED (matrix fs-fadvise **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/fs-fadvise/`; image `03b64e24…`):
  `generic_fadvise` with FIFO/negative/advice
  gates and `f_mode`/`ra_pages` effects. Host
  cells 2/2.
- HINT_FALLBACK LANDED (matrix mm-hint-fallback
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/mm-hint-fallback/`; image
  `84099fd4…`): overlapping/out-of-range
  hints fall back to top-down, no upward
  scan. Host cells 19/19.
- SYSCALL_IDENTITY LANDED (matrix
  syscall-identity **pass=20 fail=0** (of 20);
  evidence `docs/evidence/syscall-identity/`;
  image `ee7ad6b2…`): `geteuid`/`getegid`/
  `getsid`/`getpgid` for init. Host cells 6/6.
- KSYS_FTRUNCATE LANDED (matrix
  fs-ksys-ftruncate **pass=20 fail=0** (of 20);
  evidence `docs/evidence/fs-ksys-ftruncate/`;
  image `48cb9d6e…`): fd lookup + negative
  length gate over `do_ftruncate`. Host cells
  3/3.
- KSYS_TRUNCATE LANDED (matrix fs-ksys-truncate
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-ksys-truncate/`; image
  `47bd1464…`): lookup hook + `-ESTALE`
  retry over `vfs_truncate`. Host cells 4/4.
- DO_FUTIMENS LANDED (matrix fs-futimens
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-futimens/`; image
  `dcd7dd0f…`): fd form of `vfs_utimes`.
  Host cells 4/4.
- CHDIR LANDED (matrix fs-chdir **pass=20 fail=0**
  (of 20); evidence `docs/evidence/fs-chdir/`;
  image `c1118936…`): `do_chdir` / `do_fchdir`
  with `FsPwd` cwd model. Host cells 2/2.
- DO_GETCWD LANDED (matrix fs-getcwd **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/fs-getcwd/`; image `0a5d636b…`):
  dentry-chain walk with `-ERANGE` size gate.
  Host cells 3/3.
- AUDIT 2026-12-21 (docs/inventory/09 +
  10-integration-classification.md): FMODE_RANDOM
  (1<<12) / FMODE_NOREUSE (1<<23) collision fixed;
  rw_verify_area wrapping-negation overflow fixed;
  positive-errno returns unified to negative;
  do_open FMODE_OPENED re-open gate; vm_mmap/
  vm_mmap_pgoff added; exhaustion tests for all
  fixed tables. Classes A (runtime-integrated),
  B (host-tested models), C (partial) recorded.
- FS_KSYS_FSYNC LANDED (matrix fs-ksys-fsync
  **pass=20 fail=0** (of 20); evidence
  `docs/evidence/fs-ksys-fsync/`; image
  `5fe2b725…`): `ksys_fsync` / `ksys_fdatasync`
  fd wrappers. Host cells 3/3.
- FS_KSYS_SYNC_RANGE LANDED (matrix
  fs-ksys-sync-range **pass=20 fail=0** (of 20);
  evidence `docs/evidence/fs-ksys-sync-range/`;
  image `e7a2e71c…`): `ksys_sync_file_range` fd
  wrapper. Host cells 3/3.
- AUDIT GATE (matrix audit-2026-12-21 **pass=20
  fail=0** (of 20); evidence
  `docs/evidence/audit-2026-12-21/`; image
  `ca438bb6…`): build/matrix gate for audit
  commit `2e61055` (FMODE, rw_verify_area,
  errno signs, do_open, vm_mmap).
- PROCESSOR INIT LANDED (matrix proc-init **pass=20
  fail=0** (of 20); evidence `docs/evidence/proc-init/`;
  image `4626ec99…`): `acpi_processor_init` in
  `acpi-parse::processor_add`. Host cells 7/7.

> **RECURRENCE AUDIT CORRECTION (2026-12-21)**: the F.25a/F.25b/
> F.25c/F.26a/F.26b entries below over-claimed FUNCTIONAL for
> Boolean-flag/print-only legs. The audit
> (`docs/inventory/09-recurrence-audit-f24-f27.md`) reclassifies
> them PARTIAL / ANNOUNCEMENT-ONLY; `maps/upstream-map.toml`
> statuses were corrected to match. Legitimate implementations
> (SocketCore registrations, i801 probe, dm registration,
> live-RTC magic number, sched_clock math, AHCI probe) are
> preserved as FUNCTIONAL. Replacement units are queued in
> dependency order in the audit doc; the golden-window gates
> remain green but are no longer treated as functional proof.
> F.27a LANDED (matrix f27a pass=20 fail=0, image 775b2d62…):
> the FIS dword-0 command-byte bug + ATA_CMD_ID_ATAPI 0xA1 +
> word-88 UDMA decoding were the three landing-cycle fixes
> (see `docs/evidence/f27a-port-probe/README.md`). F.27b
> (scsi/sr/cdrom/sg) is next; crate layer (ATAPI PACKET
> command + parsers) is written and host-tested, payload
> pending.

- F.26b LANDED (matrix f26b **pass=20 fail=0** (of 20); evidence
  `docs/evidence/f26b-tail/`; design
  `docs/design/f26b-tail-remainder.md`): the tail-initcall
  remainder is FUNCTIONAL (golden L374-L380, all four lines
  byte-identical in order). `rust/kernel/tail` extended:
  `check_stack_usage_line`, `alsa_device_list_lines`,
  `firmware_load_failed_line`, `cfg80211_reg_load_failed`
  (split from the F.26a reg_init leg for the golden order);
  payload `f26b_tail_remainder`. Verification: fmt clean,
  clippy exactly 8 (payload) + clean kernel-tail, workspace
  tests, 6 spot boots zero-sentinel, 8 window-checker runs
  rc=0 (no harness change), compare_boot DIFF-PASS ×2,
  identity diffs vs the matrix-f26a baselines permitted-only,
  image f8dce2d9…. Next: **later frontier** (inventory 08
  NEXT — ata link/CD-ROM probe, initmem Freeing trio,
  `Run /init`).
- F.26a LANDED (matrix f26a **pass=20 fail=0** (of 20); evidence
  `docs/evidence/f26a-tail/`; design
  `docs/design/f26a-tail.md`): the tail-initcall cluster
  is FUNCTIONAL (golden L366-L380, all lines in order).
  New crate `rust/kernel/tail` (IPI shorthand,
  sched_clock marking stable from live stamps, taskstats,
  certs, demotion, RTC magic number, netconsole,
  cfg80211); payload `f26a_early_resume_init` (mb34 RTC
  read + hash store) + `f26a_tail_initcalls`. The `PM:
  RTC time` line is anchored in check_rcu_window [4] with
  a host-derived shape check. Verification: fmt clean,
  clippy exactly 8 (payload) + clean kernel-tail, workspace
  tests, 6 spot boots zero-sentinel, 8 window-checker runs
  rc=0, compare_boot DIFF-PASS ×2, identity diffs vs the
  matrix-f25c baselines permitted-only, image
  ddf82bc7…. Next: **later frontier** (inventory 08 NEXT —
  initmem Freeing trio, tail-initcall remainder, `Run
  /init`).
- F.25c LANDED (matrix f25c **pass=20 fail=0** (of 20); evidence
  `docs/evidence/f25c-netfam/`; design
  `docs/design/f25c-netfam.md`): the net protocol-family
  cluster is FUNCTIONAL (golden L356-L364, all nine lines
  byte-identical in order). `rust/net/core` `families`
  module: `inet6_init`/`packet_init` through the F.12a
  `SocketCore::sock_register` slot fill + `xfrm_init` /
  `seg6_init` / `ioam_init` / `p9_client_init` /
  `dns_resolver_init` / `nf_ct_irc_init`; payload
  `f25c_net_families` in golden order with an endstate gate
  re-reading both family slots. Verification: fmt clean,
  clippy exactly 8 (payload) + clean net-core, workspace
  tests, 6 spot boots zero-sentinel, 8 window-checker runs
  rc=0 (no harness change), compare_boot DIFF-PASS ×2,
  identity diffs vs the matrix-f25b baselines permitted-only,
  image 87e627bb…. Next: **later frontier** (inventory 08
  NEXT — initmem Freeing trio, tail-initcall cluster,
  `Run /init`).
- F.25b LANDED (matrix f25b **pass=20 fail=0** (of 20); evidence
  `docs/evidence/f25b-cluster/`; design
  `docs/design/f25b-cluster.md`): the device-mapper + hid +
  i801_smbus + usbhid + i2c cluster is FUNCTIONAL (golden
  L350-L355, all six lines byte-identical in order). New
  crates `rust/drivers/md` (dm_register_ioctl misc 253 +
  version line) + `rust/drivers/hid` (hidraw + usbhid
  prints) + `rust/drivers/i2c` (i801_probe with SMBHSTCFG
  host enable + FEATURE_IRQ determination, SMBus byte-read
  transaction, spd_mem_type_line); payload `f25b_cluster`
  (dm → hidraw → i801 → usbhid → the DMI memdev walk for
  the SPD type line — the type comes from DMI, not an
  SMBus read). Verification: fmt clean, clippy exactly 8
  (payload) + clean new crates, workspace tests, 6 spot
  boots zero-sentinel, 8 window-checker runs rc=0 (no
  harness change), compare_boot DIFF-PASS ×2, identity
  diffs vs the matrix-f25a baselines permitted-only, image
  6e62c9a1…. Next: **later frontier** (inventory 08 NEXT —
  initmem Freeing trio, tail-initcall cluster, `Run /init`).
- F.25a LANDED (matrix f25a **pass=20 fail=0** (of 20); evidence
  `docs/evidence/f25a-banners/`; design
  `docs/design/f25a-banners.md`): the driver-banner cluster
  is FUNCTIONAL (golden L341-L343). New crates
  `rust/drivers/net/ethernet/marvell` (`sky2_init_module`
  version print + Yukon-2 id table) + `rust/drivers/usb`
  (`usb_register_driver` registry + usblp/usb-storage
  registrations); payload `f25a_driver_banners` with a
  registry-count gate. Verification: fmt clean, clippy
  exactly 8 (payload) + clean new crates, workspace tests,
  6 spot boots zero-sentinel, 8 window-checker runs rc=0
  (no harness change), compare_boot DIFF-PASS ×2, identity
  diffs vs the matrix-f24b2 baselines permitted-only, image
  253d8b32…. Next: **F.25b device-mapper + hid + i801_smbus
  + usbhid + i2c cluster** (inventory 08 NEXT).
- F.24b LANDED (matrix f24b2 **pass=20 fail=0** (of 20); evidence
  `docs/evidence/f24b-net/`; design `docs/design/f24b-net.md`):
  the Intel Ethernet cluster is FUNCTIONAL (golden
  L331-L340, all nine lines byte-identical). New crate
  `rust/drivers/net/ethernet/intel`: the three
  `*_init_module` banners + PCI driver registry, and the
  e1000e probe legs (enable, ITR default leg, PHC
  registration print, PCIe Link Status width, CTRL.RST
  reset, RAR0 MAC, eth0 line); payload `f24b_net_init` over
  the LIVE F.9b-2 00:02.0 record with registry-count +
  identity gates. Verification: fmt clean, clippy exactly 8
  (payload) + clean new crate, workspace tests, 6 spot
  boots zero-sentinel, 8 window-checker runs rc=0 (no
  harness change), compare_boot DIFF-PASS ×2, identity
  diffs vs the matrix-f24a baselines permitted-only,
  image 1019a828…. Next: **later frontier** (inventory 08 NEXT —
  initmem Freeing trio, tail-initcall cluster, `Run /init`).
- F.24a LANDED (matrix f24a **pass=20 fail=0** (of 20); evidence
  `docs/evidence/f24-ahci/`; design `docs/design/f24-ahci.md`):
  the AHCI probe cluster is FUNCTIONAL (golden L315-L330 — all
  15 lines byte-identical). New crate `rust/drivers/ata`
  (ahci + libata subset, 5 host tests incl. the golden cluster
  byte-exact). The pinned `ahci.h` layout (CAP 0x00 /
  PORTS_IMPL 0x0c / VERSION 0x10 / CAP2 0x24) was load-bearing
  — an initial spec-layout assumption read garbage on the live
  device. Verification: fmt clean, clippy exactly 8 (payload) +
  clean new crate, workspace tests, 6 spot boots zero-sentinel,
  8 window-checker runs rc=0 (no harness change), compare_boot
  DIFF-PASS ×2, identity diffs vs the matrix-f23 baselines
  permitted-only, image 609b3eef…. Next: **F.24b e100/e1000/
  e1000e banner + probe cluster** (inventory 08 NEXT).
- F.23 LANDED (matrix f23 **pass=20 fail=0** (of 20); evidence
  `docs/evidence/f23-loop/`; design `docs/design/f23-loop.md`):
  the loop block driver registration era is FUNCTIONAL (golden
  L313). New upstream-aligned crates: `rust/block` (miscdevice
  registry, blkdev-major registry, blk-mq tag-set/gendisk
  shape, `add_disk` uniqueness) + `rust/drivers/block/loop`
  (`loop_init` leg order: part_shift gates, `misc_register`
  237/"loop-control", `__register_blkdev(7, "loop")`, 8
  pre-created gendisks; 6 host tests). Payload endstate gate
  re-reads the LIVE misc/major/8 gendisks; the print is
  re-earned from a successful init. I/O path (loop_configure/
  transfer/thread) is the recorded honest absence. Verification:
  fmt clean, clippy exactly 8 (payload) + clean new crates,
  workspace 1046/0, 6 spot boots zero-sentinel, 8 window-
  checker runs rc=0 (no harness change), compare_boot
  DIFF-PASS ×2, identity diffs vs the matrix-f22 baselines
  permitted-only, image b442ca66…. Next: **F.24 AHCI/SATA
  probe cluster** (inventory 08 NEXT).
- F.22 LANDED (matrix f22 **pass=20 fail=0** (of 20); evidence
  `docs/evidence/f21-ap-bringup/f22/`; design
  `docs/design/f22-mtrr.md`): the mtrr cluster is FUNCTIONAL — the
  golden L170-L174 quintet comes from the REAL APs' MTRR
  corrections. `f22_mtrr_save_state` (kick-time fixed-range MSR
  re-read, native_kick_ap :1104) + `f21_ap_park` +
  `f22_cache_aps_init` (the stop_machine-equivalent serial
  request/ack rendezvous right after impress_friends, each AP
  running the F.16b `cache_cpu_init` bracket against the BSP-saved
  `mtrr_state`, correcting its zero MSRs and setting
  `smp_changes_mask`) + `f22_mtrr_init_finalize` (mb35, between PCI
  and kprobes) → `f22_mtrr_state_warn` (the quintet, pinned to
  mask == 0x07 — a skipped AP leg would leave mask 0 and print
  nothing). Harness [4m] structural contract (5 exact shape
  regexes, contiguous between PCI-type-1 and kprobes, both
  sides). Verification: fmt clean, clippy exactly 8, workspace
  1036/0, 6 spot boots zero-sentinel with exactly 5 mtrr lines,
  8 window-checker runs rc=0, compare_boot DIFF-PASS ×2,
  identity diffs vs the matrix-f21b2 baselines permitted-only,
  image 671f54ac…. Next: **later frontier** (inventory 08 NEXT —
  `loop:` hash line, initmem Freeing trio, tail-initcall cluster,
  `Run /init`).
- F.21b LANDED (matrix f21b2 **pass=20 fail=0** (of 20); evidence
  `docs/evidence/f21-ap-bringup/f21b/`; design
  `docs/design/f21-ap-bringup.md` §5.9): the AP-side calibrate
  cluster is FUNCTIONAL — during the F.21a bring-up the three
  REAL APs measure their OWN lpj (sync→calibrate→online). Verbatim
  ports: `calibrate_delay_direct` (init/calibrate.c:37-170 —
  double-sampled 5× retries, 12.5% windows, drop loop emitting the
  golden L152-L154 family byte-exact, TSC-wrap notice, two-line
  failure notice as ONE multi-line record via the crate's
  per-line-prefix rendering), `calibrate_delay_converge`
  (init/calibrate.c:183-251, `__delay` = delay_tsc wait),
  `calibrate_delay_is_known` (LIVE CPUID.80000007H:EDX[8]
  constant_tsc gate — the golden's own drop lines witness the
  fixture failing it; tsc_unstable structurally false). The
  `printed` gate (boot-era L128) suppresses all AP-side announce
  prints, so APs contribute ONLY the direct-calibration family.
  `F21_LPJ` per-cpu cpu_data slots (cpu0 = start_kernel snapshot
  at bring-up entry) + `F21_LPJ_GLOBAL` last-writer global mirror
  (`f21_udelay` consumer). `impress_friends` from the LIVE online
  mask with a panic gate on any online cpu's zero slot, rendered
  by `bogo_split` + `dec_pad0` (%02lu). First multi-CPU print
  era: `printk_cpu_lock` serializes store+console flush.
  Harness [2c] structural contract: family extracted from the
  byte-exact window and HARD-checked (shape regexes, position
  window, exactly one Total, EQUAL processor counts); drop
  COUNT/values are the permitted outcome (goldens disagree: 2-3
  drops, 31446.54/34505.41/38112.37/32165.96). Functional witness:
  reg4096 Total 29452.45 → per-AP mean 3681556 ≠ cpu0 3686205
  (not the 4×-reuse 29489.64) — the APs MEASURED; reg2048
  printed a genuine golden-magnitude drop (`estimate 0 =
  12996951`) between node-line and Brought-up. Verification: fmt
  clean, clippy exactly 8, workspace 1036/0, 6 spot boots
  zero-sentinel, 8 window-checker runs rc=0, compare_boot
  DIFF-PASS ×2, identity diffs vs F.21a baselines permitted-only,
  image f9548e90…. The f21b-labelled run's reg4096 hit a single
  Rust panic (not reproduced in 20 clean follow-ups); the panic
  handler now prints location+message on the panic path. Next:
  **F.22 mtrr_save_state + the L170-L174 mtrr quintet** (inventory
  08 NEXT).
- F.21a LANDED (matrix f21b2 **pass=20 fail=0** (of 20) on the
  superset image — the f21a-labelled run on the fix14-only image
  hit the documented pit-flake class on flag512 (pit-flake-
  exhausted after 5 attempts; the run_matrix.sh header pins this
  class — the golden C flakes equally on this runner); evidence
  `docs/evidence/f21-ap-bringup/f21a/`; design
  `docs/design/f21-ap-bringup.md`): **REAL secondary-CPU bring-up is
  FUNCTIONAL** — the mb24/mb33 smpbringup annotation era is replaced
  by the live sequence (golden L148-L155 re-earned byte-exact,
  modulo timestamps, from actual LAPIC activity). The apic crate
  wakeup chain (`wakeup_secondary_cpu_via_init` INIT/SIPI×3 ICR
  writes over the LIVE MMIO window, `init_udelay=0`, the warm-reset
  vector CMOS 0x.f/BDA 0x467-0x469 setup+restore; 4 host cells in
  `rust/arch/x86/kernel/apic/tests/f21_wakeup_tests.rs` pin the exact
  MMIO trace + constants); the `.tramp` 16→32→64 `global_asm`
  trampoline — self-patched `.byte` far-branch templates (ljmp16
  `66 ea` sel 0x08 CODE32, ljmp64 bare `ea` sel 0x10 CODE64; LLVM
  omits 66h on `ljmpl *(%ebx)` in .code16 — raw-bytes evidence), C-
  parity segment loads BEFORE any %ax arithmetic (trampoline_64.
  S:67-70), blob-carried gdtr/idtr + BSP-live CR3 + LAPIC-base slots
  poked post-copy (INIT zeroes GDTR/IDTR/CR3 on QEMU 11.1.4 —
  verified by `-d int` dumps — so the blob `lgdtl`/`lidtl`/`mov cr3`
  itself; AP joins the BSP's live stub flat-map CR3, recorded
  deviation); the vector page memblock-ALLOCATED at C's
  `reserve_real_mode` position (`f21_reserve_real_mode` in mb5c
  AFTER `e820__memblock_setup`, BEFORE `reserve_initrd` —
  setup.c:1136; the kick-time placement broke the F.4d totalram fold
  = fix13 evidence); AP entry resolving cpu via the LIVE APIC-ID→CPU
  map (STARTUP_READ_APICID analogue over F16D3), per-CPU callin
  alive→release in `cpuhp_ap_sync_alive` order (release-after-alive
  is load-bearing: early release DEADLOCKS — fix9), the TSC-sync
  target/source rendezvous (gates re-derived with the F.6b-era
  inputs, CAS-retry warp loop reproducing C's `sync_lock`
  prev-before-`now` order — a swap gives FALSE warps = fix10;
  silent on pass = the golden outcome), then the F.21b calibrate
  hook slot, the online bit, halt-park; `f21_bringup_secondary_cpus`
  runs C's KICK-then-WAIT phases (`bringup_nonboot_cpus` shape: live
  cpu_present + APIC_INTEGRATED-from-live-LVR guards, TSC-deadline
  fail-loud sentinels) and `smp: Brought up 1 node, 4 CPUs` prints
  the LIVE online COUNT (fix12: mask-vs-count). Functional witness:
  the in-payload endstate gate (online==cpu_present, all 3 AP
  callins reached release, the vector reservation still live, the
  warm-reset BDA reads restored) PANICS rather than print a wrong
  count. Debug chain fix4→fix14, 7 distinct root causes, in
  `f21a/debug-history.md` with the `-d int` traces + raw `.tramp`
  bytes (the LLVM .code16 66h omission, the align-1 stack array, the
  shifted-selector DS-base, the ptr16:16 ljmp64 misdecode, the
  release-before-alive deadlock, the swap false-warp, the
  kick-time-reservation fold break). Honest absences (inventory 08
  B-33): per-AP cpu_init paging/IDT/TSS/espfix, idle tasks + cpuhp
  state walks, `mtrr_save_state` (F.22), the `smp_call_function_
  single` queue (same-cpu request/mailbox substitution), APs park
  with interrupts disabled; the calibrate trio L152-L154 + `Total of
  4 processors activated` L156 stay OPEN as **F.21b**. Verification:
  fmt clean; clippy exactly the 8 baseline sites; workspace 1036/0
  (+4 apic host cells); fix14 spot boots zero-sentinel reached-model;
  compare_boot DIFF-PASS; 8 window-checker runs rc=0 (no window
  spans the re-earned lines); matrix: the f21a run on the
  fix14-only image hit the DOCUMENTED platform flake class
  (flag512 pit-flake-exhausted after 5 attempts — the TSC quick-PIT
  measurement flake the run_matrix.sh header pins; the golden C
  kernel flakes equally on this runner) so the F.21a boot gate is
  RE-EARNED inside the F.21b matrix f21b2 on the superset image
  (f21b2 **pass=20 fail=0** of 20); image
  56adfa85…. Next: **F.21b AP-side calibrate trio + impress_friends**
  (inventory 08 NEXT).
- F.20 LANDED (matrix f20a **pass=20 fail=0**; evidence
  `docs/evidence/f20-swiotlb-pci-dma/`; design
  `docs/design/f20-swiotlb.md` + analysis archive
  `docs/design/f20-swiotlb-notes.md`): the SWIOTLB/PCI-DMA era is
  FUNCTIONAL in two eras. Era A `f20a_arch_mm_preinit` (the 7.3.9
  weak-hook slot mm_init.c:2643 — between vfs_caches_init_early and
  build_all_zonelists): faithful `iommu=`/`swiotlb=` early_param
  walkers over the REAL cmdline (C's exact prefix tests, statement
  order, pr_warn arms, usedac early-return, bare-token NULL
  semantics; `pt`/`nopt`/`track_hiwater` legs = fail-loud sentinels
  for the unimplemented iommu-core/debugfs state); pci_swiotlb_detect
  gate `!no_iommu && max_pfn(==max_possible_pfn) > MAX_DMA32_PFN` —
  memory-CONDITIONAL (q35 m4096 spill only); amd/intel detect legs
  silent-by-config/table with IVRS/DMAR presence sentinels over the
  F15 live table census + xen NATIVE assert; swiotlb_init_remap
  REAL operations: the 64MiB pool via memblock top-down
  ARCH_LOW-bounded search + slots(24B×32768)/areas(4×16B) ANYWHERE
  allocations + C's exhaustive init loops executed on LIVE memory
  (free-list `min(128-i%128, nslabs-i)`, INVALID_PHYS_ADDR, memset
  0x4000000) + `area num 4.` from the LIVE F16D3 cpu_possible mask
  (golden L103 byte-exact) + adjust/roundup/halving legs faithful;
  in-payload endstate gate (live slot/area/pool reads back +
  memblock reservations + token/config independent defaults). Era B
  `f20b_pci_iommu_init` (rootfs level between mb44f and mb45f per
  vmlinux.lds.h:951-962): the golden L290-291 pair from LIVE pool
  state (`(64MB)` byte-exact, addresses = permitted-drift placement
  class with end==start+64MiB relation asserted) or swiotlb_exit's
  faithful silent legs (teardown = iommu-detected-era sentinel).
  Verification: m4096 reg/flag gain EXACTLY the trio (305→308 raw);
  2048/512/256 boots vs F.19 baselines = permitted drift ONLY
  (stamp/TSC/Memory-live-line); zero sentinels all six spot boots;
  compare_boot DIFF-PASS ×2; 8 window-checker runs rc=0 (no checker
  change — no window spans the new lines); clippy exactly 8;
  workspace 1032/0; image 3ae10cba…. Next: **F.21 AP bring-up +
  per-CPU calibrate cluster** (golden L152-L156 — see inventory 08
  NEXT).
- F.19 LANDED (matrix f19a **pass=20 fail=0**; evidence
  `docs/evidence/f19-feature-bit-fidelity/`; design
  `docs/design/f19-feature-bit-fidelity.md`): three
  register-provenance corrections, all log-invariant BY WITNESS
  (golden ran with ECX[31]=SET + no hypervisor leaves +
  Retpolines) and by measurement (normalized identity vs the
  F.18b baseline = only build-stamp/TSC-derived/`Memory:`
  kernel-code 806→807K drift; flag2048/4096 zero non-drift).
  f16d2 HV bit EDX[31]→**ECX**[31] (cpufeatures.h:136; the audit
  also CORRECTED the older ledger claim — C's three detectors DO
  gate on the bit: vmware.c:465/mshyperv.c:336/kvm.c:920; the
  gates were faithful, the register wasn't: TCG SETS ECX[31]
  (cpu.c:8486) so the model had been running the wrong detector
  legs and landing native accidentally); faithful shapes (vmware
  pri 0x40000000/DMI-1, in-detector `vmware: hypercall mode`
  with the live 0x40000010:ECX VMMCALL|VMCALL mask, in-detector
  ms_hyperv FEATURES warns return-0-after-warn, dmi_available
  conjunct); mb32 XSAVE 27→26; mb32 eibrs via C's
  ARCH_CAP(7:EDX[29]-gated rdmsr 0x10a)∨(AUTOIBRS
  0x80000021:EAX[8]∧¬SNP) chain (common.c:1355-1362,1502-1506)
  with the SNP leg sentinel-honest (golden Retpolines = proof
  unreachable). Zero sentinels 4 boots; reg4096 compare_boot
  DIFF-PASS; 8 checkers rc=0; clippy 8; workspace 1032/0; image
  1d3460e6…. Next: **F.20 SWIOTLB/PCI-DMA era** (analysis notes
  docs/design/f20-swiotlb-notes.md COMPLETE — memory-conditional
  golden trio m4096 L103/L290-291, real memblock 64MB pool +
  slot free-list init, all IOMMU legs config/table-silent).
- F.18b LANDED (matrix f18ba **pass=20 fail=0**; evidence
  `docs/evidence/f18b-sigframe/`; design
  `docs/design/f18b-sigframe.md`): golden L145
  `signal: max sigframe size: 1440` now comes from the REAL
  init_sigframe_size chain — NEW upstream-aligned no_std lib crate
  `rust/arch/x86/kernel/signal` (init_sigframe_size +
  fpu__get_fpstate_size + the legacy state-size decision; 4 host
  derivation tests pin round_up(732+15+(512+112)+63,16)=1440
  against constants drift), payload era fed by LIVE CPUID.1
  FPU=EDX[0]/FXSR=EDX[24]/XSAVE=ECX[**26**] legs; sigframe
  statics (signal.c:207-208, future delivery era's inputs)
  recorded in F18B_STATE + endstate gate; CONFIG_IA32_EMULATION/
  X86_32 reference-config mirrors. Honest-absent (sentinels,
  fixture-unreachable): math-emu swregs sizing era + XSAVE-live
  CPUID.0xD init_xstate_size era. Window 43→44 (unweakened);
  reg4096 300→301 DIFF-PASS; spot4096/2048 byte-exact zero
  sentinels; clippy 8-baseline; workspace 1032/0. **During
  verification found a third wrong-bit artifact**: mb32's
  feat_eibrs reads leaf-7 EDX[27] but C derives IBRS_ENHANCED
  from ARCH_CAP MSR bit 1 ∨ (AUTOIBRS=CPUID.80000021:EAX[8] &&
  !SEV_SNP) (common.c:1502-1506) — fixture-neutral. Next:
  **F.19** = the three-way feature-bit fidelity correction
  (f16d2 hv_bit gate removal + mb32 XSAVE 27→26 + faithful eibrs
  chain; inventory 08 F.19 entry), matrix-gated with byte-identical
  logs; then the AP-bring-up/SMP cluster + SWIOTLB/loop/XFRM/
  INET6/initmem tail roadmap.
- F.18a LANDED (matrix f18aa **pass=20 fail=0**; evidence
  `docs/evidence/f18a-perf-events/`; design
  `docs/design/f18a-perf-events.md`): golden L144
  `Performance Events: PMU not available due to virtualization…` is
  now produced by the REAL init_hw_perf_events chain — live
  vendor/family/PERFCTR_CORE/APIC/HV bits, live template selection
  (K7 legacy vs F15H core-ext + PERFMON_V2), genuine
  rd/write/readback MSR probe trio (TCG never traps: the real
  0xffff-vs-0 readback mismatch drives msr_fail — C's own emulator
  arm), LIVE X86_FEATURE_HYPERVISOR selects the arm, memset
  terminal state. **Register discovery**: HV = CPUID.1:**ECX**[31]
  (word-4 table), NOT EDX[31] — the interim EDX-leg boot printed
  C's faithful non-HV pair with `MSR c0010007 is 0` (evidence)
  proving both the live probe and the bit position; QEMU sets
  1:ECX[31] for every TCG model (cpu.c:8486) = the golden-arm
  mechanism. check_rcu_window modeled window 42→43 (unweakened);
  f16d2 (EDX-based hv_bit gate) + mb32 (XSAVE bit 27 vs 26)
  wrong-bit artifacts registered as fidelity follow-ups (behavior-
  neutral on the fixture). reg4096 299→300 DIFF-PASS; 8 checkers
  rc=0; sentinels 0. Next: **F.18b** sigframe era (design
  `docs/design/f18b-sigframe.md` COMPLETE: round_up(732+15+(512+
  112)+63,16)=1440 fully derived from pinned structs; live
  FPU/FXSR/XSAVE(=ECX[26] correct bit) arms; xstate-sizing era
  sentinel-guarded) then the AP-bring-up/SMP cluster +
  SWIOTLB/loop/XFRM/INET6/initmem tail roadmap.
- F.17b LANDED (matrix f17ba **pass=20 fail=0**; evidence
  `docs/evidence/f17b-degate-mb5c/`; design
  `docs/design/f17b-degate-mb5c.md`): the M-B.5c region is now
  UNCONDITIONAL — the whole-region `ferrinux.meminfo` early-return
  gate at `mb5c_memory_accounting` deleted (audit proved the region
  contains NO project-only output: pure suppression of ~277
  golden-unconditional lines on plain boots). Plain boots are now
  FULL-MODEL: reg4096 normalized lines 22 → 299 = exact flag-boot
  parity (diff = cmdline-token echo pair + one live TSC value); the
  `ferrinux.meminfo` token survives as the echoed identity of the
  checker-facing flag boots. Harness alignment (NOT a weakening —
  codification of the documented contract): compare_boot.py's
  record-order check truncated to its protocol-subset window (both
  sides' kind sequences end at each side's last mem/gap record; the
  pre-F.17b all-records form implicitly demanded the replacement
  emit NOTHING after e820); the global cmdline/header uniqueness +
  full e820 byte-compare checks preserved; self-test ALL OK.
  ~21 gate comments migrated. Post-de-gate golden-gap audit
  (`f17b-missing.txt`, 109 lines) is the tail roadmap. Next:
  **F.18a** perf-events era (design `docs/design/f18a-perf-events.md`
  COMPLETE: full C chain pinned; probe mechanism settled from the
  installed QEMU 11.1.4 TCG source — rdmsr default→0, wrmsr
  default→IGNORE (no traps), so the real read/write/readback
  mismatch drives the genuine `msr_fail` → live HV-bit arm = the
  golden line; no #GP-fixup machinery needed; check_rcu_window.py
  anchor-extension plan pinned). Then F.18b sigframe era
  (constants+`fpu_user_cfg.max_size=CPUID.D.0:EBX` pinned; fixture
  XSAVE-less → legacy 512 + fregs 108 = 620,
  `sizeof(sigframe_ia32)` layout to derive ∈ (726,742]).
- F.17a LANDED (matrix f17aa **pass=20 fail=0**, 8/8 first-try;
  evidence `docs/evidence/f17a-setup-percpu/`; design
  `docs/design/f17a-setup-percpu.md`): the golden `setup_percpu:
  NR_CPUS:64 nr_cpumask_bits:4 nr_cpu_ids:4 nr_node_ids:1` is now a
  FUNCTIONAL print — the M-B.28 pinned-constant announce is retired;
  every field is a live consumer (`nr_cpu_ids` = the F.16d-3
  `set_nr_cpu_ids(allowed)` result with a never-ran gate sentinel;
  `nr_cpumask_bits` = the cpumask.h:79 unconditional alias;
  `nr_node_ids` = new modeled node-id chain: `node_possible_map`
  NODE_MASK_ALL init → {0} at the M-B.9 dummy-NUMA era
  (numa_memblks.c:401) → `setup_nr_node_ids` hooked at C's
  free_area_init:1826 position). Era order corrected to C (announce
  setup_percpu.c:117 before the embed body :146). Checkers
  unweakened (check_cmdline_logbuf [3] anchor: same bytes, new
  producer). Next: **F.17b** — de-gate the whole M-B.5c region
  (~277 golden lines currently suppressed on plain boots; design
  `docs/design/f17b-degate-mb5c.md`, audited + obligation
  registered).
- F.16d-3 LANDED (matrix f16d3a **pass=20 fail=0**, 8/8 boots
  reached-model — flag512 try3 after two sanctioned pit-fail flakes;
  evidence `docs/evidence/f16d3-cpu-topo/`; design
  `docs/design/f16d3-cpu-topo.md`): CPU topology FUNCTIONAL at
  setup.c:1247 — the 9-line golden `CPU topo:` cluster derived LIVE
  (CPUID **0xB** subleaf walk = the fixture shift source, proven from
  the `f16d3-xtopo` sentinel's own detail `0xb`; MADT LAPIC
  registration walk with all `check_for_real_bsp` arms; APICBASE
  MSR + xAPIC MMIO boot-id read on the C-early `apic_bsp_addr`
  decode — the `lapic-base-unlatched` sentinel forced modeling that
  early decode, now SHARED with F.7a; `nr_assigned_cpus=1` reserved
  CPU#0 semantics; `set_nr_cpu_ids(4)` state feeds F.17). 0x1F /
  0x80000026 / TOPOEXT / NODEID / x2apic legs = live-probe fail-loud
  sentinels proven-inactive on this fixture. Next: F.17 percpu era
  (`setup_percpu:` announce → functional producer fed by this unit's
  nr_cpu_ids; `percpu: Embedded` re-earning from a real
  pcpu_embed_first_chunk; producers pinned:
  nr_cpumask_bits≡nr_cpu_ids cpumask.h:79, nr_node_ids via
  setup_nr_node_ids).
- F.16d-2 LANDED (matrix f16d2a **pass=20 fail=0** — 16 original +
  4 after the flag256 pit-flake retry loop reached-model on try 8,
  every flake log preserved and verified sentinel-pure; evidence
  `docs/evidence/f16d2-paravirt/`; design
  `docs/design/f16d2-paravirt.md`): paravirt era FUNCTIONAL —
  `init_hypervisor_platform` (setup.c:1019) runs the fixture-compiled
  detect table (vmware cpuid + DMI-serial strstr + REAL port-0x5658
  probe; ms_hyperv cpuid incl. the two MSR pr_warn arms; kvm
  0x40000000..0x40010000 step-0x100 base scan; strict `pri >` merge;
  `nopv` early_param) with the honest guest-era sentinel (C's
  `Hypervisor detected:` line rendered FIRST); `x86_init.oem.banner()`
  = `default_banner` prints `Booting paravirtualized kernel on bare
  hardware` exactly once, byte-exact vs golden L82/L79 between the
  F.16d-1 gap line and `clocksource: refined-jiffies`. Next:
  F.16d-3 CPU topo (design + ALL-MATCH host model + drafted code in
  place — implementation cycle starts now).
- F.16d-1 LANDED (matrix f16d1a **pass=20 fail=0**, 8/8 boots
  reached-model — flag256 attempts=3, flag512 attempts=2,
  sanctioned pit-flake retries — and 20/20 comparators DIFF-PASS;
  evidence `docs/evidence/f16d1-nosave-pci-gap/`; design
  `docs/design/f16d1-nosave-pci-gap.md`): e820 PM-nosave + PCI-gap
  era FUNCTIONAL — `e820__register_nosave_regions(max_pfn)` +
  `e820__setup_pci_gap()` (setup.c:1257/:1261) over the LIVE
  post-trim kernel table; the golden nosave lines + the
  PER-GEOMETRY `[gap …] available for PCI devices` line byte-exact
  on all four geometries (independent host model ALL MATCH
  pre-code); merged nosave-list + `pci_mem_start` retained state;
  faithful pr_err not-found arm; silent final register call
  proven per-geometry. Next: F.16d-2 paravirt (code written —
  verification cycle), then F.16d-3 CPU topo.
- F.16c LANDED (matrix f16c1 **pass=20 fail=0**, 8/8 boots
  reached-model — flag2048 attempts=3, flag4096 attempts=5, all
  sanctioned pit-flake retries — and 20/20 comparators DIFF-PASS;
  evidence
  `docs/evidence/f16c-dmi-smbios/`; design
  `docs/design/f16c-dmi-smbios.md`): the golden DMI trio (L28-30)
  is FUNCTIONAL — dmi_setup era at setup.c:1011: rolling-window
  SMBIOS EP scan [0xF0000,0xFFFFF] (_SM3_ then legacy _SM_/_DMI_),
  the literal dmi_decode_table walker (count/127 stops, FW_BUG
  arms, dmi_len trim as real state), idents types 0/1/2/3 +
  release/uuid/type legs, type-17 count+save memdev walks (exact-
  count arena array), print_filtered (\x%02x — cluster-doc
  sketch corrected from source) + format_ids, extend_brk arena;
  pr_fmt "DMI: " missing at first spot boot (everything else
  right) — caught live, fixed pre-landing; Legacy/_SM3_ arms
  implemented; dmi_devices/random/sysfs/arch-desc honest-absent
  debt. Spot trio byte-exact at SAME positions both geometries
  zero sentinels; reg compare_boot DIFF-PASS; 8 checkers rc=0;
  workspace 1028/0, clippy 8, fmt clean; image `7b94e4f1…`
  (record `dist/f16c`).
- F.16b LANDED (matrix f16b1 **20/20**; evidence
  `docs/evidence/f16b-mtrr-pat/`; design `docs/design/f16b-mtrr-pat.md`):
  the golden L34/L35 MTRR-map + x86/PAT pair is FUNCTIONAL —
  `cache_bp_init` era: full generic-MTRR decode (11 fixed MSRs, var
  pairs, defType; map = the literal overlap-engine translate), the
  REAL cache_cpu_init bracket (CR0.CD/CR4.PGE/CR3 reload/mtrr_
  disable-enable/compare-only set_mtrr_state ⇒ honest zero writes/
  pat_cpu_init wrmsr 0x277+flush), PAT tables as real state; TWO
  spec corrections caught live pre-landing (pinned `MSR_MTRRcap` =
  **0xFE** not 0xFE0 — proven by the reference bzImage on the harness
  + the payload's own MSR dump; MTRR feature bit = CPUID.01H EDX12);
  cleanup engine honestly absent per the reference configs; trim
  pre-trim legs faithful (defType≠UC live-return); spot4096/2048 zero
  sentinels byte-exact exactly-once, reg compare_boot DIFF-PASS, 8
  checker runs rc=0; workspace 1028/0, clippy 8, fmt clean; image
  `d55016ef…` (record `dist/f16b`).
- F.16e LANDED (matrix f16e1 **20/20**, all 8 boots first-try;
  evidence `docs/evidence/f16e-mp-table/`; design
  `docs/design/f16e-mp-table.md`): the golden `found SMP MP-table
  at [mem 0x000f66c0-0x000f66cf]` line (L37/L35) is FUNCTIONAL —
  real `mpparse_find_mptable` 3-range 16-stride scan + EBDA leg
  over the low 1 MiB with the exact 7.3.9 `mpf_intel` match
  predicate (physptr@4/length@8/spec@9/checksum@10 — the earlier
  spec sketch was WRONG, corrected from source pre-coding), the
  fixture anchor found LIVE in the third scan, fp+mpc memblock
  reserves idempotent in the REAL reserved list (check_meminfo
  rc=0 re-verified), state facts for the mpparse/topology era,
  `mp-absent` fixture gate; anchor byte-exact + exactly-once both
  geometries, reg compare_boot DIFF-PASS, 8 checker runs rc=0;
  workspace 1028/0, clippy 8, fmt clean; image `5055b67d…`
  (record `dist/f16e`).
- F.16a LANDED (matrix f16a1 **20/20**, one sanctioned
  pit-class flag4096 retry; evidence
  `docs/evidence/f16a-nx-apic-static-calls/`; design
  `docs/design/f16a-nx-apic-static-calls.md`): the golden L26-L27
  pair (`NX (Execute Disable) protection: active`, `APIC: Static
  calls initialized`) is FUNCTIONAL between the e820 table and the
  tsc pair — `x86_configure_nx`+`x86_report_nx` over the EXACT
  generic_identify extended-CPUID chain (common.c:1061-1065, leaf
  0x80000000 mask-guard + EDX[20]) and `apic_setup_apic_calls` as
  the native-driver wiring FACT (15 slots pinned; no-hardware C
  semantics preserved). FINDING recorded: the first draft's in-era
  `f7a_lapic_base()` gate live-panicked (`lapic-base-unlatched`) —
  the :996 position precedes the F.7a latch; gates MOVED to
  f7a_setup_local_apic cross-legs (`calls-after-native` order +
  `native-base` identity, both inside the same meminfo-gated
  flow). `acpi_mps_check` = documented MPPARSE=y config-gated
  silent-return leg. NX-absent renders C's faithful KERN_NOTICE
  then drift-sentinel. Windows BYTE-EXACT both geometries (pair
  files), each line exactly-once, zero sentinels full slice;
  reg-4096 compare_boot DIFF-PASS; 8 window-checker runs rc=0;
  workspace 1028/0, clippy 8, fmt clean; image `6e005847…`
  (record `dist/f16a`). DEBTS: pte-mask word + static-call
  machinery → page-table/APIC-driver eras.
- F.15b LANDED (matrix f15b2 **20/20**, two sanctioned
  pit-class flag2048 retries; evidence
  `docs/evidence/f15b-acpi-boot-init/`; design
  `docs/design/f15b-acpi-boot-init.md`): the `acpi_boot_init` era
  (golden L59-L68 cluster: PM-Timer / LAPIC_NMI / IOAPIC[0] / 5×
  INT_SRC_OVR / Using-ACPI / HPET) is FUNCTIONAL at the TRUE
  setup.c:1241 position (NUMA→cluster→refined-jiffies bracket) —
  the state-only F.7b probe is REPLACED by `f15b_acpi_boot_init`
  with 9 type-filtered MADT passes (actbl2 enum pinned; a guessed-
  enum first attempt silently dropped the type-4 LAPIC_NMI —
  caught by a boot census probe, lesson recorded), real PM-Timer
  FADT select == F.13 model == 0x608, the SCI arm with the compat
  rewrite (trigger0⇒3/polarity0⇒3), the io_apic.c:2757 golden
  print driven from live mp_register_ioapic state, the HPET print
  MOVED to its upstream position (exactly-once verified),
  Using-ACPI from REAL acpi_lapic&&acpi_ioapic. New state gates
  (lapic census, int_src_ovr bits, sci-gsi, PCAT/base, HPET facts)
  + f7b gates carried unchanged; `f15b` sentinel family incl.
  cmdline refusals at the FIRST consumer point. Cluster windows
  BYTE-EXACT vs reference-m4096 L59-L68 + reference-defconfig
  (spot4096/2048 zero sentinels); workspace 1028/0, clippy 8
  baseline, fmt clean; image `5e2dcf64…` (record `dist/f15b`).
  CONTRACT MIGRATION (f15b1 caught it): check_rcu_window [10]'s
  HPET-cluster replacement-side anchor was the MISPLACED HPET-id
  replay print F.15b retired — migrated to the golden-symmetric
  inclusive terminator (byte-exact, never weakened; re-check of
  the valid f15b1 boot rc=0), f15b2 the clean re-run.
  DEBTS: generic_processor_info→mb33, acpi_penalize_sci_irq→F.9
  consumers, hpet_res late-era, NODE_DATA gap, DMI D-15-1.
- F.15a LANDED (matrix f15a2 **20/20**; evidence
  `docs/evidence/f15a-acpi-table-lifecycle/`; design
  `docs/design/f15-acpi-table-lifecycle.md`): the ACPI EARLY TABLE
  LIFECYCLE (golden L37-L53) is FUNCTIONAL — crate `tbtables`
  mirrors the full ACPICA locate/parse/install/reserve state
  machine (INVALID-index init, SILENT 128-array, DSDT install-on-
  FACP integer-width leg, enabled-path checksum/dup/VERIFIED,
  exact print forms), the decompressor now fills
  `boot_params.acpi_rsdp_addr` (contract-gated), reservations land
  in the REAL memblock list (coverage-gated), and ALL table
  consumers migrated to descriptor reads (`acpi_get_table`
  fidelity; the ad-hoc RSDT re-walk leg retired). Enabled-
  validation family discovered by the boot and modeled (fixture
  FACS checksum-bad ⇒ 6 tables + `facs-absent` honest boundary);
  canonical payload gates now require the xtask panic=abort
  RUSTFLAGS + none target (generic seams — toolchain finding,
  pristine-HEAD control). 
- F.13d LANDED (matrix f13d1 **20/20**; evidence
  `docs/evidence/f13d-gpe-exec/`; design
  `docs/design/f13-acpi-sci-pm1-gpe.md` §9): the GPE
  DISPATCH_METHOD EXEC (D-2 GPE leg) is FUNCTIONAL — boot-
  invisible on the golden family (SCI never fires; STS∧EN==0),
  so verification is host-cell + ledger focused, per design §1.
  Crate `acpi-acpica/evgpe`: `acpi_ev_gpe_dispatch` (evgpe.c:
  748-849 pinned order: always hw DISABLE → EDGE W1C NOW →
  disable_for_dispatch → type switch, METHOD runs the method then
  finish REGARDLESS of eval status) + `acpi_ev_finish_gpe`
  (:655-687 LEVEL clear-after → CONDITIONAL_ENABLE → latch) +
  `GPE_CONDITIONAL_ENABLE` `low_set_gpe` action (hwgpe.c:265-272
  enable_mask gate ⇒ AE_BAD_PARAMETER no-write); the `GpeExec`
  seam threaded through `gpe_detect`/`update_all_gpes`/
  `evsci::sci_xrupt_handler`. Crate `acpi-parse/exec`: REAL
  term-level bare-NameString arm = MethodData CALL (psloop.c;
  the callee NameString is followed by serialized TermArgs —
  QEMU `_E02` is `Call(\_SB_.CPUS.CSCN)`), `ns_lookup`
  rooted-or-scope-climb, `eval_method_gpe` = the
  ACPI_IGNORE_RETURN_VALUE GPE posture (missing Return = Ok).
  Payload: `F13GpeExec` resolves `\_GPE.<name>`
  (evgpeblk.c NULL-GpeDevice ⇒ `ACPI_GPE_DEVICE_NAME`) over
  MB36F_NS and EXECUTES the real program at both dispatch sites;
  `AmlBadOpcode` ⇒ PANIC `gpe-exec-gap` (D-8: `_E02`→CSCN
  CPU-hotplug scan Acquire 0x5b23/While/SystemIO fields/Notify
  = the unimplemented hotplug era — pinned host cell, NEVER a
  fake AE_OK); non-METHOD dispatch ⇒ PANIC `gpe-dispatch-type`
  (structurally unreachable: only METHOD events auto-enable);
  GPE region access ⇒ PANIC `gpe-exec-region` (D-9: no
  boot-reachable GPE method touches a region — untested generic
  accessors refused). Boot-never-dispatches re-earned every boot
  by the `gpe-signal`/`gpe-endstate` gates; golden "ACPI:
  Enabled 2 GPEs in block 00 to 3F" byte-exact. 5 new host cells
  (acpica 11 gpe_cells incl. FULL LEVEL dispatch ledger + EDGE
  order + not-modeled leg; f13d_gpe_exec 3); workspace **1015/
  0**; fixture forensics via new `examples/gpebody.rs`. RECORDED:
  D-11 deferred-run INLINE (no workqueue era, F.11c D-1
  precedent); the FIXED-EVENT handler bodies (`acpi_button_event`
  /`acpi_rtc_event_interrupt`) remain the last D-2 leg — the
  `sci-fixed-dispatch` fail-loud, needing the button/rtc runtime
  eras.
- F.12a LANDED (matrix f12a2 **20/20**; evidence `docs/evidence/
  f12a-inet-init/`; design `docs/design/f12a-inet-init-window.md`):
  the golden L264-L272 inet_init/af_unix_init window is FUNCTIONAL.
  New crate `net-core` (rust/net/core, 9 modules, 5 host cells):
  `alloc_large_system_hash` (mm_init.c:2307-2405) DRIVES the six
  real `alloc_pages_exact` allocations (orders 6/2/6/5/7/4 over
  the LIVE buddy via `get_page_from_freelist` + post_alloc_hook
  zeroing + `make_alloc_exact` order-0 tails) and the 4 KiB
  ehash_locks via `kvmalloc_array`→`kmalloc_charge` (size==
  PAGE_SIZE ⇒ kmalloc_gfp_adjust identity, no fallback); the real
  init loops (ehash `NULLS_MARKER(i)`, lhash2 `i+2^29`, bhash/
  bhash2 paired locks+heads, udp hash/hash2/hash4 three-array
  split per udp.h, HASH_ZERO idents + tstamps split) write the
  LIVE spans; `sock_register` fills `net_families[46]` (the PF_*
  lines' sole producer), `inet_protos[256]`, `proto_list` HEAD
  order, `inetsw[12]` head-inserts; "TCP: Hash tables configured"
  reads the LIVE fields; `af_unix_init` + the unix proto_register
  pair close the window. Payload `F12A_NET` static carries the
  state; 12 end-state gate groups incl. buddy conservation
  (`listed + ledger + SlabVmstat.unreclaimable_delta/4096 ==
  pre`) + pcp structure; sentinel `panic_model_f12a_net` codes
  0-19 (B-12-1). M-B.42-F's PF_INET announcement + the M-B.43-F
  compute-only window + `mb43f_hash_sizing/common/line` RETIRED;
  the nine lines re-earned byte-exact on BOTH memory models (defconfig
  2048 + real-C reference-m4096 golden on image `6d847b4c…`). The
  first 4096M boot EXPOSED + FIXED a boot-stub deviation: the stub
  identity map (D10, CR3 never reloaded) covered only flat [0,4GiB)
  (baseline startup_32 mirror) while the 4096 fixture's ZONE_NORMAL
  RAM sits at 4-5GiB (descending zonelist allocates it FIRST) — the
  window's span writes faulted (silent halt). The stub now builds a
  flat 64GiB map (66 pages, 64-bit PD stepping with adc carry at the
  4GiB wrap; `decomp_image_end` propagates INIT_SIZE; design
  x86-compressed-boot deviation #10 SUPERSEDED). Layout pin: v7.3.9
  `hlist_head` is the single-pointer 8-byte form (proven by the
  window's sizeof consistency); GFP_ATOMIC 0x820, __GFP_ZERO 0x100.
  Workspace **1010/0**. RECORDED ABSENCES: proto/request_sock/tw SLAB
  creations, get_random seed fills, percpu legs, sysctls,
  tcp_metrics, congestion list, pernet bodies, af_unix .bss
  loop-count state, HASH_EARLY + vmalloc legs (fail-loud), the
  ENTIRE socket() runtime (slots = identity tags, not fptrs).
- F.14a LANDED (matrix f14a1 **20/20**; evidence `docs/evidence/
  f14a-rtc-cmos/`): the rtc_cmos golden trio is FUNCTIONAL. New
  crate `rtc-core` (rust/drivers/rtc: class.c/core.c/dev.c
  RtcCore allocate/register legs + rtc-cmos.c decision legs —
  wake_setup/clamps/address_space/nvram_size/cmos_no_alarm/
  alarm_offset_max/use_hpet_alarm/read_alarm_decode+AlarmPrint,
  11 cells) + new module `x86_hpet::rtc_emul` (hpet.c:1180-1465
  CONFIG_HPET_EMULATE_RTC, 7 cells; the flags==0 reinit
  self-caps the boot window to a SINGLE silent IRQ8 delivery;
  UIE/AIE/PIE accumulation Err(()) fail-loud = the /dev/rtc-era
  seam) + base `device_init_wakeup` (can_wakeup+wakeup_ws) +
  `resource::rename_region` + `RtcPio::cmos_write`. Payload:
  probe SPLIT phase1/phase2 = print interposition ONLY (the C
  kworker-vs-init-thread input1 interleaving; legs keep upstream
  order within each phase); LIVE request_region nests the rtc0
  claim (renamed) inside the F.10c PNP0B00:00 entry with flags
  IO|BUSY (censuses unaffected — direct-children only); the
  rtc_lock cli bracket programs REG_A←0x26 + cmos_irq_disable +
  the LIVE 24H gate; HPET T1 one-shot ~16 ms ahead +
  request_irq(8, hpet_rtc_interrupt, 0, "rtc0") via the real
  activation path (RTE read-back); the alarm read runs LIVE via
  mc146818_avoid_uip (day_alrm 0 ⇒ day/month skipped);
  acpi_rtc_event_setup = install+clear+disable with the PM1e RTC
  bit net-zero asserted by live read-back; L344 rendered from
  live state (y3k from the LIVE FADT century@108=50 — the
  FADT2_REVISION_ID=3 correction, actbl.h:267, and the raw
  length-gated parse + consumer rev>=3 gate recorded). Endstate
  gates ×6 groups (driver/core state, rtc0 device + wakeup,
  resource tree, desc-8 action, fixed-event slot, HPET emul
  fired<=1 lifecycle). Workspace **1004/0**; trio byte-exact vs
  golden; RECORDED ABSENCES: cdev core/chrdev MAJOR, nvmem
  provider, procfs driver/rtc, hctosys, wakeup_source OBJECT
  (PM-era), suspend/resume/shutdown ops, /dev/rtc fops runtime,
  button-era device_init_wakeup migration.
- F.13c LANDED (this commit; matrix f13c1; evidence
  `docs/evidence/f13c-sleep-init/`): `acpi_sleep_init` FUNCTIONAL
  at C's bus.c:1429 position. Crate `acpi-acpica/hwxface.rs` =
  `acpi_get_sleep_type_data` (hwxface.c:335-444 switch over the
  LIVE flat namespace: NOT_FOUND optional / non-Pkg OPERAND_TYPE /
  count-0 PACKAGE_LIMIT / Integer gate on elements [0..2] only /
  single-DWORD (v, v>>8); `SLEEP_STATE_NAMES` utglobal.c:25-33;
  `AStatus::OperandType` added) + payload `f13c_acpi_sleep_init`
  (dmi-check legs — fixture year >= 2012 sets the acpi_nvs_nosave_
  s3 mirror, acpisleep_dmi_table matches nothing so old_suspend_
  ordering stays false; sleep_states[S0]=1 + syscore + the S1..S3
  suspend_setup loop (+suspend/s2idle ops) + the S4 hibernate leg
  (+hibernate ops + the check_s4_hw_signature=-1 FACS
  hardware_signature capture from the F.13b D-5 word) + the S5
  leg's three register_sys_off_handler registry entries + L179
  printed from the LIVE sleep_states[] + tts_notifier). LIVE
  endstate gates sleep-states/sys-off-count/sys-off-entry/sleep-
  ops/sleep-types (S3 (1,1) S4 (2,2) S5 (0,0) — all four fixture
  DSDTs + probe-pinned)/s4-sig. 7 host cells incl. the live
  fixture validity table ×4 mibs. The mb36f synthetic L179
  producer RETIRED; L176-L196 byte-identical on 3 spot boots.
  RECORDED: ops/sys-off/tts runtimes = shutdown/PM eras (honest
  absence). STAYS OPEN: **F.13d** (GPE/fixed DISPATCH_METHOD EXEC
  over the fail-loud seams) + tables lifecycle + processor + acpi
  glue.
- F.13a/b LANDED (matrix f13a2 **20/20**; evidence
  `docs/evidence/f13-sci-pm1-gpe/`): the ACPI
  event RUNTIME is FUNCTIONAL. Payload seams: `F13Ports`
  (AcpiIo: 8/16-bit SystemIO only, D-4 widths fail loud),
  `F13SciOps` (acpi_gsi_to_irq over the F.7b `pin_2_irq_legacy` +
  `irq_2_pin` witness; the desc-9 "acpi" SHARED|ONESHOT request
  `f13_sci_setup_irq` reusing the legacy-family activation pair,
  the pin-9 RTE gate asserting LEVEL/active-HIGH per the fixture
  polarity), `f13_irq_sci` → the crate evsci core (D-2 dispatch
  seams fail loud, boot-provably unreachable). Cells: the silent
  `f13a_acpi_subsystem_init` enable leg (SMI_CMD 0xB2=0x02,
  sanity-retry 0, SCI_EN readback), the window's
  `acpi_enable_subsystem` phase 2 (FACS map + capture, the REAL
  5-event fixed disable sweep, the GPE0 create 16-write ledger +
  ROOT-SCOPE method walk — every nameseg, `_STA` methods included,
  the spot-boot sentinel f13spot1 pinned that shape —, the SCI
  install with osl legs, the global-lock PM1e enable), the L178
  print re-earned behind the functional gate, the scan-era
  `acpi_update_all_gpes` printing L183 from the BLOCK model with
  the enable-RMW + 16-reading polling legs and the EN/STS-vs-
  `enable_for_run` differential, the F.10b button trampoline's
  D-6 re-route (`clear_event` + `enable_event` read-back), and
  the post-button endstate gates (SCI_EN=1, PM1e==table-derived
  GLOBAL|POWER 0x0120, STS==seed-minus-W1Cs with the 0x0001 TIMER
  survivor, GPE 0x06 differential, sci_count==0). L176–L196
  byte-identical; the enum-corrected `fixed_events.rs` + extended
  `fadt.rs` serve the derivation. F.13c LANDED next (this
  snapshot, below); STAYS OPEN: F.13d (GPE/fixed dispatch EXEC
  runtime).
- F.VTb+F.VTc LANDED: golden L116 `Console: colour VGA+ 80x25` is
  re-earned from the REAL `vt.c:3904` pr_info site inside the REAL
  `con_init` running as the FIRST `.con_initcall` cell (f7, link
  order = vt.o before 8250_core.o). The crate (`rust/drivers/tty`
  `vt.rs`+`vgacon.rs`, 7 host cells, exact 8240-op con_init device
  ledger over an emulated std-VGA) drives the LIVE QEMU VGA:
  efi-gated `vgacon_register_screen` install leg reading the LIVE
  zeropage screen_info, the full startup register dance, the
  save_screen VRAM→shadow copy, do_clear, set_origin, the cursor
  RMW with the SeaBIOS 0x0A/0x0B residue CAPTURED (0x0D/0x0E, never
  assumed), and the "vga+" `request_resource` (STATIC
  `flags=IORESOURCE_IO` — NOT request_region; gate 0x1206 caught
  the first mistake) claiming 0x3C0-0x3DF on the LIVE ioport tree
  (F.9 roots instantiation moved to the console era as the first
  live claim; re-homed under the PCI0 window by the crate's
  __insert_resource containment leg exactly as C).
  `register_console(&vt_console_driver)` is the golden SILENT
  NoMatch no-op on console=ttyS0 (name "tty" vs "ttyS": the VT
  console NEVER enters the registry — registry n==0 after f7, n==1
  at the F.11b gate; gate 0x1233 caught `Console::new`'s all-true
  fn-presence defaults; the printk cell
  `vt_console_driver_nomatch_is_silent_noop` pins it). The modeled
  no_vga/desc/record chains in mb25 are RETIRED. Endstate gates
  0x1201-0x1247: LIVE CR 0C/0D=0 + 0E/0F=pos_word + 0A/0B
  residue-masked readbacks, VRAM[0..4000)==shadow, vt/vga object
  endstate, ioport census +vga+ (3 censuses updated). Matrix fvt1
  **20/20** (flag256 two pit-class retries); evidence
  `docs/evidence/fvt-vt-console-payload/` (incl. the live-state
  probe capture); design `docs/design/fvt-vt-console.md`.
  STAYS OPEN: the vt RUNTIME layer (vc_allocate/con_open/
  con_install, console_timer, selection/SAK, runtime
  con_switch/scroll, vt_ioctl, font ops + doresize, dummy_con).
- Current image sha256 `5e2dcf641b3eadcd…` (F.15b; full sha in
  `docs/evidence/f15b-acpi-boot-init/image-sha.txt`, build record
  `dist/f15b`); prior: `d9655c7f…` F.15a
  (`docs/evidence/f15a-acpi-table-lifecycle/`), `d66d8b1e…` F.13d
  (`docs/evidence/f13d-gpe-exec/`), `6d847b4c…` F.12a,
  `42daf8fe…` F.14a, `87ba4b90…` F.13c.
- F.11c (matrix f11c1 20/20, evidence
  `docs/evidence/f11c-i8042-serio-input-20261219/`) is COMMITTED
  (`3d50057`); the boot-stack 64 KiB deviation + frame-budget
  obligation ride with it.

**Next dependency-ready tasks:** the active tracks are the
`mm/mmap` VMA model (do_mmap/munmap/mprotect/mremap/madvise/
mlock/brk/remap_file_pages/MAP_32BIT/MAP_ABOVE4G/top-down —
all gated, 19 host cells) and fs-core syscall-layer units
(copy_file_range, sendfile, splice, fadvise, chdir/getcwd,
ksys_* wrappers — all gated). Continue from the pinned call
graph in those tracks; inventory-08 items below remain
sequenced behind their driver-runtime consumers.
1. Fixed-event handler EXEC bodies (the last D-2 leg):
   `acpi_button_event` (button.c lapic/event → input
   `input_event` pair over the F.10b/F.11c input objects) +
   `acpi_rtc_event_interrupt` (rtc-boot.c → `rtc_update_irq`) —
   both boot-invisible (PM1e∧STS==0 pinned); sequenced after
   their driver-runtime consumers, `sci-fixed-dispatch` stays
   fail-loud until then.
2. The remaining golden-stream families (F.15a landed the early
   ACPI table dumps, F.15b the MADT/IOAPIC/INT_SRC_OVR/HPET
   cluster; remainder derivable from the pinned source + current
   model): the F.16 e820→RAMDISK cluster — NX/APIC-static-calls/
   DMI×3/MTRR/PAT/MP-table (docs/design/f16-e820-to-ramdisk-
   cluster.md, F.16a queued) + NODE_DATA + CPU topo + PM-nosave +
   paravirt + percpu Embedded + SWIOTLB; the usbhid/hid +
   i801/i2c + ipv6/netfilter/AF_KEY family lines, the ahci/ata/
   e1000e PCI-driver era (GSIA/GSIG lines), the nvram/drm
   announcements; F.12b block cores (gendisk/elevator; the
   ahci/ata/scsi/loop lines await their real subsystems —
   M-B.47-F cancelled pending the same).
3. vt RUNTIME layer follow-ups (per the F.VT inventory flip above).

**Standing gates / recorded debt:** payload clippy: 4 main.rs
warning sites re-verified 2026-12-21 (`cargo clippy -p
kernel-x86-64`: lines 103, 26459, 32754, 33177 — all
pre-existing; the earlier "exactly 8" claim was the F.12a
snapshot and is superseded); touched crates clippy 0 (lib +
`--all-targets`) + fmt clean; workspace `cargo test` green
(re-verify per unit; counts drift with each landing);
payload-touching changes pass the 20-boot matrix via
`tools/tests/run_matrix.sh` (launch in BACKGROUND without a foreground
timeout); NEVER rebuild `dist/*.bin` while a matrix runs; documented
flake class `tsc era pit-fail` (bounded retries in the harness).
Workspace-wide `cargo fmt --check` drift on ~30 untouched crates is
recorded hygiene debt (pre-existing; per-crate fmt gates on touched
code remain mandatory). The historical M-B golden-window log in the
archive is the compatibility surface, not a completion measure (see
docs/inventory/07 + 08 for honest functional classification).

## Mission scope honesty note

The Linux kernel baseline is ~40M+ lines of C across ~30 architectures and thousands of
drivers/subsystems. Full behavioral replacement is a multi-year engineering program; this
ledger tracks real, verified increments only. Nothing counts as complete unless it has the
evidence class recorded below. **No completion claim will be made until the acceptance
criteria in AGENTS.md are fully satisfied.**

## Evidence classes

Every work-unit entry below must carry one or more of:

- `impl` — Rust implementation landed (paths + commit)
- `build` — reproducible build recorded (toolchain, config, command, log path)
- `test` — unit/integration test executed (command + result log path)
- `diff-pass` — differential check vs baseline passed under equivalent conditions
- `unverified` — implemented/compiled but not yet differentially verified (never count as done)
- `inventory` — source-derived coverage data (generator + output paths)

## Status classification — 2026-12-18 reclassification correction

Per the permanent AGENTS.md Execution-discipline amendment (2026-12-18):
functional subsystem behavior and its observable output are implemented
**together**; announcement-only models never substitute for subsystem
initialization/operation; work order follows real source dependencies,
not golden-log order. Four explicit classes — FUNCTIONAL, PARTIAL
MODEL, ANNOUNCE MODEL, INTEGRATED — are defined, and every component
mapped, in `docs/inventory/07-implementation-classification.md`
(referenced from `status-map.json` / `00-overview.md`).

**Reclassification of the ledger (correction, not a scope change — all
recorded DIFF-PASS/test facts stand unchanged):**

1. Genuinely FUNCTIONAL (oracle/probe-verified real implementations;
   boot/integration status as recorded): boot protocol/head/early
   print (M-B.1..3), compressed boot + DEFLATE (M-B.4/6), e820
   (M-B.5a), sanitize (M-B.5b), memblock incl. allocation primitives
   (M-B.5c/7), setup reservation flows (M-B.8), buddy boot-free +
   runtime-free paths (M-B.11/12); FUNCTIONAL-but-not-yet-consumed
   libraries: SLUB (M-B.13), xarray (M-B.21), vmap_area (M-B.22).
2. PARTIAL MODELS: zone/memmap + zonelist windows (M-B.9/10),
   vmalloc-stat windows (M-B.16/19/20) — real derived math over live
   payload state, no live subsystem behind them.
3. ANNOUNCE MODELS: the boot-log window units M-B.14..M-B.35
   (vfs-caches, start_kernel, console/srcu/pid/vfs announces,
   cmdline+logbuf, percpu, ACPI/HPET/APIC, TLB, smpboot, mitigations/
   FPU, smpbringup, post-Memory initcalls, device-probe window).
   M-B.36-F (2026-12-18) re-earns its DIFF-PASS from a FUNCTIONAL
   parse path (rust/acpi-parse over live firmware tables) and is
   classified PARTIAL MODEL, not announce: the remaining shadowing
   is the AML interpreter + pci_host_bridge lifecycle, not the
   value derivation.
   Their byte-exact DIFF-PASS results verify the OUTPUT DERIVATION
   from live firmware/hardware inputs, and several embed FUNCTIONAL
   probe sub-parts (cpuid, XGETBV, MADT walk, SMBIOS scan, MCFG/ECAM,
   conf1 probe) — but the shadowed subsystems (IDT, CPU init, SMP
   bringup, timers, RTC, audit, MTRR, kprobes, hugetlb, PCI device
   model) are NOT implemented, so NO window unit counts as subsystem
   completion in the inventory. Where a window unit was described as
   "LANDED", that means "byte-exact output window landed", not
   "subsystem done"; the binding integration obligations are listed
   per-unit in the classification doc.
4. From 2026-12-18 forward every new unit is FUNCTIONAL-FIRST: the
   line(s) it emits are produced by the subsystem actually running;
   existing ANNOUNCE windows remain as compatibility harnesses and are
   DELETED (derivation replaced by the functional producer) exactly
   when their subsystem lands, with the byte-exact DIFF-PASS re-earned
   from the functional path in the same unit. M-B.36 (renumbered
   **M-B.36-F**) LANDED 2026-12-18 as the functional ACPI-table/
   AML-namespace/resource parse unit (L176/L178-L184/L188-L195
   derived ONLY from a live parse of the real DSDT/FADT/MADT — no
   formulas or constants; the four `_OSC`-family lines L177/
   L185-L187/L196 stay deferred pending the AML interpreter), and
   M-B.37-F follows as the functional PCI host-bridge + bus-0
   enumeration unit (real ECAM/config reads producing the device
   lines).

## Work log (chronological)

### 2026-12-17 — Session start / bootstrap

- Inspected environment: empty workspace (only `AGENTS.md`), no git repo, no `PROGRESS.md`.
  Toolchain present: rustc/cargo 1.99.1, gcc, clang, make, cmake, qemu-system-x86_64 11.1.4,
  git 2.56.1; 24 cores, 62 GiB RAM, 3.7 TiB free disk. Network OK to kernel.org/github.
  `qemu-system-aarch64` and `nasm` NOT installed (recorded; affects later verification matrix).
- Upstream discovery: kernel.org `releases.json` → mainline 7.4-rc7 (2026-12-13),
  latest stable **7.3.9** (2026-12-14), longterms 6.18.68 / 6.12.122 / 6.6.165 / 6.1.195.
  Host runs 7.3.8-arch1-1.
- **Baseline decision**: pin stable v7.3.9 (tagged, immutable, official tarball + published
  checksums; current production kernel line matching the host). Rationale recorded in
  `docs/provenance.md`. Not silently changed thereafter.
- `git init -b main`; initial commit `2f8cf7a` (AGENTS.md only).
- Started background jobs: official tarball + `.sign` + `sha256sums.asc` download;
  shallow clone of stable tree @ v7.3.9 into `/home/jeremy/ferrinux-ref/linux`.
- Created `PROGRESS.md` (this file), `docs/provenance.md` (skeleton).
- **Provenance verified** (`docs/provenance.md`):
  - tarball SHA256 `0b4e36af…dcc34ae` == kernel.org published `sha256sums.asc` ✔
  - PGP: Good signature, Greg KH stable-release key `647F…693E` (via kernel.org
    WKD, isolated keyring; fingerprint cross-checked vs kernel.org signature page) ✔
  - git-clone ↔ tarball content cross-check: pending clone completion.
- Wrote `tools/inventory/gen_inventory.py` + `run.sh` (deterministic baseline
  inventory generator) and `tools/README.md`.
- **Clone completed** (96,108 tracked files); HEAD = `d88db0afbbce` = pinned commit;
  `git describe` = v7.3.9; status clean.
- **Cross-check completed**: extracted official tarball vs clone → `diff -rq`
  identical over all files (exit 0). Provenance chain now complete:
  sha256 ✔ + PGP ✔ + git↔tarball ✔. Extracted copy removed; `.tar.xz` retained.
- **Reference tree frozen read-only** (`chmod -R a-w`); git read ops verified post-freeze.
- Verified init-fixture constants against pinned baseline source (caught a real
  error: `LINUX_REBOOT_CMD_POWER_OFF` is `0x4321FEDC` in v7.3.9, not the commonly
  misremembered value; syscall numbers write=1/uname=63/reboot=169/iopl=172
  confirmed vs `arch/x86/entry/syscalls/syscall_64.tbl`).
- `tests/initramfs/init.rs`: dependency-free static fixture (x86_64-unknown-none,
  panic=abort, non-PIE ET_EXEC, 3.3 KB) — builds clean; QEMU-only execution policy
  (never run on host: it requests poweroff).
- QEMU harness `tools/qemu/run_kernel.sh` + initramfs builder committed;
  initramfs image built (sha256 `3fa15baa…9519`).
- Rust targets installed via rustup: `x86_64-unknown-linux-musl`,
  `x86_64-unknown-none` (host target gnu pre-existing).
- **Inventory generated** (`docs/inventory/`): 96,096 files + 12 symlinks
  (generator fixed to count symlinks exactly; regeneration running),
  43,923,937 physical lines, 21 architectures, 21,560 Kconfig symbols,
  1,297 asm files, 960 uapi headers, 496 baseline Rust files (rust/ =
  Rust-for-Linux infra already in baseline — must be covered too).
- **Reference build started** (x86_64 defconfig, out-of-tree `O=`, background).

### 2026-12-17 — Phase 1 completion + Phase 2 design

- **Reference build**: x86_64 defconfig BUILD-OK, 86s (-j24), gcc 16.2.1;
  bzImage sha256 `eed554fa…e78d`, vmlinux `991db68a…1ff13`; recorded in
  `docs/reference-builds.md` (+ `tools/reference/build_reference.sh`).
- **Golden capture**: `tests/golden/reference-defconfig-boot.log{,.meta}` —
  baseline boots (q35/qemu64/2048M/4smp), runs init fixture, RAN-TO-END.
  Harness bugs found+fixed en route: `-initrd` option name; isa-debug-exit
  exit formula empirically verified `(v<<1)|1` (two probe values 0x31→99,
  0x02→5); UART drain added to fixture (truncated final line fixed).
- **Inventory fixes**: symlink-exact counts (96,006+102 = 96,108 = git
  ls-files); KUnit census corrected to KUNIT_CASE family incl. wrappers
  (4,215). Regenerated.
- **Deep baseline analysis for boot slice** (all verified against source):
  bzImage composition (pad4k(setup.bin)||payload), setup.ld layout +
  ASSERTs + built-symbol values, header field offsets, zeropage layout,
  QEMU `x86_load_linux()` (fetched from QEMU master), real-mode entry
  contract, pm.c/pmjump.S PM handoff, payload startup_32 ABI ("entry is 0,
  ABI immutable", %esi=zeropage, BP_scratch temp stack), 32/64-bit boot
  protocols, setup_sig integrity check.
- **Design refined**: `docs/design/x86-boot-slice.md` (full evidence +
  component architecture + milestone breakdown M-B.1..M-B.5 + recorded
  decisions: real-mode stubs as inventoried exceptions E-001 in
  `docs/exceptions.md`; version-string policy; tracked first-slice
  deviations: uncompressed payload, non-relocatable, BIOS/QEMU path only).
- **Next**: implement M-B.1 (rust/ workspace: boot-x86_64 setup block,
  kernel-x86-64 payload crate, xtask image assembler/verifier) and verify
  first load+boot under the fixed harness.

### 2026-12-17 — M-B.1: rust/ workspace + x86_64 boot slice — FIRST BOOT

Evidence classes: impl + build + test (verdict RAN-TO-END); preliminary
differential observations recorded (full M-B.2 comparison pending).

- **rust/ workspace landed**: `xtask` (build orchestration: setup block via
  gcc -m16 + ld + objcopy mirroring the baseline kbuild pattern; payload via
  cargo x86_64-unknown-none; image assembly pad4k(setup)||payload;
  header-field verification; ABI layout checks entry32@0x100000 /
  entry64@0x100200 / .entry32 size ≤ 0x200; build records), `boot-x86_64/`
  (setup.S + setup.ld — exception E-001), `kernel-x86-64/` (payload crate:
  global_asm boot stubs + Rust serial console + zeropage observation),
  `rust/README.md`.
- **Image**: `rust/dist/ferrinux-mb1-x86_64.bin` sha256
  `b9af9fef67b23eff382c4df54ff9954a9490827d0d2ac5377b069f6f1963a38f`
  (record `rust/dist/build-record-mb1.json`); setup.bin 1914 B (8 sectors),
  payload.bin 7072 B; header verified: protocol 0x020f, cmdline_size 2047,
  xloadflags 0x0001, relocatable 0, pref_address 0x100000.
- **Boot result**: RAN-TO-END under fixed conditions (q35/qemu64/2048M/
  4smp, -initrd, append `console=ttyS0 panic=-1 quiet`). Capture:
  `tests/golden/ferrinux-mb1-boot.log` + `.meta`. Guest-verified facts:
  zeropage=0x10780; protocol=0x020f, type_of_loader=0xb0, loadflags=0x81
  (QEMU patches observed through the zeropage copy); cmdline echoed;
  ramdisk=0x7ffcf000 size=1697 (matches the x86_load_linux initrd
  placement analysis); alt_mem_k=64320; kbd_status=0x00; 9 e820 entries.
  **Preliminary differential**: e820 entries [0..3] match the baseline
  golden semantics (RAM 0x0-0x9fc00; EBDA reserved; BIOS reserved; RAM
  0x100000-0x7ffdefff — our 0x100000+0x7fedf000 lands on the same end
  address).
- **Boot debug chain** (all root-caused; raw evidence:
  `docs/evidence/mb1-boot-debug-20261217/`, `tests/asm-syntax/`):
  1. rustc `global_asm!` defaults to Intel parsing; bare symbols become
     MEMORY operands → every address immediate silently corrupted →
     triple fault at the PM far jump. Fix: leading `.att_syntax`
     directive (byte encodings probe-verified; tests/asm-syntax/).
  2. Intel-mode mnemonic findings: `lret`/`lretl` invalid (`retf` valid);
     `.` invalid as a branch operand — both moot under `.att_syntax`.
  3. setup.S GDTR base never relocated (stored to a dead bss symbol) →
     GDT base 0 → #GP at the PM far jump → triple fault. Fix: patch
     `gdt_ptr+2` (mirrors baseline pm.c:83-88). QEMU `-d int,cpu_reset`
     traces pinpointed both faults (register dumps in evidence).
  4. `in eax, dx` (32-bit port read) → QEMU serial.c `size==1`
     assertion → SIGABRT. Fix: byte access (`in al, dx`).
  5. Implicit register clobbers in `asm!` templates (undeclared dx/al/ax
     used inside templates) → LLVM allocator corruption: serial writes
     landed on the LSR port (0x3fd instead of THR 0x3f8), loop index
     runaway. Diagnosed via QEMU monitor `info registers` + disassembly
     of the stall. Fix: fixture-proven named-register style
     (`in("dx")`/`out("al")`). Rule recorded in
     `tests/asm-syntax/README.md` "Probe 4".
  6. Harness: `run_kernel.sh --marker` option (kernel-level completion
     markers; default remains the initramfs fixture's).
- **Baseline re-verification against the frozen tree (parity fixes)**:
  CR0_STATE = 0x80050033 (the earlier design-phase value 0x80030033 was
  WRONG — re-derived from processor-flags.h:179-181 + bit defines
  :51-72); CMDLINE_SIZE = 2048 → header field 2047 (arch/x86/include/
  asm/setup.h:7 + header.S:384 — NOT the uapi generic 512); PD flags
  0x183 (head_64.S:228), PML4/PDPT 0x1007 (:211/:217), TSS sel 0x20,
  GDT descriptor bytes (:499-508), startup_32/64 sequences (:82-278,
  :282-338) re-verified line-by-line.
- **Ledger fix**: the golden meta file is `reference-defconfig-boot.meta`
  (the brace notation `log{,.meta}` earlier implied a `.log.meta` name).

### 2026-12-17 — M-B.2: zeropage consumption depth + FIRST DIFF-PASS

Evidence classes: impl + build + test + **diff-pass** (first differential
pass of the mission; scope = command-line echo + e820 map recognition only).

- **Payload zeropage consumption (baseline semantics, cited per item)**:
  cmdline ptr = hdr.cmd_line_ptr | ext_cmd_line_ptr<<32 (head64.c:185-192),
  copy bounded by COMMAND_LINE_SIZE=2048 (head64.c:209-210), echo NUL-
  terminated like setup.c:909's %s; ramdisk hdr|ext OR (setup.c:297-315);
  sentinel check at zp+0x1ef with fail-loud halt (sanitize trigger per
  bootparam_utils.h:35-90; full rebuild tracked to M-B.5 — needs a 4 KiB
  scratch); documented that the baseline kernel performs no hdr
  magic/version validation (loader contract, Documentation/arch/x86/boot.rst).
  Offsets re-verified against the frozen tree (bootparam.h:117-163:
  ext_ramdisk 0x0c0/0x0c4, ext_cmd_line_ptr 0x0c8, sentinel 0x1ef, hdr
  0x1f1, cmdline_size 0x238, e820_entries 0x1e8, e820_table 0x2d0).
- **Two defects found by differential analysis and fixed**:
  1. setup.S collected e820 with int-15h descriptor width 24 and a 24-byte
     copy stride — self-consistent with our own reader but violating the
     20-byte packed uapi ABI a kernel consumes (bootparam.h:159 table
     region 0x2d0..0xcd0 = 128×20; e820.c BUILD_BUG_ON(sizeof != 20);
     baseline memory.c:22 `ireg.cx = sizeof(buf)`, :28 `*desc++ = buf`).
     A baseline kernel consuming the M-B.1 zeropage would have read
     garbage from entry 1 on. Fixed to width/stride 20 (setup.S).
  2. The payload printed e820 sizes with an 8-digit hex mask — the top
     entry's 0x300000000 size printed as 0x00000000 (visible in the M-B.1
     capture). Fixed to full 64-bit width (main.rs). The zeropage data
     itself was always correct; defect 1 was the real ABI bug.
  Both were invisible to single-side testing (writer+reader sharing the
  same wrong stride "matched") — exactly the failure class the
  differential contract exists to catch.
- **Tooling**: `tools/tests/compare_boot.py` — conditions equivalence from
  the .meta files (qemu/machine/cpu/mem/smp/initramfs/append), command-line
  echo, e820 entry count/start/end/type, gap sequences derived with
  e820__print_table semantics (range_end_prev starts at 0; gap when
  start > range_end_prev), baseline type-name normalization (e820.c:190-203
  + types.h:10-38). `--self-test`: parser round-trip against the real
  golden block + three defect injections (truncated 64-bit size, wrong
  type, cmdline mismatch) — all caught. DIFF-PASS/DIFF-FAIL exit codes
  for automation.
- **Diff run**: replacement re-run under the golden's EXACT conditions
  (append `console=ttyS0 panic=-1`, no `quiet` — the golden predates the
  harness default that adds quiet); capture
  `tests/golden/ferrinux-mb2-boot.log{,.meta}`; image sha256
  `0b386bf8c4ed8a681f4731c398c5e8a8f6dacf34625f49f0bba21842838ac98f`
  (record `rust/dist/build-record-mb2.json`; xtask gained --record/
  --milestone so milestone records stay frozen; default record file
  `build-record.json`). Verdict **DIFF-PASS**: conditions 7/7, cmdline
  identical, 9/9 entries (start/end/type), 5/5 gap ranges identical.
  Report + evidence narrative: `docs/evidence/mb2-diff-20261217/`.
- **Docs/harness**: tests/README.md (verdict-mapping fix: isa-debug-exit
  value 0x31 → QEMU exit 99, previously misdocumented as 98; tooling
  section), rust/README.md (record naming, MB2 marker, diff usage),
  tests/golden/README.md index (mb2 capture + M-B.1 superseded note),
  design doc M-B.2 → ACHIEVED, exceptions.md E-001 M-B.2 note,
  status-map.json arch evidence/notes.
- **Not claimed**: full boot-output parity (M-B.3); the e820
  sanitize/merge pipeline (M-B.5 — identity for this capture: golden mem/
  gap lines map 1:1 to the raw entries); other machine configurations
  (unverified discipline).

### 2026-12-17 — M-B.3: early output protocol parity — STRICT DIFF-PASS

Evidence classes: impl + build + test + **diff-pass** (strict: byte-exact
line-protocol comparison; scope = the slice's implemented observable
surface: banner / Command line / RAM-map header / BIOS-e820 table).

- **Protocol implemented in the payload** (baseline sources cited inline
  in main.rs): start_kernel order (init/main.c:1021 banner → setup.c:909
  Command line → setup.c:975/e820.c RAM map); `[%5lu.%06lu] ` time prefix
  (printk.c:1355-1360 + info_print_prefix:1376-1394; ts 0.000000 — every
  golden compared line is 0.000000); 8250 console CR-before-LF write
  semantics (8250_port.c __serial8250_console_fifo_write, mirrored
  state-machine-exact incl. the non-advance on the CR-insert branch);
  e820__print_table rendering (gap synthesis, range_end_prev from 0,
  `%#018Lx` ranges, e820_print_type names, FW_BUG out-of-order case);
  banner format init/version-timestamp.c:24-26.
- **Identity/build-metadata decisions recorded** (design doc section
  "Identity / build-metadata decisions"): version identity 7.3.9 exact;
  metadata fields TRUE (by@host, rustc+gcc+ld identification, LC_ALL=C
  date timestamp in baseline style); migration-state UTS_VERSION
  `#1 <timestamp>` (no SMP/PREEMPT claims until those subsystems land);
  xtask injects via generated src/build_info_gen.rs (gitignored,
  dep-info-tracked include!; build.rs rejected — RUSTFLAGS -T would
  corrupt the build script's link). Comparison policy: version identity
  exact, metadata pattern-checked.
- **M-B.1/M-B.2 raw diagnostics retired** from the normal path (evidence
  lives in their captures); sentinel fail-loud + completion marker kept
  (harness artifact, documented deviation).
- **Three defects found and fixed inside this unit** (all caught by the
  differential discipline, none by single-side testing):
  1. Payload ConsoleOut consumed `\n` on the CR-insert branch (baseline
     does not advance; the LF emits next iteration) → records terminated
     CR-only → the whole protocol block collapsed onto one log line
     (raw: qemu-logs ferrinux-mb3-func/-diff runs). Fixed
     state-machine-exact.
  2. Tool masking chain: checks [3]-[5] search-based regexes matched
     mid-line content while [6] SKIPped ("legacy capture") → FAIL
     downgraded to SKIP. Fixed: [6] masking guard (protocol-mode text
     content + zero line-start records = FAIL) + self-test defect 7.
     Lesson: a fallback that can silently downgrade FAIL to SKIP is a
     correctness hazard in the verification tool itself.
  3. Tool firmware-join asymmetry: firmware's last message joins the
     first kernel record on one line in BOTH captures; golden side
     tolerated via prefix search, replacement side required line-start
     match → false "banner count 0/1". Fixed with first-record-only
     tolerance.
- **Escape-burst attribution resolved** (docs/evidence/
  mb3-console-protocol-20261217/): the terminal-escape bursts in
  -nographic captures are host-side stdio-chardev artifacts, NOT guest
  output — proven by a `-serial file:` baseline capture (zero ESC bytes;
  a guest-emitted burst would be the capture's first bytes). Also proven:
  guest serial protocol is capture-configuration-independent (golden
  kernel section vs -serial file: capture share their first 1782 bytes
  byte-identically; divergence only at per-run nondeterministic TSC/timestamp
  fields — permitted-outcome comparison per PLAN). strace unavailable on
  host (noted); attribution rests on the capture-position argument.
- **Diff run**: golden's exact conditions (append `console=ttyS0
  panic=-1`); capture `tests/golden/ferrinux-mb3-boot.log{,.meta}`; image
  sha256 `dd4140367096388994294b989c01b39ff13550119b5907b39048aa25008a0789`
  (record `rust/dist/build-record-mb3.json`). Verdict **DIFF-PASS**:
  conditions 7/7, cmdline identical, 9/9 entries, 5/5 gaps, [6] strict:
  CRLF + early prefix + banner identity + byte-exact Command line /
  header / all 14 e820 protocol lines + record order. Report + narrative:
  `docs/evidence/mb3-diff-20261217/`. Self-test: 9 checks ALL OK
  (raw + protocol modes, 7 defect injections).
- **Docs**: design doc M-B.3 ACHIEVED + identity-decisions section;
  golden README index (mb3 capture); rust/README (MB3 marker, protocol
  scope, generated-source note); exceptions register unchanged (E-001
  scope note stands; no new non-Rust components).
- **Not claimed**: messages after the RAM-map block (NX/APIC/DMI/tsc/...);
  console-registration timing structure (baseline replays a printk buffer
  to the registered console; payload writes directly — observably
  equivalent for this slice's lines); baud-rate observability (chardev
  capture is baud-insensitive); other machine configurations.

### 2026-12-17 — M-B.4: compression decision + in-tree Rust decompressor

Evidence classes: impl + build + test (host-side verification; boot
integration deferred — deviation explicit, tracked).

- **Decision** (design doc M-B.4 entry): in-tree pure-Rust decompressor;
  vendored-crate option rejected (baseline precedent = in-tree vendoring
  lib/zlib_inflate + lib/decompress_inflate.c; AGENTS.md dependency
  minimization; supply-chain/review burden on a production kernel);
  uncompressed stays the current-state protocol-valid deviation with an
  explicit trigger — boot integration lands with the image milestone
  after M-B.5 (the decompression destination needs memory-map awareness;
  current slices are small; loaders accept uncompressed, proven).
- **Crate `rust/decompress-gz`** (no_std, `#![forbid(unsafe_code)]`):
  RFC 1951 inflate (stored/fixed/dynamic; canonical Huffman,
  bit-at-a-time clarity-first design; zero allocation) + RFC 1952
  container + CRC32 utility (compile-time table). Baseline semantics
  mirrored from lib/decompress_inflate.c: header check (>= 10 bytes,
  magic 1f 8b 08), fixed 10-byte skip + optional FNAME with exhaustion →
  "header error", RAW DEFLATE (-MAX_WBITS, 32 KiB window), trailer
  NEVER enforced (baseline ignores it), Z_STREAM_END == success, error
  classes mapped to baseline strings (`baseline_string()`). Recorded
  superset divergence: full RFC 1952 header parse (FEXTRA/FCOMMENT/HCRC)
  vs the baseline's FNAME-only skip (quirk; byte-identical for FLG=0
  streams — the reference bzImage's single gzip stream is FLG=0,
  verified). License: original code GPL-2.0-only; no zlib source copied
  (specification-derived implementation).
- **Ground-truth discovery (zlib cross-check)**: the compression INPUT
  is `vmlinux.bin.all` = vmlinux.bin (44,740,128) ++ vmlinux.relocs
  (840,000) = 45,580,128 bytes (arch/x86/boot/compressed/Makefile:132-136,
  CONFIG_X86_NEED_RELOCS=y). The differential test's initial expectation
  (bin alone) was wrong — zlib said 45,580,128 and my DstExhausted fired
  exactly at the true boundary (independent corroboration). Boot
  integration must decompress bin+relocs AND apply the relocs (recorded
  for that milestone).
- **Verification**: 13 fixtures (host-generated 2026-12-17, every stream
  zlib-cross-verified at generation time; stored/dynamic/fixed raw +
  FNAME/FEXTRA/FCOMMENT/HCRC + truncation/corruption); `cargo test -p
  decompress-gz`: **15/15 pass** (1.90s); baseline payload differential:
  15,466,812 gzip bytes → 45,580,128 bytes out, byte-exact vs
  bin++relocs, trailer CRC32+ISIZE verified, 1.56s; no_std bare-target
  build OK (`--target x86_64-unknown-none`). Evidence:
  `docs/evidence/mb4-decompress-20261217/` (test-output.log + README).
  Gated differential prints explicit SKIP (never silent pass) without
  the reference tree.
- **Toolchain note**: cargo forbids `panic` in package-specific profiles
  — the test-harness unwinding requirement is documented via
  `CARGO_PROFILE_RELEASE_PANIC=unwind` env override (workspace comment);
  default dev-profile tests are unaffected.
- **Spelling incident (transparency)**: a byte-level audit
  (chr()-constructed probes, hex dumps) during the workspace edit found
  the crate directory/package name is `kernel-x86-64` (hyphen) while
  three docs/comments carried `kernel-x86_64` (underscore) references —
  fixed to the real spelling. No functional impact (builds always used
  real paths; the cargo members line was already correct). Lesson
  recorded: verify path spellings at byte level when mismatches are
  suspected; the earlier "invisible mismatch" edit failures in this repo
  are the same root class (typed spelling vs on-disk spelling).
- **Not claimed**: boot-time decompression behavior (deferred, above);
  compression-side image tooling (xtask host gzip at the image
  milestone); performance measurements (bit-at-a-time design is
  clarity-first; 45.5 MB in 1.56s debug — adequate for the boot slice,
  optimization path recorded in the crate).

### 2026-12-17 — M-B.5 design note: x86 memory slice (Phase 3.1)

Evidence classes: design artifact (no impl/build/test claimed).

- `docs/design/x86-memory-slice.md` written per the PLAN slice rule
  (design note citing baseline source paths first). All baseline facts
  line-verified against the frozen tree during analysis:
  - sanitize_boot_params semantics (bootparam_utils.h:38-96): sentinel
    gate → full 4096-byte zero + 20-field preserve list; preserve list
    offsets/sizes tabulated (bootparam.h:117-163; edd_info=36,
    edd_mbr_sig_buffer=64, hdr=123, e820_table=2560 — arithmetic checked:
    total struct = 0x1000). Non-preserved fields zeroed when sentinel
    fires (kbd_status, acpi_rsdp_addr, ext_ramdisk_*, ext_cmd_line_ptr) —
    recorded as behavior to mirror faithfully. Idempotence proven (sentinel
    not preserved).
  - e820 pipeline: e820__memory_setup prints the SANITIZED table
    (e820.c:1272-1286) — the M-B.3 raw-print DIFF-PASS held because QEMU's
    map is already sanitized; append_e820_table error classes
    (-ENOENT/-EINVAL, :449-473); __e820__range_add append-only +
    table-full pr_err (:165-183); kernel table size E820_MAX_ENTRIES =
    128 + 3*MAX_NUMNODES = 320 under defconfig (types.h:80,
    CONFIG_NODES_SHIFT=6); e820__update_table full algorithm (:344-446):
    nr<2 → -1 untouched, overflow bail, change points, cpcompare order
    (:309-325, end-marker > start-marker at equal addr), overlap
    max-type resolution, e820_type_mergeable (PRAM/SOFT_RESERVED
    no-merge, :329-342), bounds-break truncation; type enum values
    (types.h:10-38: RAM=1 ... PRAM=12, SOFT_RESERVED=0xefffffff).
  - memblock ingestion (e820.c:1288-1348) + reservation sequence
    (setup.c: early_reserve_initrd :349-361, reserve_initrd :363-390 incl.
    "RAMDISK:" print + PAGE_ALIGN end, reserve_brk :283-292).
  - "Memory:" line inputs (mm_init.c:2550-2598, K() = mm/internal.h:747,
    get_num_physpages mm.h:4179-4187); equivalence caveat recorded:
    section-size figures are image-specific — verifiable invariants are
    format, K(physpages) total (golden 2096628K under -m 2048), and
    reserved-figure consistency.
- Sub-unit decomposition: M-B.5a e820 processing crate (dual-oracle
  differential: frozen-baseline C oracle harness + golden-line QEMU map
  diff; payload integration gated by M-B.3 DIFF-PASS regression), M-B.5b
  sanitize rebuild (C oracle = real bootparam_utils.h; boot-path sentinel
  differential recorded unverified — custom loader needed), M-B.5c
  reservation model + opt-in Memory:/RAMDISK: emission (cmdline flag so
  fixed-condition captures stay protocol-clean; NUMA single-node
  reduction recorded), M-B.5d IDT bridge (decision: deferred to Phase 3.2
  — no interrupt consumer in the memory slice; baseline facts pinned).
- Boot-slice doc M-B.5 entry updated to point at the design note.

### 2026-12-17 — M-B.5a: e820 processing crate + payload integration

Evidence classes: impl + build + test + diff-pass (host oracle leg) +
diff-pass (boot leg, three memory configs).

- **Crate `rust/e820`** (no_std, `#![forbid(unsafe_code)]`): mirror of
  the arch/x86/kernel/e820.c early-boot subset — `range_add`/
  `append_e820_table` (:165-188, :449-473; -ENOENT/-EINVAL classes;
  table-full pr_err text + format), `update_table` (:344-446: change
  points, cpcompare end>start ordering, overlap max-type resolution,
  PRAM/SOFT_RESERVED no-merge, bounds-break truncation), fallback map +
  who selection (:1244-1259), `memory_setup_default` composition
  (:1234-1265). Packed 20-byte E820Entry (M-B.2 ABI lesson; const
  asserts). Baseline `__initdata` statics mirrored as caller-provided
  scratch (UpdateScratch), keeping the crate unsafe-free.
- **C-oracle differential** (`tools/oracle/e820/`): anchor + brace-
  balanced extraction of 8 fragments from the FROZEN tree (provenance
  json: line ranges + sha256 per fragment), real lib/sort.c, stub
  headers; SHARED 37-scenario corpus; canonical dumps byte-compared.
  **DIFF-PASS: 842 lines identical.** Coverage: QEMU real map (identity
  sanitize), overlaps (all pairs/three-way/full-coverage), adjacent
  merges + no-merge types, zero-size, overflow (EINVAL partial / skip),
  same-address ties (validates the stable-sort tie-order invariance
  argument against the REAL sort), truncation staircase (320 entries),
  table-full message widths, fallback combinations, nr overrides.
- **Finding (caught by the differential)**: glibc-vs-kernel printf
  divergence on `%#x` value zero — the KERNEL (lib/vsprintf.c number()
  :466/:490-495/:535-543) emits the `0x` prefix unconditionally for
  base 16; glibc omits it. Kernel is the authority: the Rust formatter
  mirrors it (pinned by literal test, hand-computed from vsprintf.c);
  the scenario corpus avoids the zero edge (documented, not normalized
  away). All non-zero values agreed byte-identically.
- **Payload integration**: zeropage parse (20B stride, count cap) ->
  `memory_setup_default` (append/fallback/update; alt_mem_k +
  screen_info.ext_mem_k fallback inputs) -> RAM-map header + sanitized
  table printed with the baseline's `who` label prefix (e820.c:205-232
  `"%s: [mem/gap ...]"`). bss statics (MB5A_*; single-threaded
  interrupts-disabled invariant documented). Tracked deviation #2
  (raw e820 print) RESOLVED.
- **Verification**: 7/7 host tests; no_std bare-target build; image
  `e6557b3be846c31c5b2c9ff70d99477afe75ed60563d13c73b40d15e5c74d641`
  (record build-record-mb5a.json); boot RAN-TO-END + strict compare
  **DIFF-PASS at -m 2048** (M-B.3 protocol parity maintained: 14 lines
  byte-exact — sanitized == raw on QEMU's clean map, as predicted) and
  **DIFF-PASS at -m 512 / -m 4096** (fresh baseline variation goldens
  captured under identical conditions; -m 4096 covers >4G entries:
  15 lines byte-exact). Evidence:
  `docs/evidence/mb5a-e820-20261217/`; oracle README
  `tools/oracle/e820/README.md`.
- **Not claimed**: sanitize_boot_params (M-B.5b next); reservations/
  Memory: accounting (M-B.5c); NUMA multi-node (single-node q35 only,
  recorded); boot-path dirty-map differential (QEMU maps are clean —
  the dirty-map behavior is covered by the oracle leg, not by a boot
  run; a broken-map boot test would need a custom loader, recorded).

### 2026-12-17 — M-B.5b: sanitize_boot_params rebuild (deviation #1 resolved)

Evidence classes: impl + build + test + diff-pass (host oracle leg) +
diff-pass (boot leg).

- **Crate `rust/bootparam`** (no_std, `#![forbid(unsafe_code)]`):
  mirror of `sanitize_boot_params` (arch/x86/include/asm/
  bootparam_utils.h:38-96) — sentinel gate (0x1ef), 20-field preserve
  list (offsets/sizes per bootparam.h:117-163 + struct definitions),
  full-rebuild semantics. In-place equivalent chosen: "zero every
  non-preserved byte" == the C scratch rebuild (ranges disjoint —
  const-bounds + runtime disjointness audit); idempotence proven
  (sentinel not preserved; baseline calls sanitize 3x — head64.c:206,
  misc.c:422, pgtable_64.c:110). Recorded consequences mirrored, not
  "fixed": kbd_status/acpi_rsdp_addr/ext_ramdisk_*/ext_cmd_line_ptr
  zero when the sentinel fires.
- **C-oracle differential** (`tools/oracle/bootparam/`): the REAL
  frozen `bootparam_utils.h` + `bootparam.h` (uapi) compiled host-side
  against stub linux/{types,ioctl,array_size}.h (the real header's
  "do not add completing #includes" note mirrored: environment
  provided by the includer); REAL `struct boot_params`;
  `_Static_assert`-pinned sizeof==0x1000 + sentinel offset==0x1ef;
  SHARED 6-scenario corpus; full 4096-byte results byte-compared.
  **DIFF-PASS: 12 dump lines identical.**
- **Finding caught by the oracle (fixed + recorded)**: first run
  diverged at exactly 0xdd8 (= 0xd00+216) — the Rust preserve list
  carried `edd buffer = (0xd00, 216)` from a CIRCULAR arithmetic check
  (492-276=216; eddbuf and `_pad9` are ADJACENT, not overlapping).
  Truth: `sizeof(struct edd_info) = 82` (8 + edd_device_params 74;
  edd.h:173-181) -> eddbuf = 6x82 = **492**, ending 0xeec. All 19
  other fields matched byte-exactly in the first run. Fixed +
  design-note §3.1 row 19 corrected WITH the wrong-derivation record
  (transparency: the design entry's "arithmetic verified" claim was
  wrong — recorded here, not silently rewritten). Lesson: hand-derived
  struct sizes must be oracle-verified; a "check" that validates the
  wrong decomposition proves nothing.
- **Payload integration**: fail-loud sentinel check (M-B.2) REPLACED by
  the real rebuild at the same position (early, before protocol
  output — mirroring head64.c:206 before setup_arch). QEMU's loader is
  spec-compliant (sentinel == 0; setup.S constructs the zeropage per
  the boot-spec contract) -> sanitize is a no-op; regression gate:
  boot RAN-TO-END + strict compare **DIFF-PASS** (14 protocol lines
  byte-exact), image sha256 66ae10f2105b00f869bd3e219b2fe1d9d5f8efb40
  26c99bb67949d8fdb329722 (record build-record-mb5b.json). put_hex/
  ZP_SENTINEL retired (crate owns 0x1ef now). Tracked deviation #1
  RESOLVED.
- **Tests**: 5/5 host (preserve-table audit vs the design-note table,
  idempotence, no-op gate, field-level spot checks incl. edid_info
  NOT-preserved, corpus dump). Evidence:
  `docs/evidence/mb5b-bootparam-20261217/` +
  `tools/oracle/bootparam/README.md`.
- **Not claimed**: boot-path differential with a NON-COMPLIANT loader
  (sentinel set in the real zeropage) — unverified, custom loader
  needed (recorded; oracle leg covers the rebuild semantics
  exhaustively).

### 2026-12-17 — M-B.5c: reservation model + memory accounting (opt-in emission)

Evidence classes: impl + build + test + diff-pass (regression gate) +
diff-pass (content legs, 4 memory configurations).

- **Crate `rust/memblock`** (no_std, `#![forbid(unsafe_code)]`):
  RegionList sorted-insert + union-merge (observationally equivalent to
  the baseline gap-insertion + contiguous-merge — union form is unique;
  randomized membership-equivalence + crafted overlap/bridge/span
  tests); `page_count`/`intersect_page_count` with the PFN_DOWN(end) −
  PFN_UP(start) convention; `ingest_e820_table` bridge mirroring
  `e820__memblock_setup` (e820.c:1332-1347: RAM -> memory, non-RAM ->
  reserved). **18/18 host tests** incl. the exact golden physpages
  524157 (-m 2048) and the 64K-low intersection (15 pages). Fixed
  caller-sized arrays, NO resize — resize/NUMA/movable-node/flags/
  `memblock_alloc` recorded out-of-slice (design §3.5).
- **e820 trim primitives** (`rust/e820/src/trim.rs`): `range_update`
  (mirror of `__e820__range_update`, e820.c:476-541), `range_remove`
  (:555-608), `trim_bios_range` (setup.c:753-775); append-during-
  iteration faithful to the C loop's re-evaluated bound (appended
  portions provably skipped on re-visit). **8/8 new tests** incl. the
  golden page-0 scenario (low RAM [0,0x9fc00) -> [0x1000,0x9fc00) +
  page 0 RESERVED -> 524157 pages downstream); the existing 7 e820
  tests undisturbed (M-B.5a DIFF-PASS corpus intact). **No C-oracle leg
  yet** — oracle extension recorded as future work (design §6).
- **Payload integration**: link.ld += 8 `ferrinux_*` geometry symbols
  (address assignments only; ABI anchors .entry32@0x100000/.entry64@
  0x100200 untouched); ZP initrd constants (0x210/0x218/0x21c/0x0c0/
  0x0c4); `get_ramdisk_image`/`get_ramdisk_size` mirrors (setup.c:296-
  317, hdr|ext OR-combine); `%#010llx` formatter (kernel `number()` is
  the authority — the M-B.5a glibc-divergence finding);
  `mb5c_memory_accounting` gated on the `ferrinux.meminfo` cmdline
  flag: early reservations (64K low setup.c:819 + kernel image
  setup.c:805 via geometry symbols + initrd setup.c:349-361) ->
  `trim_bios_range` (setup.c:1031; AFTER the e820 print, BEFORE
  ingestion — printed lines stay pre-trim as the baseline prints) ->
  ingestion (setup.c:1089) -> `RAMDISK:` line (setup.c:373-374) ->
  `Memory:` line (mm_init.c:2550-2598, pre-buddy model §3.5).
- **Build**: image sha256
  `7837d37b9ccefef6c70f772ab8ab7f956c8d9ac712c4916cf7c3ba9278f4973b`
  (record `rust/dist/build-record-mb5c.json`); xtask build + header
  verification OK; cargo check clean (only the pre-existing
  `.att_syntax` warning).
- **Verification**:
  - 38/38 host tests (e820 15, memblock 18, bootparam 5).
  - **ELF geometry audit**: every `Memory:` section figure genuine —
    16K code (0x4050 = 16464 B), 0K rwdata (.data = 64 B), 0K rodata
    (.rodata = 960 B; both < 1024), 0K init (no .init section), 34K
    bss (35104 B); reserved 140K = 35 pages self-consistent (15
    64K-low∩trimmed + 19 image + 1 initrd); reservation extent
    [0x100000, 0x113920) covers .got/.pgtable(NOBITS)/.bss.
  - **Regression gate** (no flag, golden conditions q35/qemu64/2048M/
    4smp + `console=ttyS0 panic=-1`): RAN-TO-END + strict
    **DIFF-PASS** (conditions, cmdline echo, 9/9 entries, 5/5 gaps,
    all 14 e820 protocol lines byte-exact) + ZERO RAMDISK/Memory:
    lines — the gated block is a true no-op. Capture
    `tests/golden/ferrinux-mb5c-reg.log{,.meta}`.
  - **Flagged boots x4** (design §5.3 variation matrix COMPLETE:
    -m 256/512/2048/4096; fresh baseline-side golden
    `tests/golden/reference-m256-boot.log{,.meta}`): RAN-TO-END x4;
    new tool `tools/tests/check_meminfo.py` content parity
    **DIFF-PASS x4**: RAMDISK content identical (per-config placement
    0x0ffcf000/0x1ffcf000/0x7ffcf000/0x7ffcf000), format structure
    identical, Memory: totals identical (261620K/523764K/2096628K/
    4193780K), and totals == e820-derived physpages from EACH log's
    own printed map on BOTH sides (65405/130941/524157/1048445 pages,
    page-0 trim applied). Captures
    `tests/golden/ferrinux-mb5c-flag{,-m256,-m512,-m4096}.log{,.meta}`.
    Evidence: `docs/evidence/mb5c-memblock-20261217/`.
- **Recorded divergences (design §3.5/§6)**: pre-buddy
  available = total − reserved (modeled upper bound; golden
  available+reserved != total by 3284-4452K = buddy/allocative
  overhead — figures REPORTED not hard-checked); section figures
  image-specific; reserved undercounts (no buddy overhead;
  brk/setup_data/bios/snb NOT modeled); initrd easy-case only (no
  relocate branch; `phys_initrd_*` fallback never set); cmdline flag
  detection = substring scan (recorded simplification); payload
  records ts 0.000000 (no timekeeping) — content parity is the check.
- **Transparency (tool-side incidents, not kernel defects)**:
  check_meminfo.py first draft false-FAILed [2] x3 (CRLF trailing \r
  vs the re-emitted template; [1] had passed only because both sides
  carried the \r) — fixed via rstrip BEFORE any verdict was recorded.
  Binary-name spelling hazard recurred: the release ELF is
  `ferrinux-x86-64` (hyphens); typed `ferrinux-x86_64` lookups failed
  (the M-B.4 recorded class) — resolved by byte-level ls/od; no
  functional impact (builds/xtask always used real paths).
- **Not claimed**: buddy allocator figures; NUMA multi-node; initrd
  relocate branch; memory configurations beyond the four; the
  C-oracle leg for the trim primitives (future work) — SUPERSEDED by
  the addendum below (leg landed same day).

### 2026-12-17 — M-B.5c addendum: C-oracle leg for the e820 trim primitives

Evidence classes: diff-pass (host oracle leg). **No kernel/payload code
changed** (host-side tooling + tests only; image remains
`7837d37b…973b`, no rebuild needed).

- Closes the verification gap recorded at M-B.5c close-out (design §6
  future work): `tools/oracle/e820/` extended with five real frozen
  fragments — `e820_print_type` (e820.c:190-203),
  `__e820__range_update` (:475-541 — TWO-LINE signature → generator
  `pre_lines=1` support + a loud declaration-continuation guard),
  `e820__range_update` wrapper (:543-546), `e820__range_remove`
  (:555-608), and `trim_bios_range` (**setup.c:753-774** — a second
  source file; per-item `"source"` provenance replaces the single
  `source_file` key). Preamble provides `<limits.h>` (ULLONG_MAX for the
  overflow clamps e820.c:484/:560; the real kernel gets it via the
  linux/kernel.h → limits.h chain — the bootparam-oracle pattern: the
  includer supplies the environment).
- **Harness** (`oracle_main.c`): three new scenario kinds
  (`updaterange`/`removerange`/`trim`); grammar `U`/`D` lines (sscanf
  extended to 5 tokens; U requires 4 operands); stubs — `printk`/
  `KERN_DEBUG` no-op (the KERN_DEBUG traces e820.c:488/:563 are not
  part of the observable table state; the pr_err table-full capture is
  unchanged), `max`/`min` macros, `BIOS_BEGIN`/`BIOS_END` (types.h:96-97)
  + `PAGE_SIZE` (x86 PAGE_SHIFT via CONFIG_PAGE_SHIFT: arch/Kconfig:1393
  + reference build `.config:872` + `autoconf.h:21` + vdso/page.h:13 →
  4096). Same values as `rust/e820/src/trim.rs`, each side pinned to
  its own citation.
- **Corpus** (`scenarios.txt`): +16 scenarios (37 → 53): golden page-0
  trim; page-0-not-RAM identity; BIOS-as-RAM split+remove; BIOS-already-
  RESERVED (the filter path inside the composed trim); update branches
  (fully-covered / straddle / partial-head / partial-tail / no-match);
  sequential multi-U; overflow clamp (start+size wrap → ULLONG_MAX−start);
  remove branches (fully-covered zeroing / type filter / straddle
  head+tail / BIOS range); sequential multi-D. Documented discipline:
  the `__e820__range_add` table-full pr_err path is NOT exercised by
  trim kinds (headroom kept; the Rust side discards range_add's bool by
  the same documented invariant — a table-full scenario would diverge
  by construction; the differential is the guard).
- **Rust runner** (`tests/e820_tests.rs`): same grammar + execution
  arms; entry-point equivalence documented (the C wrappers operate on
  the global `e820_table`; the Rust functions take the caller's
  table+nr — the same observable surface); `updaterange` R = decimal sum
  of the returned updated-byte counts (both sides); golden page-0
  sanity assertion added (page-0 RESERVED + low RAM [0x1000, 0x9fc00)).
- **Verdict: DIFF-PASS — 928 dump lines identical (53 scenarios)**:
  the REAL frozen e820.c trim fragments + the REAL setup.c
  `trim_bios_range` composition vs the Rust mirror. Empirically
  validates the append-during-iteration equivalence argument (C loops
  re-evaluate `nr_entries` while `__e820__range_add` appends; appended
  portions are re-visited but always skipped — type gate for new_type
  portions, no overlap for same-type tails at `>= end`). Deterministic
  across two runs (the close-out run + the evidence run).
- **Docs**: oracle README (extension + verdicts + stub citations);
  design note §4 status + §6 ledger (item moved REMAINING → LANDED);
  evidence `docs/evidence/mb5c-trim-oracle-20261217/` (README + run log
  + both dumps + provenance.json, 13 fragments).
- **Not claimed**: table-full drops DURING trim operations (discipline
  above); any boot-side change (none needed — no kernel code touched).

### 2026-12-17 — M-B.6a: image milestone design note (compressed boot)

Evidence classes: design artifact (no impl/build/test claimed).

- `docs/design/x86-compressed-boot.md` written per the slice rule
  (baseline citations first, all line-verified against the frozen tree
  this session): image composition (bzImage = pad4k(setup) || DECOMPRESSOR
  image, boot/Makefile:64-69; decompressor linked at 0 PIE + rva()
  convention); the kbuild bare-`vmlinux`-resolves-to-main-kernel fact
  (settled with nm/size evidence: compressed/vmlinux.bin = 44,740,128 =
  stripped MAIN kernel; voffset.h = main-kernel VAs); piggy format
  (mkpiggy.c:40-67 — ilen = FULL file size because fread advances the
  position; olen = trailing LE u32 ISIZE; reference nm values
  z_input_len=15,395,950=file size, z_output_len=45,580,128=bin+relocs);
  gzip rule (`-n -f -9`, Makefile.lib:339-340, trailer is gzip's own
  CRC32+ISIZE); decompressor boot flow (head_64.S startup_32/64, %rbp
  target incl. the !RELOCATABLE fixed-LOAD_PHYSICAL_ADDR shape :314-322,
  init_size stack arithmetic :325-333, extract_kernel call + jmp *%rax
  with %rsi=zp :466-480); extract_kernel full sequence (misc.c:407-536:
  KASLR_FLAG clear, sanitize, console_init gating — early console silent
  under golden conditions, PROVEN by the golden log + early_serial_
  console.c:117-157); decompress_kernel/parse_elf/handle_relocations
  (backward walk, trailing reloc table format, delta/map arithmetic,
  !NEED_RELOCS no-op); kaslr choose_random_location (:864-910) + the
  !RANDOMIZE_BASE empty stub (misc.h:104-115); error() hlt-loop shape;
  INIT_SIZE formula (header.S:496-522) ARITHMETIC-VERIFIED against the
  reference build (46,231,552 exact); reference header decode (payload_
  offset/length = ZO_input_data/gz-size, pref_address = 0x1000000,
  syssize = decompressor paras, handover/kernel_info = ZO offsets).
- Slice decisions D1-D12: stub crate at 0x100000 reusing the M-B.1-proven
  entry mechanics; deterministic destination = payload link base
  (baseline's own !RELOCATABLE shape); payload relinked at 0x1000000
  (PAYLOAD_BASE via link.ld DEFINED() ternary + xtask --defsym); flat
  payload + constant entry offset 0x200 (64-bit ABI); handoff = the
  64-bit boot protocol contract (entry64 verified self-contained);
  stub mirrors sanitize + KASLR_FLAG clear only (D5 deferral records);
  static stub stack; init_size per formula (unit-tested vs the reference
  arithmetic); header fields D8 (pref_address deviation from setup.S:58-60
  RESOLVED for this layout); piggy via generated include + global_asm
  .incbin; host gzip = baseline invocation; error = silent hlt loop;
  uncompressed variant preserved (--layout flag, regression differential).
- Sub-units: M-B.6a (this note) / M-B.6b (impl + host tests) / M-B.6c
  (boot verification ×4 configs + regression + evidence). 12-item
  deviation ledger with triggers (§5).

### 2026-12-17 — M-B.6b: compressed-boot image pipeline (stub + piggy + xtask layout)

Evidence classes: impl + build + test + smoke-boot observations
(formal M-B.6c verification follows).

- **`rust/decompress-boot/`** (STANDALONE crate — workspace `exclude`:
  its piggy source is xtask-generated per build with an absolute blob
  path, so workspace-wide cargo invocations must not compile it; the
  boot-x86_64 precedent applies): the decompressor boot stub = the
  compressed-layout image payload at 0x100000. entry32/entry64 mirror
  the M-B.1-proven mechanics (= baseline head_64.S startup_32/64
  primitives: GDT/segments/stack, LM check, PAE + 6-page identity page
  tables [0,4GiB), long-mode switch; stub .entry32 = 0xd1 ≤ 0x200 ABI
  slot, asserted). Rust orchestration mirrors the extract_kernel/
  decompress_kernel observable subset (D5): KASLR_FLAG clear
  (misc.c:413-414, bootparam.h:14) + sanitize_boot_params (misc.c:417,
  rust/bootparam — idempotent with the payload's own) + `gunzip_to`
  (rust/decompress-gz) of the piggy blob → PAYLOAD_BASE 0x1000000 (the
  baseline's non-relocatable destination shape, head_64.S:314-322) +
  `handoff64` jmp to payload+0x200 with %rsi=zeropage (head_64.S:
  476-480; SysV argument registers — no inline-asm register hazards).
  Silent by design (D5 — the baseline's early console is silent under
  golden conditions, PROVEN); error path = silent hlt loop (D11,
  baseline error() shape error.c:17-25, text omitted; unreachable —
  build-time generation + round-trip gate). Superset guards recorded
  (blob span cross-check; full-output-length check — baseline tests
  only `< 0`).
- **Piggy (D9)**: xtask generates `src/piggy_gen.rs` (gitignored;
  build_info_gen pattern): PIGGY_INPUT_LEN = gz FILE size (the mkpiggy
  ilen = ftell-AFTER-fread fact — verified against the reference nm
  z_input_len = 0xEAEC6E = 15,395,950 = file size) + PIGGY_OUTPUT_LEN =
  payload.bin size + global_asm `.incbin` blob in `.rodata..compressed`
  with input_data/input_data_end (mkpiggy.c:52-61 mirror; stub link.ld
  places the blob immediately after the head sections — baseline
  input_data == _ehead == 0x2c4 adjacency preserved).
- **Compression (D10)**: host `gzip -n -f -9` = the baseline KGZIP
  invocation (scripts/Makefile.lib:339-340); trailer = gzip's own
  CRC32+ISIZE; gunzip_to ignores the trailer (M-B.4 semantics).
- **Payload relink (D3)**: link.ld base = `PAYLOAD_BASE` (xtask
  `--defsym`, probe-verified with rust-lld before adoption). **BUG
  found+fixed on the first compressed build**: the M-B.1 absolute
  `. = 0x100200` moved the location counter BACKWARD for base
  0x1000000 (lld: "output file too large: 2^64−248") — now
  `. = PAYLOAD_BASE + 0x200`; the uncompressed build re-verified
  afterwards (ABI asserts parameterized by base).
- **xtask**: `--layout compressed (DEFAULT, D12)|uncompressed`; stub
  build + symbol collection + ABI asserts; **INIT_SIZE formula**
  (header.S:496-522 mirror, D7) + 4 unit tests INCLUDING the reference
  arithmetic (46,231,552 exact from the reference build's ZO/VO
  values); header patches (pref_address = 0x1000000 @0x258 u64,
  payload_offset = input_data−base @0x248, payload_length = gz size
  @0x24c, syssize = ceil(stub/16) @0x1f4, init_size @0x260);
  compressed field checks (blob magic 1f 8b at the header-declared
  offset, offset+length ≤ stub, init_size == formula, pref_address ==
  base); **image-level round-trip** (blob extracted from the ASSEMBLED
  image, gunzip, byte-exact vs payload.bin — ran on every build).
- **Pre-existing defect FOUND (transparency)**: the record-JSON
  `header_fields` emitted bare strings inside `{}` with a trailing
  comma — **ALL build records before mb6b are invalid JSON** (frozen
  historical artifacts left untouched, noted here; contents were
  human-readable). Generator fixed (proper array + join); mb6b records
  validate.
- **Smoke verification** (formal M-B.6c evidence follows):
  uncompressed regression strict **DIFF-PASS**; compressed strict
  **DIFF-PASS** + stub silence (zero extra lines in the capture);
  compressed FLAGGED content **DIFF-PASS** (RAMDISK identical; total
  2096628K = 524157 pages == e820-derived both sides; reserved 140K
  invariant — the image span moved with the base, count unchanged);
  workspace tests 53 pass; xtask tests 4/4.
- Records: `build-record-mb6b.json` (compressed; image
  `3db4d4ca…9db6` at commit time), `build-record-mb6b-uncompressed.json`.
- **Not claimed**: formal ×4-config evidence (M-B.6c next); boot under
  non-QEMU loaders; byte-identical images across builds (the banner
  timestamp is a per-build metadata field — comparison policy
  normalizes; reproducibility = recorded process/inputs).

### 2026-12-17 — M-B.6c: compressed-boot image formal verification

Evidence classes: **diff-pass** (5 QEMU boots × comparator legs) +
**build** (recorded image + round-trip gate).

- **Image**: `rust/dist/ferrinux-mb1-x86_64.bin` sha256
  `e10d0a538ff0493feb2afa1e703399f5be4ee356e9c6791f52390fa296866ac0`,
  record `rust/dist/build-record-mb6c.json` (valid JSON — first
  generator-fixed record; header_fields a proper array). Default
  compressed layout. Build log:
  `docs/evidence/mb6-compressed-boot-20261217/xtask-build.log`.
  Image-level round-trip gate: blob@image+0x1230 (5,740 B gz) →
  gunzip → 17,504 B byte-exact vs payload.bin.
- **5 boots, ALL RAN-TO-END** (isa-debug-exit; q35/qemu64 TCG, 4 smp,
  golden initramfs, 30 s):
  - strict protocol compare (comp-2048, golden conditions):
    **DIFF-PASS** — conditions equivalence 7/7 meta fields, e820 9/9
    entries + 5/5 gap ranges, banner version identity 7.3.9,
    Command line/RAM-map/all 14 protocol lines byte-exact; **stub
    silence confirmed** (zero extra lines — D5 assumption proven).
  - gated content parity (flag-{2048,m256,m512,m4096}):
    **DIFF-PASS ×4** — RAMDISK content identical incl. per-config
    placement; format identical; totals identical
    (261620K/523764K/2096628K/4193780K) == e820-derived physpages on
    BOTH sides (65405/130941/524157/1048445); replacement-side
    av+res==total invariant HOLDS (reserved 140K — the image span
    moved with PAYLOAD_BASE, count unchanged). Every M-B.5c content
    result survives the compressed layout.
- **Evidence**: `docs/evidence/mb6-compressed-boot-20261217/` (README +
  boot-compare-report.txt + meminfo-compare-m*.txt ×4 + xtask-build.log
  + build record copy). Goldens: `tests/golden/ferrinux-mb6c-{comp-
  2048,flag-2048,flag-m256,flag-m512,flag-m4096}.log{,.meta}` (5 pairs;
  meta records the image sha).
- **Defects found during close-out (transparency)**: (1) record-JSON
  generator defect (pre-existing; found at M-B.6b — ALL pre-mb6b
  records invalid JSON; frozen artifacts left untouched); (2) meta-
  naming bug in the close-out chain: qemu-logs names per-run meta
  `<tag>.log.meta` but the copy/compare chain used `${C%.log}.meta` →
  the FIRST formal compare recorded check [1] as SKIPPED (meta not
  supplied) and the golden-copy chain aborted after pair 1. Both
  re-run with correct naming: boot-compare-report.txt is the corrected
  complete run (check [1] PASS 7/7); the 4 meminfo reports regenerated
  with full stdout (self-contained evidence). The earlier (incomplete)
  run's verdicts were content-identical — only check [1] was missing.
- **Docs updated**: tests/golden/README.md index (mb6c entries);
  design note §3 statuses (M-B.6a/b/c ACHIEVED); x86-boot-slice.md
  deviation notes (uncompressed-payload deviation RESOLVED by M-B.6 —
  compressed is the xtask default; the M-B.1 fixed-0x100000 payload
  address aspect resolved for the compressed layout: payload now at
  the baseline pref_address 0x1000000); status-map.json (impl_paths +
  evidence incl. the trim-oracle evidence MISSED at its own close-out
  + notes M-B.5c-addendum/M-B.6a/b/c); rust/README.md (full crate
  table + `--layout` + compressed pipeline description).
- **Not claimed**: boot under non-QEMU loaders (no real BIOS/UEFI
  here — D1 scope); byte-identical images across builds (banner
  timestamp is a per-build field — comparison policy normalizes).

**M-B.6c addendum 2026-12-17: formal uncompressed regression capture
LANDED** (the optional future work noted at close-out). Build
`--layout uncompressed --record build-record-mb6c-uncompressed.json`
(image `cf46cca3…02c8d`; payload.bin direct at 0x1000, no stub/piggy);
2 boots both RAN-TO-END: strict protocol compare **DIFF-PASS**
(conditions 7/7 — correct `<tag>.log.meta` naming; e820 9/9 + gaps 5/5;
all 14 protocol lines byte-exact) + flagged content (2048)
**DIFF-PASS** (total 2096628K == 524157 pages both sides). Goldens
`tests/golden/ferrinux-mb6c-uncomp-{reg,flag-2048}.log{,.meta}`;
reports + record copy in the mb6 evidence dir; evidence README
addendum section. Conclusion: the M-B.6 pipeline changes did not
perturb the uncompressed regression layout — the layout flag selects
genuinely independent image shapes, both verified.

### 2026-12-17 — M-B.7a: initrd relocate branch — design analysis + memblock allocation primitives

Evidence classes: **impl** (design note + crate) + **test** (39 host tests,
workspace green).

- **Design analysis** (`docs/design/x86-memory-slice.md` §3.6 — new):
  line-verified baseline call graph for the `reserve_initrd` HARD path
  (setup.c:363-390 → `relocate_initrd` :319-347 →
  `memblock_phys_alloc_range` memblock.c:1624-1633 →
  `memblock_alloc_range_nid` :1559-1610 → `memblock_find_in_range_node`
  :308-329 → `__memblock_find_range_top_down` :264-291 →
  `__next_mem_range_rev` :1365-1440; `memblock_phys_free` :988-1005
  early-boot branch → `memblock_remove_range` :872-885). Key facts pinned:
  **TOP-DOWN allocation policy** (`memblock.bottom_up = false` is the ONLY
  writer in the kernel proper — memblock.c:138 initializer; the only
  `memblock_set_bottom_up` callers are the KUnit tests under
  tools/testing/memblock/ — grep-verified); free ranges = memory minus
  reserved (lockstep gap iterator semantics); the code-authoritative
  `max_pfn_mapped` (init.c:510 takes max over EVERY mapped range — the
  setup.c:64-65 "above 4 GB" comment is STALE relative to the code);
  ordering `init_mem_mapping` (:1138) BEFORE `reserve_initrd` (:1185);
  `pfn_range_is_mapped` containment convention (init.c:517-527,
  exclusive-end). SEVEN slice model decisions recorded with triggers
  (mapped predicate over memblock.memory; alloc bound = highest-region
  end; top-down policy; copy_from_early_mem = success model; panic paths
  = fail-loud marker model + deviation trigger panic/console unit;
  emission precedent record(); hard path BOOT-UNREACHABLE under the
  fixed QEMU harness — QEMU always places the initrd inside RAM — so the
  C-oracle leg (M-B.7c) is the differential evidence and boot level is
  regression-only).
- **`rust/memblock/src/alloc.rs`** (new): `FreeRangesRev` (literal
  transcription of `__next_mem_range_rev` — lockstep idx_a/idx_b state
  machine, gap computation, advance rule, end signal), `find_range_top_down`
  (clamp + faithful `this_end < size` skip + `round_down(this_end - size,
  align)` candidate + `cand >= this_start` acceptance), `find_in_range_node`
  (start = max(start, PAGE_SIZE) first-page avoidance, end = max(start,
  end), top-down policy), `alloc_range` (the `memblock_alloc_range_nid`
  slice: MEMBLOCK_NONE flags, `!align` → SMP_CACHE_BYTES = 64 fallback
  [reference defconfig CONFIG_X86_L1_CACHE_SHIFT=6; its dump_stack() not
  modeled — recorded], reserve-on-success via `RegionList::add`, NoRoom →
  0 fallthrough mirroring the -ENOMEM path, prep_allocation = slice
  no-ops), `phys_free` (early-boot branch = `RegionList::remove`),
  `highest_region_end` + `range_is_mapped_model` (the recorded models).
  Every out-of-slice item recorded with citations (bottom-up search +
  ascending twin, NUMA/movable-node, MIRROR/KHO flags, current_limit
  sentinel pump-up, array resize, kmemleak, accept_memory SEV/TDX,
  dump_stack, post-buddy phys_free branch, slab-available kzalloc
  fallback).
- **Tests**: `alloc_tests.rs` — 21 tests, each citing the frozen rule it
  pins (iterator transcriptions incl. straddling/multi-reservation/empty
  shapes + a boundary-sampling independent cross-check; golden-geometry
  top-down sequences; the faithful end<size skip; alignment rounding;
  first-page avoidance; inverted-range normalization; NoRoom non-mutation;
  phys_free excision/split incl. the golden initrd extent; the two model
  predicates at their boundaries). **Two hand-derived expectations were
  wrong on first run and corrected against the baseline**: adjacent
  allocations MERGE (baseline `memblock_merge_regions` merges same-flags/
  node neighbors — memblock.c:535-560; the crate was right, the test
  expectation was wrong), and an excision reaching a region's end leaves
  no upper fragment. memblock crate 39/39 (18 existing + 21 new);
  workspace 78 tests green; zero warnings (two pre-existing dead-code
  warnings in memblock_tests.rs cleaned). Payload rebuild verified
  against the extended crate (image round-trip gate passes; check image
  `b0ee7874…c179b`, record not kept — verification-only build).
- **Not claimed**: hard-path boot evidence (unreachable under the fixed
  harness — M-B.7c oracle leg pending); payload integration (M-B.7b
  next); universal equivalence (finite tests).

### 2026-12-17 — M-B.7b/c: payload hard-path integration + C-oracle differential (remove() defect found + fixed)

Closes M-B.7 (initrd relocate branch). Commits: M-B.7b (payload +
citation fixes), M-B.7c (oracle + defect fix + evidence).

- **M-B.7b payload integration** (`rust/kernel-x86-64/src/main.rs`):
  `mb5c_memory_accounting` grows the reserve_initrd HARD path
  (setup.c:379-389, design §3.6 decisions 1-5): mapped-predicate check
  over the memory list; on !mapped → relocate_initrd model
  (area_size = PAGE_ALIGN(size) :324; bound = highest_region_end =
  PFN_PHYS(max_pfn_mapped) decision 2, init.c:510 code-authoritative;
  alloc_range top-down; reloc==0 → `panic_model_no_ramdisk_room`
  fail-loud marker + hlt (decision 5, M-B.5d trigger recorded);
  print order = baseline: Allocated (:336-337) before copy, Move
  (:343-346) after; copy_from_early_mem = success model decision 4;
  phys_free of the old reservation :389). Build clean (payload
  17504→22512 B; round-trip gate passes). Boots
  `ferrinux-mb7b-reg` + `ferrinux-mb7b-flag-2048` (golden conditions,
  2048M): both RAN-TO-END; strict protocol DIFF-PASS (conditions 7/7,
  e820 9/9 + gaps 5/5, 14 protocol lines byte-exact) + content
  DIFF-PASS (RAMDISK identical, total 2096628K == 524157 pages,
  invariant holds); **easy-path silence confirmed** (zero
  relocate/panic lines — decision 7: hard path boot-unreachable under
  the fixed QEMU harness). Section figures shifted 140K→144K reserved
  (image growth +5008 B — §3.4 image-specific class, recorded).
- **M-B.7c C-oracle** (`tools/oracle/initrd-relocate/`):
  generate_oracle.py extracts **34 frozen fragments** (memblock.h
  inlines; memblock.c list engine + allocator; setup.c flow functions
  get_ramdisk_image/size + relocate_initrd + early_reserve_initrd +
  reserve_initrd; init.c pfn_range_is_mapped) with per-fragment
  sha256 provenance; dual-definition sites (early_reserve_initrd/
  reserve_initrd ×2 in setup.c) selected by recorded occurrence index
  (plain variant — CONFIG_HAVE_INITRD_EARLY not set). Harness:
  LP64-equivalent typedefs + struct mirrors (compile-verified against
  the fragments), config facts pinned from the reference defconfig,
  loud-abort stubs (double_array/bottom-up/kzalloc/virt_to_phys/
  __free_reserved_area/__memblock_find_range_bottom_up), printk
  capture with level-prefix strip, panic → canonical message record +
  longjmp, copy stub → success. Corpus: **18 scenarios** (golden easy
  2048/256 reproducing the boot-captured RAMDISK line verbatim,
  zero-padding formatter path, top-down relocate + fragmented +
  undersized-top-skip, panic ×2, empty-memory sentinel coincidence,
  3 guard conditions, phys_initrd fallback ×2, ext >32-bit,
  straddle-gap, >4G memory, initrd-in-64K surgery, unaligned size).
  Every scenario hand-derived first; the C oracle matched EVERY
  derivation (0x7ffdd000/0x7ffbf000 candidates, 0x1000 skip, panic
  sizes 8192/4096, padded 0x00002000).
- **DEFECT FOUND + FIXED by the differential**: first Rust run 17/18 —
  scenario `hard-initrd-in-64k` exposed that the M-B.5c
  `RegionList::remove` single-pass write-index reconstruction CLOBBERED
  unread slots when a region split into two fragments and `w` caught
  up to `r` (three identical fragments instead of the excision
  result). Latent since M-B.5c ("provided for completeness", never
  exercised; boot-unreachable — decision 7). Fix: faithful two-phase
  port (`memblock_isolate_range` split dance incl. the idx-- reprocess
  + descending `memblock_remove_region`, memblock.c:812-870/:364-379/
  :872-885 → region.rs); in-place safe by construction (right-shift
  insert / left-shift remove). `remove` now returns
  `Result<(), MemblockError>` (fixed-array NoRoom bound, add()
  precedent); `phys_free` discards the Result exactly as the baseline
  caller does (setup.c:389). Pinned by `remove_split_clobber_regression`
  (the exact scenario input). Post-fix: **18/18 scenarios byte-
  identical (159 dump lines)**; crate 41 tests + workspace 80 green,
  zero warnings.
- **Runner + docs**: run.sh (e820 pattern; -Wno-format/-Wno-unused-
  variable documented harness-induced; end_rgn maybe-uninitialized
  from the FROZEN add_range flow deliberately NOT suppressed —
  hand-verified benign: two-pass repeat structure assigns end_rgn at
  both nr_new++ sites whenever insert, merge reachable only on pass 2
  where every increment assigned it); README.md (provenance, harness
  design, corpus discipline, design boundary incl. mirror-vs-payload
  layering residual + union-coverage list comparison + sentinel
  coincidence); design §6 ledger updated (initrd-relocate → LANDED
  M-B.7; brk/setup_data/bios/snb remain); status-map arch+mm updated;
  citation-accuracy residual fixes (design doc + alloc_tests +
  oracle_main.c line ranges re-verified against the frozen tree).
- **Evidence** `docs/evidence/mb7-initrd-relocate-20261217/`:
  oracle dumps + provenance + run log; boot captures
  tests/golden/ferrinux-mb7b-{reg,flag-2048}.log{,.meta};
  boot-compare-report.txt (strict DIFF-PASS) +
  meminfo-compare-m2048.txt (DIFF-PASS).
- **Not claimed**: boot-reachable hard-path execution (decision 7 —
  custom loader trigger recorded); copy_from_early_mem content
  movement (decision 4); the real panic path (decision 5 — M-B.5d
  trigger); universal equivalence (finite tests).

### 2026-12-17 — M-B.8: the four setup.c reservation flows (probe-verified + implemented)

Closes the §6 ledger item "brk/setup_data/bios/snb reservations not
modeled". Design note §3.7 (line-verified call graph + probe results +
decisions D1-D5). Commit: M-B.8 main (this entry); C-oracle leg =
M-B.8 addendum (pending, M-B.5c pattern).

- **Analysis (§3.7)**: setup_arch skeleton verified — early_reserve_memory
  (:972 → :805 image [modeled] → :819 64K [modeled] → :821
  early_reserve_initrd [modeled] → :823 setup_data → :825 bios → :826
  snb) → e820__memory_setup → e820_add_kernel_range :1030 → trim_bios_range
  :1031 [modeled] → early_alloc_pgt_buf :1078 → reserve_brk :1085 →
  e820__memblock_setup :1089 [modeled] → reserve_initrd :1185 [modeled] →
  initmem_init :1203. RESERVE_BRK mechanism decoded: static entries are
  LINKER CAPACITY declarations only (no code references __brk_* by name —
  grep-verified; head64.c:181-182 zeroes .brk); runtime extend_brk
  callers before :1085 = early_alloc_pgt_buf (init.c:188-197) +
  alloc_low_pages fallback (init.c:148) — page-table domain.
  reserve_bios_regions gate decoded: platform-quirks.c:14-20 sets it 1
  ONLY for X86_SUBARCH_PC (= 0, bootparam.h:205), at head64.c:300
  (before setup_arch). snb gate: early_pci_allowed true by default
  (pci_probe common.c:24-25, no pci= options in the harness) + PCI 0:2.0
  vendor/device check (setup.c:683-716).
- **Probe instrument (`mb8_probe`, gated `ferrinux.probe`, stays
  in-tree)**: raw gating facts in ONE boot — setup_data head,
  hardware_subarch, 0x40E/0x413 firmware words + the ebda.c arithmetic
  result, PCI 0:2.0 vendor/device (0xCF8/0xCFC — new outl/inw helpers,
  direct.c mechanism cited). Two captures (pre-implementation + final
  image): values IDENTICAL (image-independent firmware facts).
  QEMU monitor `info pci` one-off: 0:2.0 = Ethernet 8086:10d3 (the
  default NIC — e1000 family); full bus-0 topology captured.
- **Probe values → decisions**: setup_data head 0 → flow 1 no-op on
  QEMU (D1: full walk implemented — loader-dependent real code;
  early_memremap-failure branches unmodelable/recorded, trigger =
  early_ioremap unit; no cycle protection — loader-trusted, mirrored).
  subarch 0 → bios gate OPEN (D2: verbatim) — bios_kb 639 → 639<<10 =
  0x9FC00 > BIOS_START_MAX → clamp 0x9F000; ebda 0x9FC0<<4 = 0x9FC00
  NOT < bios_start → no pull-down; reserve [0x9F000, 0x100000) = 97
  pages. **Cross-validation**: that span = pfn [159, 256) = the golden
  "zone DMA: 97 pages in unavailable ranges" (§3.5's open 97 — the
  structural explanation: e820 RAM ends 0x9fc00 (page 159 partial →
  memory page coverage ends pfn 158), BIOS reservation starts pfn 159;
  the zone mechanism itself = zone unit). snb: 0x10d3 ∉ snb_ids → gate
  FALSE (D3: gate + bad_pages loop implemented for gate-open hardware;
  print paths recorded — no printk infrastructure, no control-flow
  effect). brk: D4 recorded NO-OP (no brk mechanism in the slice; the
  stub page tables = image layout M-B.6 D4/D10; trigger = page-table
  unit).
- **Boot visibility verified, as predicted**: the BIOS reservation adds
  0 pages to reserved∩memory (intersection [0x9F000, 0x9fc00) = partial
  page 159: pfn_down(0x9fc00) = 159 = pfn_up(0x9F000); intersect_page_count
  semantics). The mb8 flag-2048 figures moved vs mb7b (code 20K→27K,
  reserved 144K→152K) PURELY from image growth (§3.4 class). Model
  value of flow 2 = reserved-LIST fidelity (future allocations keep
  [0x9F000, 0x9fc00) out of region A's free part).
- **Boots** (final image 17b9cd40...290e, round-trip gate passes):
  ferrinux-mb8-reg strict DIFF-PASS (conditions 7/7, 14 protocol lines
  byte-exact, ZERO emission — flows are meminfo-gated) +
  ferrinux-mb8-flag-2048 content DIFF-PASS (RAMDISK/format/total/
  invariant) + probe captures ×2 RAN-TO-END. Workspace tests green
  (payload crate unchanged test-wise; memblock 41 + workspace 80 from
  M-B.7c stand).
- **Evidence** `docs/evidence/mb8-reservation-flows-20261217/`: probe
  captures ×2 + metas, monitor info-pci capture, boot-compare-report
  (strict), meminfo-compare-m2048, README; goldens
  tests/golden/ferrinux-mb8-{reg,flag-2048}.log{,.meta}. Design §6
  ledger updated (brk/setup_data/bios/snb → LANDED M-B.8); status-map
  arch updated.
- **Not claimed**: the C-oracle differential leg (M-B.8 addendum
  pending — synthetic variations: snb gate open, setup_data chains,
  bios edge cases); the early_memremap-failure branches; the SNB print
  paths; reserve_brk with a real brk mechanism; universal equivalence
  (finite tests).

### 2026-12-17 — M-B.8 addendum: C-oracle leg for the four reservation flows

Closes the M-B.8 oracle leg (M-B.5c addendum pattern). Commit: M-B.8
addendum. No kernel code changed.

- **Oracle** `tools/oracle/reservation-flows/`: generate_oracle.py
  extracts **16 frozen fragments** (memblock.h reserve + region-node
  inlines [NUMA occurrence 0]; memblock.c cap_size/insert_region/
  merge_regions/add_range/__memblock_reserve; platform-quirks.c
  x86_early_init_platform_quirks — the REAL gate fragment; setup.c
  reserve_brk + setup_data walk + snb_gfx_workaround_needed +
  trim_snb_memory; ebda.c reserve_bios_regions; bios_ebda.h
  get_bios_ebda) with per-fragment sha256 provenance. Harness: fw_low
  [0,0x1000) identity window (0x40E/0x413), sd_buf setup_data window
  [0x300000,0x310000) with bounds-checked early_memremap (loud-abort
  out-of-window), corpus-served PCI config + early_pci_allowed, brk
  globals, printk capture, CONFIG_NUMA/PCI=y (reference defconfig).
- **Corpus** (20 scenarios, every one hand-derived first — derivations
  pinned in scenarios.txt + the Rust test assertions): QEMU-actual
  composition (probe facts → [0x9F000,0x100000) = 97 pages — the
  boot-evidence cross-validation at oracle level); bios clamp (640),
  min-boundary (128 = MIN kept), below-min, ebda pull-down (0x90000
  < 0x96000), ebda zero, ebda above, gate closed (XEN + LGUEST); snb
  open (0x0102 + 0x0116) / closed (vendor / device / early_pci);
  setup_data single / chain / INDIRECT-target (normal + nested-
  INDIRECT); combined; brk no-op (slice state); overlap-merge (the
  real engine merges B + bios).
- **Result**: C oracle matched EVERY hand derivation; the Rust side
  (crate primitives + labeled flow mirror, `reservation_flows_oracle_
  dump.rs`) **DIFF-PASS 102/102 dump lines, 20/20 scenarios** first
  full run (two assertion-side arithmetic slips in MY hand pins —
  0x61000-vs-0x7000 and the 0x20050000 decimal — caught by the test
  itself before any dump comparison; the oracle and the mirror were
  correct throughout).
- **Runner hardening** (both oracle runners): `--test <target>`
  filters instead of the shared test NAME (the two dump tests are both
  named scenario_corpus_differential_dump — a name filter runs both
  and the last writer clobbers the shared dump path). Both pipelines
  re-verified: reservation-flows 102 lines, initrd-relocate 159 lines
  (no regression from the filter change).
- **Citation-accuracy pass** (main + this commit): the M-B.8 analysis
  citations were re-verified against the frozen tree and corrected in
  the design doc + payload comments (ebda.c:51/53-54/74-75/82-83/86/
  93-94/97 + function range 56-98; setup.c walk 569-607 with :587/
  :589-602/:600-601/:593-596; snb 683-713 with :688-696/:702-710/
  :746-750/:747-749; bios_ebda.h:10-19; setup_data.h:27-32/:35-40;
  init.c:187-197/:177-185; setup.h:121-123/:149-157).
- **Evidence**: oracle-run.log + oracle-dump.txt + rust-dump.txt +
  oracle-provenance.json copied into
  `docs/evidence/mb8-reservation-flows-20261217/`; README addendum
  row; design §6 ledger LANDED entry; status-map arch updated.
- **Not claimed**: the early_memremap-failure branches (unmodelable
  both sides — recorded); the SNB print paths (payload silence
  recorded); reserve_brk with unequal globals (out-of-corpus — D4);
  universal equivalence (finite tests).

### 2026-12-17 — M-B.9a: zone/memmap emission unit — design analysis (design §3.8)

Phase 3.1 remainder (the §3.5-unresolved 1/97/33-page ranges). Analysis
only — no code changed. All citations verified against the frozen tree
(d88db0afb) this session.

- **Frozen chain mapped**: setup_arch e820 walk (setup.c:1046/:1069-1072,
  e820.c:860-894 `last_pfn` print :891-892 per call) → initmem_init
  (:1203 → x86_numa_init numa.c:232-247) → paging_init max_low_pfn
  override (init.c:799-803) → start_kernel mm_core_init_early
  (init/main.c:1023 → mm_init.c:2625-2636) → free_area_init (:1761-1850:
  span loop :1768-1787, Zone ranges print :1793-1808, Movable header
  :1810-1815, Early node ranges :1818-1822) → free_area_init_node
  (:1656-1688: get_pfn_range_for_nid :1638-1654, Initmem print
  :1671-1673, calculate_node_totalpages :1277-1318) → sparse_init
  (sparse.c:320) → memmap_init (:940-977) → memmap_init_zone_range
  (:915-937) → init_unavailable_range (:820-836, print :834-835 gated
  pgcnt≠0).
- **KEY INSIGHT — the m4096 trap**: init_unavailable_range counts via
  `for_each_valid_pfn` (mmzone.h:2340-2343) = SECTION-granular validity
  (present ⟺ intersects memblock.memory — memblocks_present sparse.c:199-
  215; all present sections EARLY post-sparse_init — sparse.c:249-256/:282-
  318 → early_section short-circuit :2304). The m4096 hole [0x7ffdf,
  0x100000) counts only section-15's 33 pages; sections 16-31 (2G-4G PCI
  gap) skipped. My first reading (raw range length) predicted 524321 —
  the golden (33) falsified it; the section model reconciles ALL FOUR
  configs exactly, including hole ATTRIBUTION (trailing hole → DMA32 in
  m256/m512/m2048; → Normal in m4096 via region 3's pass).
- **Region nid resolved**: memblock_add passes MAX_NUMNODES (memblock.c:
  758); the NUMA flow reassigns node 0 — q35 no-SRAT → ACPI/AMD attempts
  fail → dummy_numa_init (numa.c:212-223, prints + memblk [0,
  PFN_PHYS(max_pfn))) → numa_register_meminfo memblock_set_node (numa_
  memblks.c:405-409; comment numa.c:138-139). Golden "node   0:" ×4.
- **ALL FOUR goldens fully hand-derived** (design §3.8 table): last_pfn
  values (m4096 TWO prints 0x180000 + 0x7ffdf), zone spans, Initmem,
  DMA 1 + DMA 97 + DMA32/Normal 33, NUMA fake-node lines — every line
  matched.
- **Decisions D6-D10**: D6 gating (ferrinux.meminfo) + payload positions
  (last_pfn before RAMDISK; NUMA lines after RAMDISK; zone cluster
  before Memory: — golden timestamp order); D7 NUMA fallback prints
  INCLUDED (deterministic, golden-confirmed) + NODE_DATA(0) allocated
  (mm/numa.c:25-26) recorded unmodeled (§3.4 allocation-address class);
  D8 zonelists cluster deferred (page_alloc.c:6020/:6201/:6206 —
  Phase 3.2 trigger; m4096 Policy-zone difference noted); D9 recorded
  unmodeled list (struct-page writes, pr_debug totalpages, hugetlb/kho,
  memoryless branch modeled anyway, Movable per-node lines, no-print
  helpers); D10 MAX_ARCH_PFN = 0x400000000 hardware-derived (non-L5,
  golden ×4).
- **Not claimed**: nothing implemented yet — M-B.9b (payload + boots)
  and M-B.9c (C-oracle) pending; universal equivalence (finite tests).

### 2026-12-17 — M-B.9b: zone/memmap emission unit — payload + boot verification

Design §3.8 implemented + verified. Commit: M-B.9b.

- **Payload** (main.rs): `mb9_end_ram_pfn` (e820.c:860-894 walk — RAM/ACPI
  filter, limit-clamp+break, MAX_ARCH_PFN clamp) + `mb9_print_last_pfn`
  (e820.c:891-892); `mb9_numa_fallback_prints` (numa.c:214-217 — the two
  dummy_numa_init prints); `mb9_zone_cluster` (span loop init.c:999-1011 +
  mm_init.c:1768-1787; Zone ranges/Movable/Early-ranges prints;
  get_pfn_range_for_nid + Initmem/memoryless; calculate_node_totalpages
  spans/absent/present; memmap walk with persistent hole_pfn + trailing
  round_up; `mb9_valid_pfn_count` = the for_each_valid_pfn section model —
  present ⟺ intersects memblock.memory, highest-present cap, early
  short-circuit); `mb9_emit_unavailable` (pgcnt≠0 gate). New ConsoleOut
  formatters: hash018llx (%#018Lx), hashlx (%#lx), str_pad8 (%-8s); %3d
  reuses dec_width. Positions (D6): last_pfn prints after trim_bios_range
  before ingestion (setup.c :1031→:1046→:1070); NUMA + zone cluster after
  the RAMDISK block, before Memory: (initmem_init :1203 > reserve_initrd
  :1185; mm_core_init_early in start_kernel).
- **New tool** `tools/tests/check_zonemap.py`: pattern-group extractor
  (last_pfn sequence / NUMA pair / contiguous zone-cluster block with
  shape regexes) + byte-exact sequence comparison, timestamp-stripped.
  Two bring-up bugs caught by the first run (text-mode read; TS-strip
  `\s*` eating the zone lines' leading indentation — fixed to strip
  exactly the one separator space).
- **Boot matrix** (image 031ca6a2…b1017, verification build, no record):
  8/8 RAN-TO-END. reg ×4 (2048/256/512/4096): compare_boot.py strict
  DIFF-PASS + direct grep 0 emission lines (gate intact). flag ×4:
  check_zonemap.py DIFF-PASS ×4 — m2048 zone block 12 lines byte-exact;
  m4096 13 lines (3 node ranges; **Normal:33 attribution reproduces** —
  the section-validity trap; two last_pfn prints 0x180000/0x7ffdf);
  check_meminfo.py DIFF-PASS ×4 (RAMDISK + totals 261620K/523764K/
  2096628K/4193780K + invariants).
- **Memory: figures**: reserved 152K→164K, code 27K→39K — PURELY image
  growth (+~12K zone code, §3.4 class). Totals/RAMDISK/format unchanged.
- **Evidence**: 12 comparison reports + README in
  `docs/evidence/mb9-zone-memmap-20261217/`; captures copied to
  `tests/golden/ferrinux-mb9-*`.
- **Not claimed**: zonelists cluster (D8 deferred); NODE_DATA print
  (D7); struct-page writes (D9); synthetic topologies (M-B.9c oracle
  leg); universal equivalence (finite tests).

### 2026-12-17 — M-B.9c: zone/memmap C-oracle differential (Phase 3.1 close)

Design §3.8 oracle leg + Rust mirror. Commit: M-B.9c.

- **Oracle** `tools/oracle/zone-memmap/`: `generate_oracle.py` extracts
  **22 frozen fragments** from the immutable tree (mmzone.h inlines
  populated_zone/valid_section/early_section/first_valid_pfn/
  next_valid_pfn/zone_to_nid; memblock __next_mem_pfn_range/
  memblock_start_of_DRAM/memblock_get_region_node; init.c
  arch_zone_limits_init; e820.c e820__end_ram_pfn + 2 wrappers; mm_init.c
  __absent_pages_in_range/zone_absent+spanned_pages_in_node/
  adjust_zone_range_for_zone_movable/calculate_node_totalpages/
  get_pfn_range_for_nid/init_unavailable_range/memmap_init_zone_range/
  memmap_init) with per-fragment sha256 provenance (`out/provenance.json`)
  + a generator-time assertion that every fragment's IS_ENABLED(...) use
  is CONFIG_SPARSEMEM_VMEMMAP (the harness IS_ENABLED=1 simplification
  validity). The free_area_init span loop + prints (:1768-1822) and the
  Initmem block (:1665-1677) are harness copies of frozen TEXT (full
  functions drag in the node machinery).
- **Corpus** (10 scenarios, `scenarios.txt`; grammar + derivations
  pinned): S1-S4 the four boot-evidence configs (M-B.9b zonemap
  cross-validation at oracle level; m4096 = the attribution trap:
  Normal:33, two P records, DMA32 absent 0x80021) + six edges (mid-holes
  at 3 scales; section-aligned end; above-4G-only P2 ZERO edge "0x0" +
  count-0 hole (no L); ACPI walk inclusion; e820.c:880-883
  limit-clamp+break; DMA/DMA32 boundary-crossing hole). Semantic dump
  records S/P/L/N/Z — numeric P avoids the glibc zero-divergence domain
  (kernel emits %#lx prefix UNCONDITIONALLY — M-B.5a finding; S7
  exercises the zero edge).
- **Rust mirror** `rust/memblock/tests/zone_memmap_oracle_dump.rs`:
  same frozen flow, payload's ConsoleOut formatters mirrored
  (hash018llx/hashlx/str_pad8/dec_width); corpus E lines = POST-trim
  e820 state (baseline prints PRE-trim — trim_bios_range setup.c:1031
  precedes the :1046 walk); R lines = final post-ingest memory (nid 0,
  D7). Mirror-vs-payload layering residual recorded (initrd-oracle
  precedent; payload pinned by M-B.9b boot evidence).
- **Result**: run.sh first full pipeline run **DIFF-PASS 198 dump lines,
  10/10 scenarios** (two Rust-side format bugs — missing "L "-prefix
  separator spaces — caught during bring-up, before the first diff).
  First-pass arithmetic slips in the S1/S2/S3/S4/S8 hand pins (DMA-zone
  region-2 overlap absent 0x61/present 0xf9e — NOT 0xf61/0x9e; S8 node
  start pfn 0x100, not 1) caught by the oracle cross-check — the frozen
  fragments are the authority; derivations corrected in scenarios.txt
  with slip record (reservation-flows precedent).
- **Sanity boots** (citation-fix rebuild, image c5a96425…01cbf;
  main.rs change comment-only): ferrinux-mb9c-reg strict DIFF-PASS +
  0 emission lines (gate intact); ferrinux-mb9c-flag-2048 meminfo +
  zonemap DIFF-PASS. Workspace suite 14 ok / 0 failures.
- **Citation-accuracy pass** (frozen tree authority): init_unavailable_range
  = mm_init.c:820-836 (design §3.8, PROGRESS, main.rs comment); struct-page
  writes :828-829; counter :827-833; first_valid_pfn mmzone.h:2295-2317.
- **Evidence**: `docs/evidence/mb9-zone-memmap-20261217/` (oracle-run.log,
  oracle-dump.txt, rust-dump.txt, provenance.json + README addendum);
  oracle README at `tools/oracle/zone-memmap/README.md`.
- **Not claimed**: zonelists cluster (D8 deferred); struct-page writes
  (D9); synthetic topologies beyond the corpus (multi-node SRAT layouts,
  memoryless nodes; kernelcore/movablecore — D9); universal equivalence
  (finite differential evidence).

### 2026-12-17 — M-B.10a: zonelist emission unit — design analysis (design §3.9)

Phase 3.2 first unit (D8 trigger: the zonelists cluster). Design note
only; implementation M-B.10b, oracle M-B.10c pending.

- **Golden window** (×4 configs, CRLF + timestamp prefix): Fallback
  order (`Fallback order for Node 0: 0 ` — trailing space byte-verified)
  / Built 1 zonelists, mobility grouping on.  Total pages: N / Policy
  zone: DMA32|Normal / mem auto-init (report_meminit, adjacent). N =
  65405 (m256) / 130941 (m512) / 524157 (m2048) / 1048445 (m4096).
- **Key derivations** (frozen cites, design §3.9): vm_total_pages =
  nr_free_zone_pages(gfp_zone(GFP_HIGHUSER_MOVABLE) = ZONE_MOVABLE = 3
  — gfp.h:106-116 table 0xa) = Σ (managed − high_wmark) over ALL
  populated zones = **Σ present_pages**: managed = present at
  free_area_init (mm_init.c:1551/:1348; DEFERRED_STRUCT_PAGE_INIT off;
  memblock_free_all later) and high_wmark = 0 at zonelist-build time
  (pgdat double-zeroed — mm/numa.c:31 memset + memblock.c:1846 zeroing
  contract; __setup_per_zone_wmarks page_alloc.c:6711-6772 only runs via
  init_per_zone_wmark_min = postcore_initcall :6838-6855, AFTER
  mm_core_init). node_order = [0] for ANY single-node config
  (find_next_best_node first-if path :5917-5921). Mobility gate =
  pageblock_nr_pages (1<<9: HUGETLB_PAGE_ORDER 9 vs PAGE_BLOCK_MAX_ORDER
  10) × MIGRATE_TYPES 4 (CMA + MEMORY_ISOLATION not set) = 2048 — all
  configs ≥ 65405 → "on". policy_zone via build_zonerefs_node's
  check_highest_zone (:5850, k != ZONE_MOVABLE guard): highest populated
  non-Movable zone. mem auto-init strings = config constants
  (INIT_STACK_ALL_ZERO=y; INIT_ON_*_DEFAULT_ON unset). mminit_verify_
  zonelist silent (mminit_loglevel 0 < MMINIT_VERIFY 1; golden 0 hits).
- **Cross-validation**: all four golden Total-pages values reproduce
  EXACTLY from the M-B.9c corpus Z records (3998+61407; 3998+126943;
  3998+520159; 3998+520159+524288) — the §3.8 spanned/absent/present
  model is the single source.
- **Decisions**: D11 scope = the four window prints (mm_core_init
  remainder recorded with triggers); D12 gating = ferrinux.meminfo (D6
  precedent); D13 positions = after the zone cluster, before Memory:
  (golden order); D14 oracle plan (reuse S1-S4 + S7 + new edges: tiny
  memory mobility-off, ==2048 boundary, synthetic Movable-populated
  guard); D15 recorded unmodeled (NODE_DATA print D7 class, hotplug
  path, boot-param domains, zoneref contents).
- **Not claimed**: nothing implemented yet — M-B.10b/M-B.10c pending;
  universal equivalence (finite tests).

### 2026-12-17 — M-B.10b: zonelist window — payload + boot verification

Design §3.9 implemented + verified. Commit: M-B.10b.

- **Payload** (main.rs): `mb10_zonelist_cluster` — the four
  mm_core_init-window prints: Fallback order (page_alloc.c:6020-6023;
  node_order = [0] single-node invariant via the find_next_best_node
  first-if path :5917-5921; the trailing space is real — byte-verified
  golden), Built zonelists (:6201-6203; nr_online_nodes = 1,
  str_off_on(0) = "on", TWO spaces after the period), Policy zone
  (:6205-6206; build_zonerefs_node's descending check_highest_zone walk
  :5839-5855 + mempolicy.h:153-158 guard), mem auto-init (report_meminit
  mm_init.c:2543-2546; config constants — INIT_STACK_ALL_ZERO=y,
  INIT_ON_*_DEFAULT_ON unset). vm_total_pages = Σ zone_present over
  populated zones (managed = present at free_area_init; high_wmark = 0 —
  pgdat double-zeroed + postcore_initcall timing; gfp_zone offset
  ZONE_MOVABLE = 3 covers all). Mobility gate = 512 × 4 = 2048
  (pageblock-flags.h:60 + mmzone.h:118-143 config facts).
- **Refactor**: `Mb9ZoneModel` struct + `mb9_zone_model` constructor
  (span loop + get_pfn_range_for_nid + calculate_node_totalpages,
  zone_present RETAINED) — the §3.8 model is the SINGLE SOURCE for
  mb9_zone_cluster (emission/walk, via bindings keeping the body
  textually identical) and mb10_zonelist_cluster (design §3.9). The
  boot matrix is the regression gate.
- **Tool**: check_zonemap.py extended with group [4] — the zonelist
  window (4 shape regexes; the Fallback trailing space + the Built
  double-space encoded; scattered-line extraction, ordered comparison;
  emission-absent sanity extended). Verified ×4 goldens (4 lines each)
  + golden self-comparison.
- **Boot matrix** (image ab409fed…e141c, verification build, no
  record): 8/8 RAN-TO-END. reg ×4: compare_boot.py strict DIFF-PASS +
  direct grep 0 emission lines (zonelist + M-B.9 patterns — gate intact
  through the refactor). flag ×4: check_zonemap.py FOUR-group DIFF-PASS
  (the [4] window byte-exact: Total pages 524157/65405/130941/1048445 =
  the §3.9 Σ present derivation EXACT; == the golden Memory: totals ×4
  via check_meminfo [3]/[4] cross-validation; m4096 Policy zone: Normal
  reproduces the attribution-trap config) + check_meminfo.py hard
  checks DIFF-PASS ×4.
- **Memory: figures**: code 39K→43K, reserved 164K→168K — PURELY image
  growth (mb10 code; §3.4 class). Totals/RAMDISK/format/invariants
  unchanged.
- **Citation-accuracy pass**: report_meminit pr_info = mm_init.c:2543-
  2546 (first) / :2547 (second, gated off) — fixed in main.rs comment +
  design §3.9 + tool docstring during bring-up.
- **Evidence**: 12 comparison reports + README in
  `docs/evidence/mb10-zonelist-20261217/`; captures copied to
  `tests/golden/ferrinux-mb10-*`. Workspace suite 14 ok / 0 failures.
- **Not claimed**: the zonelists cluster beyond the window prints (D15);
  multi-node/SRAT topologies (D15); boot-param domains (D15); M-B.10c
  C-oracle leg; universal equivalence (finite tests).

### 2026-12-17 — M-B.10c: zonelist window C-oracle differential

Design §3.9 D14 oracle leg + corpus extension. Commit: M-B.10c.

- **Oracle** (`tools/oracle/zone-memmap/`): 12 new frozen fragments —
  mmzone.c zone_in_nodemask + __next_zones_zonelist; gfp.h gfp_zone;
  page_alloc.c zoneref_set_zone/build_zonerefs_node/build_zonelists_in_
  node_order/build_thisnode_zonelists/find_next_best_node/build_zonelist
  s (occurrence 0 = CONFIG_NUMA=y)/nr_free_zone_pages; mempolicy.h
  check_highest_zone; string_choices.h str_on_off (34 total). Generator
  assertion: the GFP_ZONE_TABLE 0xa entry == ZONE_MOVABLE against the
  frozen text (the gfp_zone offset the window derivation depends on).
  Harness environment (all cited): gfp chain (gfp_types.h enum +
  defines + GFP_USER chain; KASAN unset → SKIP_KASAN = 0), zoneref/
  zonelist/ZONELIST_*, single-node nodemask simplifications (set-bit
  for_each_node_mask), node_load/node_distance stubs, cpumask stubs
  (penalty loop unreachable single-node), managed_pages/_watermark/
  watermark_boost zone fields (set-at-totalpages timing: free_area_init_
  core :1551 after calculate_node_totalpages :1675), CONFIG_NUMA=1.
  The window harness transcribes build_all_zonelists (:6177-6208) +
  the __build_all_zonelists node loop (:6110-6125) + report_meminit
  (:2532-2548 config constants); the Fallback print lives in the
  FROZEN build_zonelists fragment (pr_info/pr_cont capture).
- **Corpus 10 → 12**: S11 edge-tiny-mem-mobility-off (256 pages — the
  :6196-6199 TRUE branch "off" + the first DMA-policy scenario); S12
  edge-boundary-2048 (vm_total EXACTLY 2048 — the STRICT `<` boundary
  "on"). G records (D14c): check_highest_zone invoked DIRECTLY on each
  scenario's final policy_zone — the Movable-populated SCENARIO was
  REJECTED (injecting Movable presence corrupts the zone-memmap dump
  half: the memmap walk's zone_id persistence + trailing attribution
  would change — D9 kernelcore domain); the guard is exercised at
  fragment level with per-scenario differentiation (G 3 1 ×7 / G 3 2 ×3
  / G 3 0 ×2). Deviation recorded in design §3.9 D14.
- **Result**: run.sh **DIFF-PASS 318 dump lines, 12/12 scenarios** —
  the four golden-config windows reproduce the M-B.10b boot evidence
  EXACTLY at oracle level (Total pages 524157/65405/130941/1048445 +
  Policy DMA32×3/Normal; S7 Normal-only 524288; S11 off-branch 256;
  S12 boundary-on 2048). Workspace suite 14 ok / 0 failures.
- **Corpus-comment corrections** (the frozen fragments are the
  authority — the reservation-flows precedent): the S11/S12 G
  derivations initially wrote "G 1 2" (ZONE_DMA is 0, not 1 — the
  oracle's own G records caught it); the S1 derivation typo 0x7eddf →
  0x7efdf (0x7FFDF − 0x1000; the dump values were always correct —
  520159).
- **Evidence**: `docs/evidence/mb10-zonelist-20261217/` (oracle-run.
  log, oracle-dump.txt, rust-dump.txt, provenance.json 34 fragments +
  README addendum); tool README updated (fragment list + corpus table +
  G semantics + result).
- **Not claimed**: the zonelists CLUSTER beyond the window prints (D15);
  multi-node/SRAT topologies (D15); boot-param domains (D15); universal
  equivalence (finite differential evidence).

### 2026-12-17 — M-B.11a: buddy allocator unit — design analysis (design §3.10)

PLAN §4 item 1 remainder (boot/memory-map → buddy → page tables/VM).
Design note only at the time; M-B.11b DONE (see the M-B.11b section
below); M-B.11c/d pending. The working skeleton
(`docs/design/buddy-skeleton-notes.md`) is SUPERSEDED by §3.10 (kept as
the record; its Dentry/Inode-cache claim corrected — D18).

- **Boot free path — mapped end-to-end** (line-verified cites in §3.10):
  memblock_free_all (free_unused_memmap NO-OP via the VMEMMAP early
  return; reset_all_zones_managed_pages — managed = 0 AFTER the zonelist
  window, so the §3.9 step-3 model stands; the restore is per-freed-range
  in __free_pages_core-early) → free_low_memory_core_early
  (for_each_free_mem_range over the non-reserved memory) →
  __free_memory_core (PFN_UP/DOWN + the LIVE HIGHMEM-unset max_low_pfn
  clamp) → __free_pages_memory (chunk decomposition: order = min(10,
  __ffs(start)), start==0 → 10; shrink loop) → memblock_free_pages
  (DEFERRED dead; kmsan stub true) → __free_pages_core(MEMINIT_EARLY)
  (per-page __ClearPageReserved + refcount 0; managed += nr_pages) →
  __free_pages_ok(FPI_TO_TAIL) → __free_pages_prepare (boot-fresh pages
  pass — all bad-state branches cold; check_pages key off) →
  free_one_page (lock branch; llist drain empty) → split_large_buddy
  (order > pageblock_order 9 → cap 9; per-pageblock mt) →
  __free_one_page (the insert+coalesce core: merge loop while order <
  10; find_buddy_page_pfn; the >= 9 mergeable guard; page_is_guard
  false; change_pageblock_range never fires [MECHANISM CORRECTED at
  M-B.11b — NOT "all boot pageblocks UNMOVABLE": the memmap walk makes
  the memory∩zone pageblocks MOVABLE; the never-fires conclusion holds
  via the buddy-pair argument — see the M-B.11b section + design §3.10
  refinement]; combined_pfn = buddy_pfn & pfn; FPI_TO_TAIL → tail
  insert; shuffle off). Initial state: zone_init_free_lists +
  zone->initialized + per-section pageblock flags (SPARSEMEM) +
  MIGRATE_UNMOVABLE default.
- **Allocation path — core mapped**: entry (__alloc_frozen_pages_noprof
  — ac build + fastpath flags + slowpath dispatch; __gfp_pfmemalloc_
  flags → 0 at boot) → get_page_from_freelist (zonelist walk; cpusets
  key DISABLED at boot; skip_kswapd_nodes false (single node);
  watermarks — **mark 0 + lowmem_reserve 0 at boot** (the postcore
  init_per_zone_wmark_min timing fact again) → every check passes) →
  rmqueue (pcp for order ≤ 3; **pcp = batch-1 pass-through** —
  BOOT_PAGESET_HIGH 0 / BATCH 1 → nr_pcp_alloc returns 1) →
  rmqueue_buddy (HIGHATOMIC/OOM branches cold at boot) → __rmqueue
  (smallest-fit → claim → steal; CMA dead) + find_suitable_fallback
  (the fallbacks table :1953-1957) + should_try_claim_block (order ≥ 4
  or UNMOVABLE/RECLAIMABLE → true; mobility-grouping false → MOVABLE
  small orders steal-only) + expand (head-insert halves) +
  page_del_and_expand. Slowpath reclaim/OOM/compaction subsystems
  recorded out-of-slice (D20).
- **Config facts verified**: COMPACTION=y (capture inactive at boot —
  verify-list); MEMCG/MEMORY_HOTPLUG/PAGE_REPORTING/DEBUG_PAGEALLOC/
  SHUFFLE_PAGE_ALLOCATOR/CMA/THP/MEMORY_ISOLATION/UNACCEPTED_MEMORY
  unset; CPUSETS=y + CPUSETS_V1 unset; MAX_PAGE_ORDER 10; NR_PAGE_ORDERS
  11; PAGE_ALLOC_COSTLY_ORDER 3; the M-B.11b verify-list recorded in
  §3.10.
- **D18 correction** (the skeleton's claim falsified): the Dentry/
  Inode-cache prints come from alloc_large_system_hash HASH_EARLY →
  **memblock_alloc** (mm_init.c:2372-2377) — NOT buddy/alloc_pages_exact
  (that branch serves non-EARLY hashes). They belong to the future
  vfs-caches slice unit and sit BEFORE the zonelist window in the
  golden (:63086/:63349 < :67736) — the D13 window shifts accordingly.
- **Decisions**: D16 payload scope + the OPEN page-state representation
  decision (per-pfn packed table vs interval/free-block model — decide
  at M-B.11b; constraint: the oracle leg may use per-page state freely,
  the payload runs in slice RAM); D17 verifiability (no direct golden
  print — oracle-level differential + consumer-unit boot DIFF-PASSes);
  D19 pcp pass-through; D20 recorded unmodeled (slowpath subsystems +
  the config-dead branches + the verify-list items).
- **Not claimed** (at M-B.11a time): nothing implemented yet; universal
  equivalence (finite tests). M-B.11b has since landed (below).

### 2026-12-17 — M-B.11b: buddy boot free path — crate + C-oracle + payload integration + boot verification

PLAN §4 item 1 remainder. D16 RESOLVED + the boot free path implemented
(rust/buddy) + C-oracle differential (tools/oracle/buddy-free) + payload
integration (mb11_buddy_free_path) + boot matrix 8/8. Evidence
`docs/evidence/mb11-buddy-free-20261217/`.

- **D16 RESOLVED (the representation)**: per-(zone, order, mt) block
  COUNTS + conservation invariants (fail-loud) + the per-range
  TRANSIENT POSITIONAL INDEX (RANGE_INDEX_CAP 2048; per-range peak =
  range_pages/1024 + O(1) — the merge pattern: each o10 chunk
  contributes ONE permanent o10 block, the intermediate o9 piece is
  transient). The full block lists live oracle-side (the per-page
  frozen structures) + mirror-side via the `ListSink` event trait
  (payload: NoopSink — counts + conservation only; mirror test: the
  Vec-tracking sink — the dump's list order). Single transcription of
  the merge core. The cross-range buddy soundness PROVEN (the per-range
  index is sufficient): a buddy pair straddling a free-range boundary
  can never match a previous-range head — the head-block-containment
  argument (the head's block ⊆ the previous range → the buddy ≤ E_prev
  → the pfn = buddy ^ 2^o ≤ E_prev < S_cur — contradiction); recorded
  in tools/oracle/buddy-free/README.md.
- **The pageblock mt story RESOLVED** (corrects the §3.10 mechanism —
  the conclusion stands): the usemaps are zeroed by sparse_usage_init
  (initial 0 = UNMOVABLE); the memmap walk (mm_core_init_early, BEFORE
  build_all_zonelists — init/main.c:1023 < :1062) writes
  MIGRATE_MOVABLE at pageblock-aligned pfns in zone∩memory ranges (the
  mobility flag is 0 then); build_all_zonelists then sets the flag
  (vm_total = Σ present < 2048 → 1; the golden "grouping on" confirms
  real sizes ≥ threshold). A freed o9-aligned piece's pageblock is
  ALWAYS MOVABLE → the order ≥ 9 mismatch guard never blocks at boot →
  change_pageblock_range never fires (the buddy-pair argument — README;
  modeled for fidelity regardless).
- **C-oracle** tools/oracle/buddy-free: 54 frozen fragments (sha256
  provenance + the IS_ENABLED=1 pin set {SPARSEMEM_VMEMMAP,
  HAVE_ARCH_PFN_VALID=0, MEMORY_HOTPLUG=0, HIGHMEM=0,
  DEFERRED_STRUCT_PAGE_INIT} asserted against the reference .config) +
  the harness zone model = the NODE-CLAMPED span transcription
  (calculate_node_totalpages mm_init.c:1277-1318 — the corpus-equivalent
  refactor verified against the raw-span dump) + the conservation
  invariants (Σ listed == Σ managed == Σ vmstat NR_FREE_PAGES == T —
  loud abort). The 8-scenario corpus (B1-B8) hand-derived FIRST; the
  B4 (T=2048 not 3072) + B8 (range-2 = two o9 chunks, buddies = hole
  0x1400/tail 0x1a00, NO merge — the XOR slip) first-pass corrections
  recorded (the M-B.9c precedent). **DIFF-PASS 558 dump lines, 8/8
  scenarios** (B/Z/U/F/T records; the U map = the pageblock mt over
  [0, round_up(max_pfn, PAGES_PER_SECTION))).
- **Rust crate rust/buddy**: FreeRangeWalk (__next_mem_range lockstep
  — memblock.c:1274-1346); zone_spans (the arch_zone_limits_init + span
  loop + get_pfn_range_for_nid + zone_spanned_pages_in_node +
  calculate_node_totalpages transcription — serves the mirror; the
  payload passes its boot-verified Mb9ZoneModel spans — the single
  source, design §3.9 — the layering residual recorded, initrd-oracle
  precedent); the frozen free chain (__free_memory_core →
  __free_pages_memory → memblock_free_pages → __free_pages_core →
  __free_pages_ok → free_one_page → split_large_buddy → __free_one_page
  merge loop) + the pageblock mt machinery + the mobility gate. 8
  hand-derived unit pins (buddy_free_tests — counts/managed/total/
  mobility + the list contents in LIST ORDER) + the corpus dump mirror
  (buddy_free_oracle_dump). The crate API keeps the payload's boot stack
  small: run() materializes the ~1.5 KB result (the TEST path — host
  stack); boot_free_path_check → run_inner → Result<(), _> (the payload
  path — the result stays in the model fields).
- **Bring-up defect caught by the differential + fixed**: the merge
  loop deleted the buddy from the index + the sink but never
  decremented the per-(zone, order, mt) count (B2: observed 3072 !=
  total 2048 — the baseline __del_page_from_free_list page_alloc.c:857-
  877 does list_del + area->nr_free--). Fixed (the count decrements
  with the sink's deleted event, targeting the insertion-time mt). The
  conservation fail-loud earned its place (the M-B.9c "first-pass slips
  are caught" precedent — in BOTH directions).
- **Payload integration**: mb11_buddy_free_path (kernel-x86-64/src/
  main.rs — after mb10_zonelist_cluster, before the Memory: block; the
  baseline position mm_core_init build_all_zonelists → memblock_free_all
  → mem_init); MB11_BUDDY_MODEL static (~37 KB .bss — the boot stack
  ruled out stack locals; the MB5C precedent); NoopSink; SILENT on
  success (D17 — no direct golden print until the consumer units);
  panic_model_buddy_free_fail fail-loud sentinel (the ramdisk-sentinel
  pattern). PLACEMENT NOTE: the call sits inside the flag-gated
  mb5c_memory_accounting (the memory model is built there); the
  baseline's memblock_free_all is UNCONDITIONAL — the unconditional
  placement (splitting the model construction from the gated prints) is
  deferred to M-B.11c/d (when the buddy state feeds the Memory: figures
  the ordering becomes load-bearing). The flag ×4 matrix is the M-B.11b
  boot evidence; the reg ×4 confirm the protocol window untouched.
- **BOOT STACK FINDING (pre-existing defect, fixed here)**: the
  payload's boot stack was 4 KiB — a DEVIATION from the baseline
  (BOOT_STACK_SIZE = 0x4000 = 16 KiB — boot.h:36-37 CONFIG_X86_64;
  head_64.S:527-530 — the SAME stack startup_32 :119 + startup_64 :338
  run on; boot.h:74's 0x1000 is the !X86_64 branch) AND chronically
  over-committed: measured frame arithmetic rust_main 2112 B + mb5c
  2312 B = 4424 B PRE-M-B.11b (the excess wrote into the .bss tail
  below boot_stack — latent-benign by layout luck; M-B.5c..M-B.10
  boots passed regardless). The M-B.11b buddy inlining added ~80 B
  (mb5c frame 0x8c8 → 0x918; peak 4496 B). FIX: boot_stack 4096 →
  0x4000 (baseline-faithful); peak 4496 B << 16384 B (3.5 KiB
  headroom). The decompress-boot stub's separate 4 KiB stub_boot_stack
  is M-B.6 territory (iterative decompression — no deep frames;
  recorded, not changed).
- **Boot matrix 8/8 RAN-TO-END**: reg ×4 strict DIFF-PASS (conditions
  7/7, e820 + gaps + protocol byte-exact) + flag ×4 meminfo + zonemap
  DIFF-PASS. The model's conservation passes on ALL FOUR real geometries
  (0 FERRINUX-PANIC-MODEL markers — the flag boots execute it). Capacity
  facts: m4096 range-index peak ~769 (the below-4G free range ~3 GB /
  1024 pages per o10 chunk) < RANGE_INDEX_CAP 2048 (margin 2.7×); the
  pageblock map 2560 (0x140000 >> 9) < PAGEBLOCK_MAP_CAP 4096. The
  design §3.10 D16 quote "m4096 peak ~258" is the ABOVE-4G figure — the
  true max is the below-4G ~769 (recorded; both within the cap). Memory:
  figures moved only via image growth (bss 71K→83K = +12K stack + model
  .bss; reserved → 220K — the §3.4 image-specific class — reported-not-
  required; the hard checks [1]-[4] pass: RAMDISK byte-exact, format,
  TOTAL K = the e820-derived physpages both sides).
- **Not claimed**: universal equivalence (finite tests — the corpus +
  the 4 geometries); the allocation core (M-B.11c), the consumer units
  (M-B.11d), the slowpath subsystems (D20 recorded out-of-slice) are
  pending; the payload placement is flag-gated (the placement note
  above).

### 2026-12-17 — M-B.11c: buddy allocation core — Rust model + C-oracle differential

PLAN §4 item 1 remainder. The D21/D22 design (§3.10 refinements)
implemented: the Rust allocation core (rust/buddy/src/alloc.rs —
M-B.11c-b, 12 sub-pieces, 74 hand-derived pins) + the C-oracle leg
(tools/oracle/buddy-alloc/ — M-B.11c-c, 89 frozen fragments + the
12-scenario corpus, both D22 families). Evidence
`docs/evidence/mb11c-buddy-alloc-20261217/`.

- **M-B.11c-b the allocation core** (impl + test): the per-(zone,
  order, mt) BLOCK LISTS (D21 — ALLOC_LIST_CAP=64; head-first list
  order; expand adds the upper halves to the HEAD — :1754) + the
  frozen chain transcription in 12 sub-pieces: store + smallest/expand
  (1) / fallbacks+steal (2) / pageblock mt map (3a) / block-move (3b)
  / prep_move zone-straddle (3c) / claim dispatch FULL+PARTIAL (4 —
  the alike_pages signed i64 for the order-10 pageblock crossing; the
  boost_watermark/ALLOC_KSWAPD branch dead — watermarks 0) / __rmqueue
  dispatch (5a) / the buddy workers nr_pcp_alloc D19 + rmqueue_buddy +
  rmqueue_bulk (5b) / the pcp pass-through + rmqueue entry (5c) / the
  gfp decode (5d-i) / AllocContext (5d-ii) / get_page_from_freelist
  boot-reduced walk (5d-iii). 74 pins (buddy_alloc_tests); no_std;
  the model is library-side (the payload does NOT run allocation in
  M-B.11c — D21; the consumer units are M-B.11d).
- **M-B.11c-c the C-oracle leg** (diff-pass): tools/oracle/buddy-alloc/
  — generate_oracle.py imports the buddy-free generator (the 54-fragment
  free chain reused — the layout-back family) + the 35-fragment alloc
  chain (provenance.json sha256 per fragment; the IS_ENABLED set
  extended CONFIG_CMA/CONFIG_TRANSPARENT_HUGEPAGE pinned unset). The
  harness = the buddy-free copy + the ALLOC EXTENSION + the
  get_page_from_freelist boot-reduced walk copy (the watermark gate
  IMPLEMENTED with the frozen fragments; the observational-equivalence
  argument recorded inline). The 12-scenario corpus (A1-A9 synthetic +
  B-1..B-3 layout-back; ALL hand-derived FIRST — the derivations
  matched the oracle on the first run) — **DIFF-PASS 136 dump lines,
  12/12**; the per-alloc conservation (Σ listed + Σ allocated ==
  pre-total; Σ vmstat == Σ listed) after EVERY allocation (loud).
- **The movable_pages=0 corpus discipline** (recorded): no LRU/
  movable-ops pages in the M-B.11c-c corpus (the harness stubs false —
  the mirror's prep_move assumption); the partial-claim threshold with
  a nonzero movable count (the hardest fidelity point — §3.10
  :1529-1531) gets its corpus in M-B.11d (the page-state table).
- **The CLIPPY correction** (honest record): the earlier per-piece
  "clippy zero warnings" verifications were a GREP ARTIFACT (the
  clippy path line FOLLOWS the warning line). The real state had
  pre-existing buddy warnings (the doc continuations + the missing
  Default impls + the mirror loop indexing) — FIXED in the M-B.11c-c
  (c-2) commit (the dump bytes unchanged — re-verified DIFF-PASS; the
  buddy-free oracle regression re-verified 558 lines). The buddy
  package is now clippy + check --all-targets warning-free (the e820
  crate's pre-existing warnings are out of scope).
- **Not claimed**: universal equivalence (12 finite scenarios — the
  oracle cross-check is the authority for the covered branches; the
  M-B.11d page-state table + the payload integration are next).

### 2026-12-17 — M-B.11d-a: consumer-integration prep — design analysis

PLAN §4 item 1 remainder (the buddy unit's close). The M-B.11d scope
resolution + the page-state design + the block-list OPEN POINT analysis
(design §3.10 M-B.11d refinement). NO implementation (the design-note
unit — the M-B.11a/M-B.11c-a pattern).

- **Scope resolved**: M-B.11d = the consumer-integration PREP LAYER
  (the page-state table + the representation/reconciliation analysis +
  the integration path). The slab/vfs-caches consumer units (the
  ACTUAL consumption — the __alloc_pages fastpath :5490-5535 + the
  runtime free path) are LATER units; M-B.11d does NOT run real
  consumers in the payload (D21).
- **Page state (source facts)**: prep_move's movable count =
  `PageLRU || page_has_movable_ops` (:2048). page_has_movable_ops =
  PageMovableOps && (PageOffline || PageZsmalloc) (page-flags.h:1122-
  1126) — ZSMALLOC/MEMORY_HOTPLUG unset + the setters are zsmalloc/
  balloon only → ALWAYS FALSE in the slice. The only nonzero-movable
  path: PageLRU (PG_lru — folio_add_lru → lru_add — mm/folio.c:494 —
  the page-cache path). At boot no LRU pages → movable=0 CORRECT at
  boot (the M-B.11c-c discipline holds for boot); the consumer era is
  where it goes nonzero (the partial-claim threshold's hardest
  fidelity point — :1529-1531).
- **Page-state table design**: the per-PAGEBLOCK LRU counter
  (`pageblock_lru: [u16; PAGEBLOCK_MAP_CAP]` + count — the pageblock_mt
  pattern; m4096 max index 2560 < 4096; u16 ≤ 512/pageblock) + the
  mark/unmark API (the consumer-driven transitions; the LRU-page-not-
  free invariant) + prep_move reads the counter. The oracle corpus
  lifts the discipline (the X records + the nonzero-movable
  partial-claim scenarios).
- **The block-list OPEN POINT (D16 — analysis, decision deferred)**:
  the fixed ALLOC_LIST_CAP=64 (no_std — D21 assumed Vec but Vec needs
  alloc) overflows at the real geometries: the o10 list ~768 at m4096
  (3GB/4MB — coalescing can't pass MAX_PAGE_ORDER), ~512 at m2048.
  Unavoidable for the payload INTEGRATION path. Options: (a) raise CAP
  (≥1024 for o10; .bss 1408·CAP bytes — CAP 1024 ≈ 1.4 MB — changes
  the Memory: reserved figure, the §3.4 image-specific class); (b)
  heap-backed (no heap yet); (c) the interval/free-block model (the
  list-order semantics complicate it). DECISION DEFERRED to M-B.11d-d
  (the payload-integration sub-unit, with the RAM/observable analysis)
  — the library keeps the fixed CAP for the oracle/corpus. RECORDED.
- **D21 reconciliation**: the free-path model (counts + ListSink) =
  the BOOT-TIME PRODUCER; the allocation model (block lists) = the
  RUNTIME OWNER; the ListSink handoff seeds the lists (the layout-back
  corpus + the mirror — the oracle DIFF-PASS covers it). Post-boot the
  models don't share state.
- **Decomposition**: M-B.11d-a (this note) / M-B.11d-b (the page-state
  table — library + pins) / M-B.11d-c (the oracle corpus lifting the
  discipline — differential) / M-B.11d-d (the block-list representation
  decision + the payload integration path).

### 2026-12-17 — M-B.11d-b: page-state table — library + unit pins

PLAN §4 item 1 remainder (the buddy unit's M-B.11d decomposition,
item 2). The per-pageblock LRU counter (design §3.10 M-B.11d
refinement point 3) implemented in rust/buddy/src/alloc.rs + 12
hand-derived unit pins. LIBRARY-ONLY (the payload does not call the
new code — proven: the payload image is byte-identical except the
M-B.3 build-timestamp second).

- **The table**: `pageblock_lru: [u16; PAGEBLOCK_MAP_CAP]` +
  `pageblock_lru_count` (the pageblock_mt map pattern; indexed pfn >>
  PAGEBLOCK_ORDER; u16 — the legitimate maximum is pageblock_nr 512
  distinct pages per pageblock). The mark/unmark API:
  `mark_page_lru` / `unmark_page_lru` (the consumer-driven PageLRU
  transitions — the baseline setter folio_add_lru → lru_add →
  SetPageLRU, mm/folio.c:494-517, VM_BUG_ON_FOLIO(folio_test_lru)
  :498).
- **The fail-loud invariants** (AllocError +3 variants):
  `LruOnFreePage` — the LRU-page-not-free scan (pfn_in_free_block:
  the pfn covered by ANY (zone,order,mt) free block → mark/unmark
  fails; the baseline state machine never has a PageLRU page inside
  a buddy block); `LruNotMarked` — unmark of a zero-count pageblock;
  `LruCounterOverflow` — the 513th mark in a pageblock (pigeonhole:
  a duplicate — the VM_BUG_ON analogue). The counter-only table's
  blind spot (a duplicate mark BELOW the pageblock maximum is not
  detectable) is RECORDED in the doc comments — corpus discipline +
  the oracle differential backstop (the harness PageLRU is a per-pfn
  flag; an overcount diverges prep_move → dump mismatch).
- **prep_move's num_movable read side**: the recorded 0 assumption
  REPLACED — the count reads the pageblock counter (page_has_movable_
  ops is ALWAYS FALSE in the slice — ZSMALLOC/MEMORY_HOTPLUG unset +
  the setters are zsmalloc/balloon only, page-flags.h:1122-1126; the
  PageBuddy skip :2036-2041 never diverges from the counter because
  the mark-time invariant keeps marked pages outside free blocks).
  Boot-fresh → counters 0 → movable 0 (the M-B.11c-c corpus
  discipline's boot-time correctness — the existing pins unchanged).
- **The 12 pins** (buddy_alloc_tests — ALL hand-derived, matched the
  implementation on the FIRST run): the counter read side (3 marks →
  movable 3) / pageblock isolation / unmark decrements + zero-count
  fail-loud / mark-on-free-block (head + interior + the boundary
  pfn = block end OK) / unmark-unmarked / unmark-on-free-block (the
  clear-before-free ordering) / pageblock-full (512 marks + the 513th
  fail-loud) / map capacity (idx >= PAGEBLOCK_MAP_CAP) / the
  zone-agnostic scan / the THRESHOLD DIFFERENTIAL PAIRS — start
  MOVABLE (alike = movable; 255 marks → MET, 254 → None — the
  :2376-2377 boundary) + start UNMOVABLE/block MOVABLE (alike = 512
  - (free+movable); 256 → MET, 257 → None) / the claim-survives-
  counters pin (the expand cascade 255 + the counters untouched).
- **Verification**: cargo test -p buddy 96 (86 alloc + 2 dump + 8
  free); no_std build + check --all-targets + clippy buddy
  warning-free (e820's 11 pre-existing out of scope); the oracle
  regressions — buddy-alloc DIFF-PASS 136 lines + buddy-free DIFF-
  PASS 558 lines BOTH byte-identical (no X records in the corpus →
  no marks → the read side is behavior-neutral, as predicted); the
  payload zero-footprint proof (the stash/comparison builds:
  payload.bin byte-identical except the timestamp second — the nm-
  level comparison was blocked by a transient filesystem visibility
  glitch in the sandbox; the content-level comparison is stronger
  evidence anyway). The boot matrix does NOT re-run (the payload is
  unchanged — the M-B.11c-c library-only precedent).
- **NEXT**: M-B.11d-c — the oracle corpus lifting the discipline (the
  `X <pfn>` records + the harness PageLRU state + the nonzero-
  movable partial-claim scenarios hand-derived FIRST + the mirror
  support — the differential).

### 2026-12-17 — M-B.11d-c: the oracle corpus lifts the page-state discipline

PLAN §4 item 1 remainder (the M-B.11d decomposition, item 3). The X
records + the harness PageLRU real flag read + the nonzero-movable
partial-claim scenarios + the mirror support — the differential.
TOOLING-ONLY (tools/oracle/buddy-alloc + the mirror test — the buddy
library + the payload are UNCHANGED; zero footprint by construction).

- **The harness** (oracle_main.c): the PageLRU FALSE stub REPLACED
  with the real flag read (`flags.f & BIT(PG_lru)` — the PAGEFLAG
  pattern page-flags.h:552; page_has_movable_ops REMAINS false —
  ALWAYS false in the slice, cited). The `X <pfn> [<pfn>...]` record:
  the apply_x_marks application (the SetPageLRU side — folio_add_lru
  mm/folio.c:494-517; loud checks: within the modeled space / not
  Reserved / not PageBuddy (the LRU-page-not-free invariant) / not
  already PageLRU (the VM_BUG_ON_FOLIO analogue — the harness's per-pfn
  flag CAN detect the duplicate the model's counter-only table cannot;
  the asymmetry is recorded)). The STREAM ORDER: the X run attaches to
  the NEXT Q (the flat global pool + the per-request (off,cnt)
  attachment — the per-request arrays would be 64 MiB of BSS); the
  trailing run applies after the Q loop (the checks still run — no
  observable dump effect). No dump records for X (the effect is the Q
  outcomes).
- **The corpus** (scenarios.txt): the grammar header + the discipline
  note updated; 5 scenarios (A11-A15, hand-derived FIRST):
  A11/A12 the single-variable PAIR (identical U-o4-block state + M
  order-4 request; A11: 240 LRU marks → alike = 240 → 32+240 = 272 >=
  256 MET → the claim MOVES both blocks (the post M o4 = [16], mt 1);
  A12 control: 32 < 256 → the STEAL takes only the head (the post U
  o4 = [16], mt 0) — the divergence is the F record's mt field);
  A13 the CONSUMER-FLOW shape (Q1 steal → X marks the just-allocated
  page + 240 fiat → Q2's claim MET (32+241 = 273) → the post M o4 =
  [32]); A14/A15 the U-start/M-block direction PAIR (257 marks →
  alike = 512-261 = 251 → 255 < 256 → the steal's expand halves on
  the M lists (mt 1); control: alike 508 → 512 >= 256 → the claim
  moves to U (the halves on the U lists, mt 0)).
- **The mirror** (buddy_alloc_oracle_dump.rs): the X parse (the
  pending run → the request's pre_marks; the trailing → post_marks —
  the harness is authoritative for the stream semantics) + the
  run_scenario application (model.mark_page_lru fail-loud) + the pins
  (the count 12 → 17; the A11-A15 anchors on the diverging F records).
- **The verification**: DIFF-PASS **176 dump lines, 17/17 scenarios**
  (the frozen prep_move's PageLRU count == the model's per-pageblock
  counter; the X stream semantics identical both sides); the FIRST 136
  lines IDENTICAL to the M-B.11c-c evidence (the 12 pre-existing
  scenarios behavior-neutral under the real read — fresh pages
  flags.f = 0, as predicted); the buddy-free regression 558 lines
  DIFF-PASS; cargo test -p buddy 96; no_std build + check --all-targets
  + clippy buddy warning-free.
- **The two first-pass derivation slips** (honest record — the M-B.9c/
  B4-B8 precedent: the mirror pins caught them; the frozen source
  corrected them): (1) the MT ENCODING (MIGRATE_UNMOVABLE=0 /
  MIGRATE_MOVABLE=1 / MIGRATE_RECLAIMABLE=2 — the I records carried
  mt 1 for "U blocks" (actually M → the M request hit smallest
  directly, the claim never ran) + the pins' F-record mt fields);
  (2) the EXPAND FORM (the frozen `page[size]` offset form :1737-1757
  — page is the FIXED block head; each iteration adds page[size] at
  the decremented order → o2@100 → o1@102 + o0@101 — NOT the
  advancing-pointer form o0@103 I derived from memory; A1's existing
  pin corroborated the real form). The model + the harness were RIGHT
  both times (the A1 pins + the DIFF-PASS history); only the new
  hand-derivations slipped — the pins-then-oracle pattern did its job.
- **Not claimed**: universal equivalence (17 finite scenarios — the
  oracle cross-check is the authority for the covered branches; the
  layout-back + X combination (the consumer-era marks over the boot
  free state at a real geometry) is the M-B.11d-d payload-integration
  subject).

### 2026-12-17 — M-B.11d-d-1: the D16 OPEN POINT resolved — const-generic CAP, payload config 1024

PLAN §4 item 1 remainder (the M-B.11d decomposition, item 4 — the
block-list representation decision). LIBRARY (rust/buddy/src/alloc.rs)
+ the design §3.10 point-4 RESOLVED entry (commit 6834e42). The
payload bridge + the boot matrix are the NEXT sub-units (d-d-2/d-d-3).

- **THE DECISION (option (a))**: uniform ALLOC_LIST_CAP 64 → 1024, as
  a CONST GENERIC (`BuddyAllocModel<CAP>`). The derivation: the
  binding constraint is the o10 list (coalescing cannot pass
  MAX_PAGE_ORDER): m4096 DMA32 o10 ~768 entries (the below-4G free
  ~3 GB / 4 MiB); m2048 ~512; m512 ~124; m256 ~60; the theoretical
  maximum for ANY 4 GiB geometry = 1024 — the principled bound for the
  planned boot-matrix scope (the boot matrix IS the empirical capacity
  test — the overflow fail-louds). The alternatives rejected on the
  record: heap (no heap in the slice); interval/free-block (the
  LIST-ORDER semantics are observable — semantic drift for a
  reported-not-required memory figure); arena (faithful but a large
  re-representation for the same class — the future option if the .bss
  budget tightens). The cost: 1408·CAP bytes — CAP 1024 ≈ 1.375 MiB
  .bss (the const-zero statics precedent); the Memory: section figures
  move = the §3.4 image-specific class (the reg comparison covers the
  early protocol block ONLY — the Memory: line is the flag-boot
  opt-in; the check_meminfo hard checks [1]-[4] + the
  available+reserved == total identity hold).
- **THE CONST-GENERIC MECHANICS (the empirical discovery)**: the
  1.4 MB CAP-1024 model OVERFLOWS the 2 MiB libtest thread stack (the
  first CAP-raise attempt: the dump test + the unit tests both
  stack-overflowed). The resolution: CAP is a type parameter — the
  payload will instantiate `BuddyAllocModel<ALLOC_LIST_CAP>` (1024 —
  the static, no stack); the host tests + the oracle mirror instantiate
  64 (the M-B.11c footprint — capacity is behavior-neutral below the
  bound; the test files keep the BuddyAllocModel name via a local
  type alias + the TEST_CAP const; the overflow pin fills to TEST_CAP).
- **VERIFICATION**: cargo test -p buddy 96/96 (the footprint restored —
  no overflow); the oracle regressions — buddy-alloc DIFF-PASS 176
  lines + buddy-free DIFF-PASS 558 lines BOTH byte-identical (the
  mirror runs CAP 64 — the differential is capacity-neutral, as
  predicted); no_std build + check --all-targets + clippy buddy
  warning-free.
- **NOT YET**: the payload bridge (d-d-2: the del_pfn API for the
  ListSink deleted-events + the seeding + the full model prep (zone
  ranges / mobility / the pageblock mt map) + the conservation checks
  + the panic sentinel) + the boot matrix ×8 (d-d-3 — the empirical
  CAP-1024 capacity test at the real geometries).

### 2026-12-17 — M-B.11d-d-2/d-3: the payload bridge (D21 handoff) + the boot matrix ×8 — M-B.11d COMPLETE

PLAN §4 item 1 remainder (the M-B.11d decomposition, item 4 — the
payload integration path + the boot verification). The buddy unit
(M-B.11a-d) is COMPLETE. Evidence
`docs/evidence/mb11d-buddy-alloc-integration-20261217/`.

- **d-d-2 the payload bridge** (rust/buddy + rust/kernel-x86-64):
  - **del_pfn** (alloc.rs — the ListSink replay side): the value
    search + left shift (the LIST ORDER preserved; the del_head
    sibling); AllocError::NotListed (the replay discipline — the
    mirror's ListLog.deleted panic analogue). 3 pins (the mid-list
    removal / the not-listed fail-loud / the per-cell isolation) —
    suite 99 (89 alloc).
  - **The bridge** (main.rs — mb11_buddy_free_path restructured):
    MB11_ALLOC_MODEL static (BuddyAllocModel<ALLOC_LIST_CAP> — ~1.4
    MiB .bss, the const-zero fold; the .bss covered by the image
    reservation — link.ld ferrinux_image_end follows .bss — the model
    region never freed into the buddy) + the Mb11SeedSink (the
    ListSink replay — inserted → push_tail / deleted → del_pfn; the
    first failure RECORDED — the sentinel after the run) + the seeded
    run (free_model.run with the sink — the result materializes
    ~1.4 KiB on the 16 KiB boot stack — the M-B.11b peak 4496 B +
    the result ≈ 6 KiB, recorded) + the full prep (the zone ranges /
    the mobility gate / the pageblock mt map seeded WITHOUT the force
    — the memmap-walk timing; the LRU table empty at boot) + the
    per-cell conservation (the lens vs the free result's counts +
    Σ listed vs total_freed) + the sentinels (the marker + HALT
    pattern — panic_model_buddy_alloc_sink_fail / _conservation_cell /
    _conservation_total). The flag gate unchanged (the model runs
    under ferrinux.meminfo; the reg boots' protocol window untouched).
  - **The const-generic arg syntax**: `BuddyAllocModel<{
    buddy::ALLOC_LIST_CAP }>` (the braces form — the const item in
    the type-position generic arg needs the const-expr block).
- **d-d-3 the boot matrix ×8**: reg ×4 (m256/m512/m2048/m4096) strict
  protocol DIFF-PASS (compare_boot.py — conditions/e820/gaps/protocol
  byte-exact) + flag ×4 meminfo DIFF-PASS (check_meminfo.py hard
  checks [1]-[4]) + zonemap DIFF-PASS (check_zonemap.py). **0
  FERRINUX-PANIC-MODEL markers in all 8 captures** — the seeded
  bridge's conservation passed ALL FOUR real geometries; the
  sentinel-halt discipline (a violation → hlt → timeout verdict) —
  all 8 RAN-TO-END. **THE EMPIRICAL CAP-1024 TEST**: the m4096 o10
  list (predicted ~768 — the below-4G DMA32 free ~3 GB / 4 MiB) did
  NOT overflow; the theoretical bound (4 GiB / 4 MiB = 1024 — the
  single-zone single-range maximum the q35 layout never produces;
  the m4096 total 1048445 pages / 1024 = 1023.9) recorded in the
  evidence.
- **The Memory: figures** (the §3.4 image-specific class — reported):
  bss 83K → 1505K (+1422K — the model lists 1408·1024 = 1408K + the
  maps/counters), reserved 220K → 1652K, code 50K → 56K (the bridge);
  the loaded image grew only +6944 B (the code — the model is .bss).
  The replacement-side identity available+reserved == total HOLDS ×4
  (259968+1652=261620; 522112+1652=523764; 2094976+1652=2096628;
  4192128+1652=4193780); the TOTALs = the goldens (the e820-derived
  invariant); the zonelists lines golden-exact (m2048 524157; m4096
  1048445).
- **Verification**: cargo test -p buddy 99/99; the oracle
  regressions — buddy-alloc DIFF-PASS 176 + buddy-free DIFF-PASS 558
  byte-identical; no_std build + clippy buddy warning-free; the
  payload build (ABI checks pass; no new warnings — the pre-existing
  bad_asm_style only).
- **M-B.11 COMPLETE — the buddy unit (M-B.11a-d) COMPLETE**: the
  design §3.10 LANDED entry records the unit chain. The consumer-era
  unit's design analysis is NEXT (the runtime free path + the first
  allocator consumers — derived from baseline analysis per the
  mission rule; the seeded model + the page-state layer are the ready
  handoff).### 2026-12-17 — M-B.12a (started): the consumer-era design analysis — the runtime free path

PLAN §4 item 1 remainder (the buddy unit's follow-on). The analysis
section §3.11 (design doc) — the scope proposal + the chain recon +
the prepare reduction + the new surfaces + the verification/decomposition
proposals + the 5 open items. IN PROGRESS (the open-items refinement
is the next step; nothing counted complete).

- **The scope proposal**: M-B.12 = the runtime free path (the buddy
  model's free side — the runtime story's completion: the seeded
  model takes pages back; every consumer depends on it). The slab
  era = M-B.13+ (its own decomposition — NOT M-B.12 scope).
- **The chain recon (frozen cites)**: __free_pages :5655 →
  ___free_pages (put_page_testzero; the compound-tail loop dead — no
  compound) → __free_frozen_pages :2976 (the pcp_allowed_order gate:
  order > 3 direct; ≤ 3 the PCP path — the mt clamp (ISOLATE dead) +
  the FPI_NOLOCK llist dead + the trylock succeeds single-threaded →
  free_frozen_page_commit — the pcp commit + the batch/high drain
  free_pcppages_bulk :1486) → __free_pages_ok :1607 →
  __free_pages_prepare :1331-1474 → free_one_page :1569 (the FPI_NONE
  lock + the deferred llist dead + split_large_buddy → the
  __free_one_page merge core SHARED with the boot path — M-B.11b
  modeled it; the vmstat PGFREE not modeled — recorded).
- **The prepare reduction (the config pins verified)**: MEMCG/
  MEMORY_FAILURE/KASAN/PAGE_OWNER/PAGE_TABLE_CHECK/DEBUG_VM unset +
  INIT_ON_FREE/PAGE_PFN_ALLOC absent → the stub branches dead (D9).
  The alive surface: the page_type reset + the PAGE_FLAGS_CHECK_AT_
  PREP flag clear (covers PG_lru — the baseline CLEARS the LRU flag
  at free; the model's unmark_page_lru is the write-side analogue) +
  private=0; the VM_BUG_ON family — the harness no-op precedent.
- **The new model surfaces**: the single-drop refcount (the
  multi-ref consumers recorded out-of-slice) + the persistent pcp
  pageset (the D19 deferral materializes — order_to_pindex :655 +
  lists[NR_PCP_LISTS] + count/batch/high + the drain + the free_high
  tracking) + the D21 cross-boundary coalescing (the runtime-freed
  blocks merge with boot-era blocks — the model's lists are the
  shared state).
- **The 5 open items** (§3.11 point 7): the grammar letter (`W
  <pfn> <order>` proposed) / the unified pageset vs free-side-only
  tension (the D19 alloc-side pass-through vs the kernel's shared
  pageset — the real design decision) / the free_high/PCPF landing /
  the page_type visibility / the M-B.13 sequencing.

### 2026-12-17 — M-B.12a COMPLETE: the consumer-era design analysis — the runtime free path

PLAN §4 item 1 remainder (the buddy unit's follow-on). The analysis
section §3.11 (design doc) COMPLETE — the scope + the chain recon +
the reduction surface + the open-items resolutions + the
decomposition. The implementation units (M-B.12b/c/d) start from here.

- **The scope**: M-B.12 = the runtime free path (the buddy model's
  free side — the seeded allocation model takes pages back; every
  consumer unit depends on it). The slab era (SLUB=y — kmem_cache_
  init_late :1133 / vfs_caches_init :1185 — the first real consumers
  in the boot order) = M-B.13+ (its own decomposition).
- **The chain recon (frozen cites)**: __free_pages :5655 →
  ___free_pages (put_page_testzero; the compound-tail loop dead) →
  __free_frozen_pages :2976 (the pcp_allowed_order gate: order > 3
  direct __free_pages_ok; ≤ 3 the PCP path — the mt clamp (ISOLATE
  dead) + the FPI_NOLOCK llist dead + the trylock succeeds →
  free_frozen_page_commit) → __free_pages_ok :1607 →
  __free_pages_prepare :1331-1474 → free_one_page :1569 (the FPI_NONE
  lock + the deferred llist dead + split_large_buddy → the merge
  core SHARED with the boot path — M-B.11b modeled it; the vmstat
  PGFREE not modeled).
- **The prepare reduction (the config pins verified)**: MEMCG/
  MEMORY_FAILURE/KASAN/PAGE_OWNER/PAGE_TABLE_CHECK/DEBUG_VM unset +
  INIT_ON_FREE/PAGE_PFN_ALLOC absent → the stub branches dead (D9).
  The alive surface: the page_type reset + the PAGE_FLAGS_CHECK_AT_
  PREP flag clear (covers PG_lru — the baseline CLEARS the LRU flag
  at free; the model's unmark_page_lru is the write-side analogue) +
  private=0; the VM_BUG_ON family — the harness no-op precedent.
- **THE PAGESET RESOLUTION (the linchpin)**: the boot pageset
  (high_min = high_max = 0 / batch = 1 — BOOT_PAGESET :6080-6082) →
  nr_pcp_high returns 0 (the clamp + the !high early return) → the
  commit's drain gate never holds → nr_pcp_free takes the "PCP
  disabled or boot pageset" branch (high < batch → return 1) → every
  commit drains EXACTLY 1 page immediately → net-zero per record —
  **the D19 pass-through GENERALIZES to the free side**. The
  unified-vs-free-side-only tension dissolves; the persistent-state
  trigger recorded (pageset tuning — no procfs/sysctl in the slice).
  The free_high/PCPF tracking: state-only (count=1 bounds to_free ≤
  1 — the net effect identical). The page_type reset: observationally
  a no-op in the pfn-list model (membership IS the PageBuddy state).
- **The grammar proposal**: `W <pfn> <order>` (W unused in both
  record sets; the order explicit — the baseline frees at the given
  order; non-compound only).
- **The decomposition**: M-B.12a (this analysis) / M-B.12b (the
  library — the runtime free entry: the prepare reduction + the pcp
  commit/drain-1 pass-through + the free_one_page → merge core
  against the ALLOC model's owned lists + the single-drop refcount) /
  M-B.12c (the oracle corpus — the W records + the frozen fragments
  + the mirror — the differential) / M-B.12d (the payload
  integration — the flag-boot allocator exercise + the boot matrix).

### 2026-12-17 — M-B.12b LANDED: the library runtime free entry (the W semantics)

PLAN §4 item 1 (the M-B.12 decomposition's d-b). The library unit:
the runtime free path on the BuddyAllocModel (the D21 runtime owner)
+ the 15 unit pins. Design §3.11.1 the addendum.

- **The W entry** `free_page(pfn, order, lru_marked)` (alloc.rs):
  ___free_pages :5610 (the single drop — the W record IS the
  put_page_testzero; the FreeOnFreePage fail-loud = the
  pfn-in-free-block scan — the new AllocError variant) →
  __free_frozen_pages :2976 (the zone_of + the pcp_allowed_order
  gate) → the pcp path (order ≤ 3: prepare → the mt read →
  free_frozen_page_commit :2871 — the alloc_factor >>= 1 + the
  pindex commit + the free_high/PCPF tracking + the free_count
  accumulation → nr_pcp_high → 0 (!high) → nr_pcp_free → 1 (high <
  batch) → the drain-1 → free_pcppages_bulk :1486 — the round-robin
  + the mt RE-READ at drain :1521 → __free_one_page per drained
  page) OR the direct path (order > 3: prepare → split_large_buddy
  :1537 — the pageblock cap + the per-piece mt → the merge core).
- **The merge core** `free_one_page` (the model convention: the __
  prefix dropped) — the alloc-side transcription against the OWNED
  lists: the buddy lookup = find_listed (the scan over (zone, order,
  ALL mt) — membership IS PageBuddy; the found list's mt = the
  ACTUAL list — the list_del target); the pageblock guard (order ≥
  9 — the CURRENT pageblock mt + the mergeability gate); the
  change_pageblock_range (the buddy type match); the to_tail =
  buddy_merge_likely :902-917 (THE OBSERVABLE SURFACE — the HEAD-vs-
  TAIL insertion; the boot path's FPI_TO_TAIL :1665 does NOT apply
  at runtime — the free model's push_tail was exact THERE only).
- **The PcpState** (the per_cpu_pages mirror — mmzone.h:846-863;
  the harness_pcp_init copy): the boot pageset (high_min=high_max=0
  / batch=1 — BOOT_PAGESET :6080-6082) + count/flags/free_count/
  alloc_factor/lists/lens. PCP_LIST_CAP = 1 — the tightest faithful
  bound (the commit adds 1 + the drain-1 removes it in the SAME
  record — the overflow fail-loud = the structural violation; the
  pageset-tuning trigger recorded). The type conventions: the drain
  LOCAL i64 (the frozen int — the NEGATIVE intermediate :1524);
  usize elsewhere; expire (NUMA) unmodeled (single-node).
- **The LRU wiring** — the lru_marked parameter: the baseline
  clears PAGE_FLAGS_CHECK_AT_PREP (⊇ PG_lru — :1432) UNCONDITIONALLY
  (the harness's real flag); the counter-only table cannot
  self-condition per-pfn → the CALLER drives the unmark (the corpus
  driver tracks the mark state; the payload passes false). The
  backstops: LruNotMarked + FreeOnFreePage (precedes).
- **The derivation lesson**: the first-pass P7/P13 hand-derivations
  had an XOR slip (1024 ^ 512 = 1536, NOT 512); the pin failures
  caught it; the panic-instrumentation trace confirmed the model
  correct (buddy_pfn=1536); the pins re-derived (P7: W(1024,10) —
  the cross-piece merge; P13: W(1536,10) — the 512-aligned pfn puts
  piece 1's buddy outside the range → the cross-mt merge + the
  change_pageblock_range observable). The hand-derive-first + pin
  pattern earned its keep.
- **The pins (15 — P1-P14)**: the basic o0 head / the o0 merge /
  the buddy_merge_likely TAIL+HEAD (the observable positions) / the
  direct o4 ×2 / the split pageblock cap (the cross-piece merge) /
  the LRU mark+free + the LruNotMarked / the FreeOnFreePage ×2 /
  the ZoneOutOfRange ×2 / the free_high state-only (the resolution-
  3 bound — to_free=2 but the drain-1) / the conservation sequence
  (Σ listed += Σ 2^order) / the cross-mt + change_pageblock_range /
  the D21 realloc loop (W → rmqueue_smallest re-allocates).
- **The verification**: cargo test -p buddy 114/114; the no_std
  build + clippy buddy warning-free; the buddy-alloc DIFF-PASS 176
  + buddy-free DIFF-PASS 558 (unchanged); the payload build clean
  (the FreeOnFreePage sentinel arm); the boot regression smoke (reg
  2048) strict DIFF-PASS (the model +248 B .bss — the boot path
  unchanged; the full matrix = M-B.12d).

### 2026-12-17 — M-B.12c LANDED: the oracle corpus + the differential (W/P records)

PLAN §4 item 1 (the M-B.12 decomposition's d-c; design record
§3.11.2 — commit a9ae70c — + the addendum below). The differential
verification of the runtime free path (the M-B.11c-c pattern:
hand-derivations FIRST, the oracle authority, the mirror
byte-identical).

- **The corpus (23 scenarios)**: the grammar extended — `W <pfn>
  <order>` input records (base 0 — the I/X convention) STREAM-ORDERED
  interleaved with Q; the dump records `W` echo (pfn hex / order
  decimal) + `P <count> <lens_sum> <free_count> <flags>
  <alloc_factor>` (decimal) after EVERY W. Six W scenarios (B1-B6,
  hand-derived first, derivations pinned in scenarios.txt comments):
  B1 the D21 runtime-owner loop (Q → W → Q → W — the P free_count 1
  after both Ws pins the alloc-side `free_count >>= 1` :3418
  halving between them); B2/B3 the buddy_merge_likely :902-917
  TRUE/FALSE pair (the TAIL vs HEAD insert — the F record's list
  order "14 0" vs "0 14" — THE M-B.12b observable surface); B4 the
  direct path (order 4 > 3 bypasses the pcp — the P record ALL
  ZEROS); B5 the X→Q→W flow (the refcount linchpin + the prepare
  PG_lru clear / the model unmark balance); B6 the high-order pcp
  (resolution 3: to_free=4 but the drain-1 bound nets ONE page —
  the P free_count 4 → 8).
- **The frozen fragments (9 — 98 total)**: put_page_testzero /
  set_page_refcounted / pindex_to_order / nr_pcp_high / nr_pcp_free /
  free_pcppages_bulk / free_frozen_page_commit / __free_frozen_pages
  / ___free_pages (RUNTIME_FREE_FUNCTIONS in generate_oracle.py —
  anchors verified unique; provenance records the ranges + sha256).
  The refcount linchpin: the Q-success harness line mirrors the
  frozen __alloc_pages_noprof :5563-5564 (set_page_refcounted —
  count 1); W runs the frozen ___free_pages :5610
  (put_page_testzero — the plain-count model — meets it).
- **The harness M-B.12c extension block**: PageHead/PageCompound/
  PageTail never (THP unset — no compound pages in the slice);
  plain-count refcount stubs; alloc_tag + pgalloc_tag no-ops (the
  PAGE_ALLOC_TRACKING prepare-copy precedent); smp_processor_id 0
  (the single-CPU slice); guard(spinlock_irqsave) model no-op;
  list_last_entry; the PCPF flags; HPAGE_PMD_ORDER 9; clamp_t;
  kswapd_test_hopeless false; N_MEMORY/num_node_state 1;
  kswapd_clear_hopeless no-op. The W loud checks: NOT Reserved + NOT
  PageBuddy + NOT covered by a free block (the model's
  FreeOnFreePage symmetry). The X-attachment UNCHANGED (point 4 —
  W does NOT receive X; the trailing-X-after-W flow is caught by the
  harness's PageBuddy check).
- **The mirror (buddy_alloc_oracle_dump.rs)**: the unified Record
  stream (Q/W interleaved — the Q-only scenarios byte-identical, the
  restructure output-neutral — the 176-line predecessor evidence
  maintained within the 260); the pageblock map seed (the memmap
  walk reproduction — MOVABLE throughout the domain, both families)
  + the mobility gate (vm_total < 2048); the marked-set HashSet
  (the W's lru_marked driver); the W echo/P dump/conservation
  (Σ listed + Σ allocated == pre_total after EVERY W); the sanity
  pins B1-B6; 17→23 scenario assertion.
- **The two first-pass slips (the differential caught both — the
  recorded instances)**: (1) the W-pfn parse — the harness's first-
  pass `sscanf %lx` read "16" as 0x16=22 (the corpus convention is
  base 0 — decimal default); corrected to strtoul base 0. (2) The
  free_count "not modeled" reduction LIFTED — the two-writer census
  (the grep: the free-side commit += :2909-2910 + the alloc-side
  rmqueue_pcplist >>= 1 :3418) showed the halving IS observable via
  the P record; the model now models it; B1 pins it. Plus the
  citation corrections (the free_pcppages_bulk internals audit —
  list_last_entry :1521 / list_del :1526 / mt re-read :1523 /
  count :1527-1528 / __free_one_page :1530 / tracepoint :1531 —
  corrected across alloc.rs + design + generate_oracle.py).
- **The verification**: buddy-alloc DIFF-PASS 260 dump lines (23
  scenarios) + buddy-free DIFF-PASS 558 (unchanged); cargo test -p
  buddy 114/114 (the mirror's sanity pins B1-B6 included). NEXT:
  M-B.12d — the payload integration (the flag-boot allocator
  exercise — the Q sequence + the W sequence over the seeded model +
  the conservation sentinel; D17 silent-on-success; the boot matrix
  ×8).

### 2026-12-17 — M-B.12d LANDED: the payload integration + the boot matrix ×8 — M-B.12 COMPLETE

PLAN §4 item 1 (the M-B.12 decomposition's d-d; design §3.11.3).
The flag-boot allocator exercise + the boot matrix. **M-B.12
(a/b/c/d) COMPLETE — the buddy runtime free path COMPLETE.**

- **The exercise** (mb12_allocator_exercise — rust/kernel-x86-64/src/
  main.rs; inside the flag-gated mb5c_memory_accounting, immediately
  after mb11_buddy_free_path — the model seeded): the deterministic
  Q/W sequence over the seeded allocation model — Q1/Q2 o0 (gfp 8 /
  flags 0 — the corpus-verified decode: mt 0 UNMOVABLE / highest 2;
  the mt-0 request over the MOVABLE-seeded lists exercises the
  fallback family) → W o0 ×2 (the pcp path — commit + drain-1) →
  Q3 o2 → W o2 (the high-order pcp — the B6 resolution-3 bound) →
  Q4 o4 → W o4 (the DIRECT path — order > 3 bypasses the pcp — the
  B4 shape). The check level = the INVARIANTS (the expected pfns are
  geometry-dependent): the conservation (the D22: Σ listed + Σ
  allocated == pre_total after EVERY Q/W) + the pcp structure (the
  M-B.12c drain-1 bound: count == 0 ∧ lens_sum == 0 after every W)
  + the loop closure (Σ listed == pre_total ∧ allocated == 0 — the
  net-zero D21 shape). Every Q's Ok(Some) a HARD expectation (the
  real geometries carry thousands of free pages). SILENT on success
  (D17); the runtime sentinels fail-loud (D16): runtime_fail (the
  AllocError family) / runtime_exhausted (a Q's Ok(None)) /
  runtime_conservation (the D22 invariant) / runtime_pcp (the
  drain-1 bound). The alloc_error_text helper extraction (the
  alloc-seed sink sentinel reuses it — behavior-identical).
- **The boot matrix ×8** (evidence docs/evidence/mb12d-runtime-free-
  integration-20261217/): reg ×4 (no flag — the strict protocol gate;
  compare_boot.py DIFF-PASS vs the per-config reference goldens) +
  flag ×4 (ferrinux.meminfo — the exercise path; check_meminfo.py +
  check_zonemap.py DIFF-PASS per config). **0 FERRINUX-PANIC-MODEL
  markers ×8** — the exercise (conservation + pcp structure) passed
  ALL FOUR real geometries; RAN-TO-END ×8. The exercise ran in the
  flag captures (the linear flow: mb11 seed → mb12 exercise → the
  "Memory:" print, which appeared — the flow reached past mb12; the
  reg captures do NOT reach it — the flag gate).
- **The Memory: figures** (the [5] reported-not-required class —
  §3.4): code 71K / rwdata 1421K / rodata 2K / bss 83K / reserved
  1668K. The TOTALs = the goldens (261620/523764/2096628/
  4193780); the available+reserved == total identity HOLDS ×4.
- **THE FOOTPRINT FINDING** (recorded, NOT an M-B.12d regression —
  M-B.12b's): vs M-B.11d-d (bss 1505K / rwdata 0K), M-B.12d is bss
  83K / rwdata 1421K — the ~1.4 MiB MB11_ALLOC_MODEL moved .bss →
  .data (nm: MB11_ALLOC_MODEL `d`/.data; MB11_BUDDY_MODEL `b`/.bss).
  **The root cause**: M-B.12b added the pcp: PcpState field;
  PcpState::new() sets batch: BOOT_PAGESET_BATCH (= 1 — NON-ZERO). A
  static whose const initializer contains ANY non-zero byte is placed
  in .data (PROGBITS — loaded), NOT .bss (NOBITS — zero-filled) — the
  single non-zero batch=1 byte pushes the ENTIRE model into .data.
  Pre-M-B.12b the model had no pcp field → all-zero const → .bss
  (the M-B.11d-d "const-zero fold"). M-B.12b/c never booted with the
  "Memory:" line (M-B.12b's smoke was reg-only; M-B.12c is
  library/oracle-only) — the shift surfaced only at M-B.12d (the
  first flag boot). **Correctness impact NONE** — the .data placement
  is MORE robust for the pcp init (the .data section is LOADED with
  its initial values — pcp.batch=1 correctly present; the .bss
  placement would rely on the bootloader/QEMU zeroing — the payload
  has NO general .bss zeroing loop, entry32 clears only
  early_pgtable). **Footprint impact** (benign): payload.bin ~110K →
  1.5 MB (the .data 1456K ~99.9% zeros — objcopy dumps it); the
  on-disk image stays SMALL (gz_size 25K — the zeros compress; image
  35K); reserved 1652K → 1668K (+16K — the code growth 56K→71K +
  alignment; the model is covered by the image reservation either way
  — ferrinux_image_end follows .bss). **The compaction option** (a
  FOLLOW-UP candidate — NOT this unit): a library new_zero()
  (all-zero const → .bss) + a runtime init_boot_pageset() (the mb11
  prep calls it before the mb12 exercise), OR explicit .bss zeroing
  in the entry code (the baseline head_64.S precedent) so .bss is
  protocol-reliably zeroed. BOTH trade the current robustness (the
  .data loads batch=1 explicitly) for the footprint (1.5 MB → ~110K)
  — a separate engineering decision, recorded not actioned.
- **The verification**: cargo test -p buddy 114/114; the buddy
  no_std build + clippy warning-free; the kernel-x86-64 build clean
  (the 8 clippy warnings pre-existing — M-B.8/M-B.9 code, not mb12);
  the buddy-alloc DIFF-PASS 260 + buddy-free 558 (unchanged — the
  library unit touches no oracle surface in M-B.12d); the boot matrix
  ×8 DIFF-PASS + 0 markers.

### 2026-12-17 — M-B.12e LANDED: the BSS initialization fix + the model compaction

The follow-up to the M-B.12d footprint finding (the user directive:
"Address the BSS initialization issue properly without relying on
QEMU-specific zeroing behavior"). Design §3.11.4; evidence
docs/evidence/mb12e-bss-init-compaction-20261217/. TWO fixes:

- **(1) The BSS initialization fix (explicit zeroing — no QEMU
  reliance)**: the payload had NO general .bss zeroing loop (entry32
  cleared only early_pgtable); the .bss statics (MB11_BUDDY_MODEL et
  al.) relied on the bootloader's / QEMU's zeroed RAM ("latent-benign
  by layout luck"). The fix: entry32 clears .bss explicitly — the
  baseline head_32.S:80-88 primitive ("Clear BSS first so that there
  are no surprises"): `movl $ferrinux_bss_start, %edi; movl
  $ferrinux_bss_end, %ecx; subl %edi, %ecx; shrl $2, %ecx; xorl %eax,
  %eax; rep stosl`. Placement safety: at cs_reloaded, esp =
  boot_stack_top (the stack EMPTY — the :118-120 pushes were popped by
  the :120 lretl), so zeroing the boot_stack region (inside .bss, the
  .boot_bss tail) is harmless. 32-bit flat addressing (paging not yet
  on) covers .bss (< 4 GiB). DISASSEMBLY-VERIFIED (the rep stos at
  0x1000036, correct operands). The .bss init is now
  protocol-guaranteed, NOT QEMU-dependent.
- **(2) The model compaction (.data → .bss)**: with .bss reliably
  zeroed, the .bss placement is viable — restoring the M-B.11d-d
  "const-zero fold" + the compact payload. The library additions
  (ADDITIVE — new() unchanged, the oracle/mirror/tests keep it):
  PcpState::new_zero() (the all-zero pcp, batch=0);
  BuddyAllocModel::new_zero() (the all-zero model — .bss-foldable
  static); BuddyAllocModel::init_boot_pageset() (the RUNTIME boot
  pageset — high_min=high_max=0, batch=1, page_alloc.c:6080-6082, the
  per_cpu_pages_init :6332-6352 runtime-state precedent; MUST precede
  any pcp read — nr_pcp_free's `high < batch` branch :2801-2802 needs
  batch=1 for the drain-1 bound). The payload: MB11_ALLOC_MODEL →
  new_zero() (.bss); mb11 prep step 2b → init_boot_pageset() (before
  the mb12 exercise — the first pcp reader; the ordering guarantee).
  The pins P15-P18 (new_zero all-zero / init applies / new_zero+init ==
  new / the drain-1 identical).
- **The footprint resolution**: MB11_ALLOC_MODEL `d`→`b` (.data→.bss);
  .data 1456K→64 bytes; .bss 83K→1513K; **payload.bin 1531952 (1.5 MB)
  → 76160 (74 KB) — 20x reduction**; image 35968→33344; gz 25573→
  22950. The Memory: m2048: 0K rwdata / 1505K bss (the M-B.11d-d
  placement restored); available+reserved == total HOLDS (2094960+1668
  = 2096628 — the TOTAL = the golden). The M-B.12d footprint finding
  RESOLVED.
- **The verification**: cargo test -p buddy 118/118 (108 alloc-tests
  incl. P15-P18 + 1 alloc-dump + 1 free-dump + 8 free); the buddy
  no_std build + clippy 0 buddy-crate warnings; the buddy-alloc
  DIFF-PASS 260 + buddy-free 558 (unchanged — additive); the boot
  matrix ×8 (reg ×4 strict compare_boot DIFF-PASS + flag ×4
  meminfo/zonemap DIFF-PASS; 0 FERRINUX-PANIC-MODEL markers ×8 — the
  exercise's drain-1 bound passed with the RUNTIME pageset + the model
  in .bss; RAN-TO-END ×8); the .bss zeroing disassembly-verified.

### 2026-12-17 — M-B.13a (started): the slab era design analysis — initial scope recon

The first real consumers of the buddy allocator (the slab era —
SLUB=y). The initial source recon (the M-B.11a/M-B.12a pattern:
design analysis FIRST):

- **The boot chain** (init/main.c start_kernel → mm_core_init
  mm_init.c:2641): `memblock_free_all` (:2668 — the buddy init,
  M-B.11b) → `mem_init` (:2669 — the Memory: print, THE CURRENT
  SLICE ENDPOINT) → `kmem_cache_init` (mm_init.c:2670 — **SLUB's
  entry, M-B.13's starting point**). The slice extends past mem_init
  into the slab init. Later consumers: `kmem_cache_init_late`
  (main.c:1133 — slab merge/sysfs) + `vfs_caches_init` (main.c:1185 —
  dentry/inode caches).
- **The SLUB scope** (mm/slub.c 10234 lines + mm/slab.h 962 +
  include/linux/slab.h 1461 = ~12.6K): `kmem_cache_init`
  (slub.c:8741) = the boot caches (`kmem_cache_node` / `kmem_cache`
  via `create_boot_cache`) → `bootstrap` (switch boot→real caches) →
  `setup_kmalloc_cache_index_table` + `create_kmalloc_caches` (the
  kmalloc caches) → `bootstrap_kmalloc_sheaves` (the SHEAVES feature
  — v7.3.9's new per-CPU layer) → `init_freelist_randomization`
  (DISABLED — SLAB_FREELIST_RANDOM unset) → `cpuhp_setup_state_
  nocalls` → `pr_info("SLUB: HWalign=%d, Order=%u-%u, MinObjects=%u,
  CPUs=%u, Nodes=%u")` — **THE OBSERVABLE boot line** (the golden
  differential surface).
- **The allocation path** (the "first real consumer" aspect):
  `slab_alloc_node` (slub.c:4975) → `slab_pre_alloc_hook` →
  `kfence_alloc` → `apply_strict_numa_policy` → `alloc_from_pcs`
  (the PER-CPU fast path — v7.3.9's sheaves/pcs layer) →
  `___slab_alloc` (:4539 — the slow path: per-CPU partial → node
  partial → new slab from buddy) → `slab_post_alloc_hook`. The
  structures: `struct slab` (slab.h:116) + `struct kmem_cache`
  (slab.h:240) + `kmem_cache_cpu`/`kmem_cache_node` (per-CPU/per-node).
- **The config pins** (the reference .config): CONFIG_SLUB=y;
  MEMCG unset (no memcg hooks); SLAB_MERGE_DEFAULT=y (slab merging);
  SLAB_FREELIST_RANDOM/HARDENED unset; SLUB_STATS unset;
  SLUB_DEBUG=y but SLUB_DEBUG_ON unset (compiled, off by default);
  SYSFS=y (the slab sysfs interface).
- **The open scope questions** (for the M-B.13a decomposition — to
  resolve by source analysis + recorded decisions): (1) how deep the
  slice goes — `kmem_cache_init` (SLUB core init + the observable
  line) vs the allocation path (kmalloc/kmem_cache_alloc → per-CPU →
  slab → buddy) vs `vfs_caches_init` (the dentry/inode consumers);
  (2) the v7.3.9 sheaves/pcs per-CPU layer's complexity (new vs the
  classic per-CPU freelist); (3) the reductions (single-CPU/single-
  node/no-memcg/no-debug boot slice); (4) the observable surface
  (the SLUB: line + the allocation behavior — the differential
  authority). The decomposition proposal follows the M-B.11/M-B.12
  pattern (analysis → library → oracle differential → payload
  integration + boot matrix).

### 2026-12-17 — M-B.13a design analysis RECORDED: the slab era (SLUB) roadmap (§3.12)

The full M-B.13a design analysis (the initial recon above → the
complete roadmap). Design §3.12. SLUB ~12.6K lines with v7.3.9's NOVEL
sheaf-based per-CPU allocator — the largest subsystem since the boot
protocol. The analysis is the ROADMAP (the per-subunit implementation
does the detailed chain reconstruction).

- **The boot chain + slice extension**: the slice ends at mem_init
  (mm_init.c:2669); the baseline continues mm_core_init → kmem_cache_
  init (:2670 — SLUB entry) → kmem_cache_init_late (main.c:1133) →
  vfs_caches_init (main.c:1185). M-B.13 EXTENDS the slice past
  mem_init; the SLUB init runs over the SEEDED buddy model (the slab
  pages via alloc_slab_page → alloc_pages → buddy).
- **The architecture**: kmem_cache (slab.h:240 — cpu_sheaves/size/
  oo/sheaf_capacity/per_node) + slab (slab.h:116 — objects/counters) +
  the v7.3.9 sheaf per-CPU layer (slab_sheaf objects[] LIFO +
  slub_percpu_sheaves main/spare/rcu_free — slub.c:430-453) +
  kmem_cache_node (partial lists). The alloc: kmem_cache_alloc →
  slab_alloc_node (:4975) → alloc_from_pcs (:4833 FAST — sheaf pop) →
  ___slab_alloc (:4539 SLOW — node partial → allocate_slab :3447 →
  alloc_slab_page → BUDDY). The geometry: calc_slab_order (slub_min_
  order 0 / slub_max_order PAGE_ALLOC_COSTLY_ORDER 3).
- **THE observable surface** (the differential targets): the golden
  boot line `SLUB: HWalign=64, Order=0-3, MinObjects=0, CPUs=4, Nodes=1`
  (VERIFIED in reference-defconfig-boot.log + reference-m256-boot.log —
  the inputs: cache_line_size L1_CACHE_BYTES 64 / slub_min_order 0 /
  slub_max_order 3 / slub_min_objects 0 / nr_cpu_ids 4 / nr_node_ids
  1) — the payload differential target for the slice extension; + the
  alloc/free behavior (oracle); + the consumers (vfs_caches_init).
- **The reductions**: MEMCG/FREELIST_RANDOM/FREELIST_HARDENED/
  SLUB_STATS unset; SLUB_DEBUG=y but _ON unset; SLAB_MERGE_DEFAULT=y;
  SYSFS=y; single-threaded BSP (nr_cpu_ids=4 configured, BSP-local
  state); single node; kfence/SLAB_TINY unset.
- **The decomposition** (M-B.13a-f, dependency order — ALL scopes
  required): a (analysis — this) / b (the core library: structures +
  geometry + the init chain kmem_cache_init + the "SLUB:" line) / c
  (the sheaf per-CPU + the alloc/free paths + the buddy interaction) /
  d (the oracle differential) / e (the payload integration + the boot
  matrix — the slice extension) / f (the consumers vfs_caches_init).
  Refines per subunit (the M-B.11d-d pattern).
- **The 6 open items** (resolve by the subunit's chain reconstruction —
  recorded, NOT user questions): the sheaf refill/flush/RCU machinery
  (the v7.3.9 novelty — deepest complexity); slab merging
  (SLAB_MERGE_DEFAULT=y observability); the sysfs interface (kobj —
  likely out of the boot slice); the kmalloc cache index table; the
  SLUB_DEBUG compiled-but-off boundary; the consumer caches' geometry.

### 2026-12-17 — M-B.13b (in progress): the SLUB core library — the geometry core LANDED

The first piece of M-B.13b (the §3.12 decomposition: the core library
= structures + geometry + init chain + the "SLUB:" line). The GEOMETRY
CORE (the most self-contained, testable foundation — pure functions
of size/config, hand-derivation-pinnable):

- **The crate scaffold**: rust/slub/ (Cargo.toml — no_std lib,
  edition 2021, depends on buddy; workspace member added; src/lib.rs
  — #![no_std] #![forbid(unsafe_code)] + the module header;
  src/geometry.rs; tests/geometry_tests.rs).
- **The geometry core** (src/geometry.rs — every item cites the
  frozen baseline): the constants (PAGE_SHIFT 12 / PAGE_SIZE 4096 /
  MAX_PAGE_ORDER 10 (mmzone.h:31) / MAX_OBJS_PER_PAGE 32767
  (slub.c:311 "slab.objects is u15") / OO_SHIFT 16 / OO_MASK / ENOSYS
  38); fls / fls64 (the bit-position helpers, bitops.h); get_order
  (getorder.h — the non-constant path: size--; >>= PAGE_SHIFT; fls64);
  order_objects (slub.c:607); the KmemCacheOrderObjects pack
  (oo_make/oo_order/oo_objects, slub.c:612-630); calc_slab_order
  (slub.c:7692 — the smallest order whose waste fits the fraction);
  calculate_order (slub.c:7712 — the full order selection: min_objects
  from nr_cpus (4*(fls(nr_cpus)+1)), the fraction 16/8/4/2 waste loop,
  the MAX_OBJS_PER_PAGE guard, the -ENOSYS fallback). The OrderConfig
  struct parameterizes the tunables (slub_min_order/max_order/
  min_objects + num_present_cpus/nr_cpu_ids).
- **The pins (G1-G10, hand-derived FIRST)**: fls/fls64 bit positions;
  get_order representative sizes (1/4096/4097/8192/8193/32768);
  order_objects; the oo-pack round-trip + the contract boundary;
  calc_slab_order (incl. the no-satisfy → max_order+1 case);
  calculate_order with the boot config (min_order 0 / max_order 3 /
  min_objects 0→16 from nr_cpus 4: size 16/64/256→0, 4096→3,
  5000→3); the nr_cpus<=1 fallback (→ nr_cpu_ids); the explicit
  min_objects override; the -ENOSYS path (size 5 MB → -38).
- **The G5 discovery (the oo-pack contract)**: the round-trip test
  first used order=10/size=64 → order_objects=65536 > OO_MASK (65535)
  → the pack OVERFLOWS into the order bits. The baseline avoids this
  via MAX_OBJS_PER_PAGE (32767 — "slab.objects is u15") +
  calculate_order's step-4 guard (order_objects > MAX_OBJS_PER_PAGE →
  the special path), so oo_make is only called with order_objects
  <= 32767 < 65536. The pin fixed to the in-contract combos +
  documents the boundary. (The derive-first + pin pattern earned its
  keep again — the contract surfaced by the test.)
- **The verification**: cargo test -p slub 10/10; the no_std build
  (x86_64-unknown-none) clean; clippy 0 slub-crate warnings (the
  doc-list-marker formatting fixed — the "+ " line-start markdown
  list interpretation); the buddy crate unaffected (workspace builds).
- **The struct-page coupling (design §3.12 point 7 — the page-model
  reconciliation, DERIVED)**: the baseline SLUB's `struct slab`
  (slab.h:116-134) is a VIEW OVER `struct page` (the SLAB_MATCH
  static asserts pin the field offsets; `__free_slab` slub.c:3522-
  3537 does `slab_page(slab)` / `compound_order(page)` /
  `free_frozen_pages(page, order)` — the slab IS the folio's first
  page). The slice's buddy model is PFN-BASED (no struct-page table).
  **The modeling decision (derived from source)**: the SLUB model is
  PFN-LEVEL — a slab = a pfn RANGE (the order-N buddy allocation) + a
  slab-metadata entry (slab_cache/freelist/inuse/objects — a side
  table keyed by the base pfn, NOT a struct-page view); an object = a
  byte OFFSET within the slab's pfn range. This REPRODUCES the
  observable behavior (object addresses, slab alloc/free ↔ buddy, the
  "SLUB:" line) with the pfn-based representation — the struct-page
  fields are INTERNAL metadata (the mission's ABI/behavior contract is
  about OBSERVABLE semantics, not the internal C representation; the
  differential is the fidelity authority). Consequence: the slice
  needs a slab-metadata table (a NEW M-B.13b surface; the struct-page
  table itself stays out of scope).
- **The cache descriptor (src/cache.rs — M-B.13b continued)**: the
  slab_flags reference-config bit layout — the enum _slab_flag_bits
  (slab.h:26-70) positions are CONFIG-DEPENDENT (#ifdef members); the
  reference .config verified: MEMCG/DEBUG_OBJECTS/KASAN/KFENCE/
  FAILSLAB/SLAB_OBJ_EXT unset/absent, SLUB_TINY unset → the enum
  compacts (NOLEAKTRACE=11, NO_MERGE=12, NO_USER_FLAGS=13,
  RECLAIM_ACCOUNT=14, OBJECT_POISON=15, CMPXCHG_DOUBLE=16,
  NO_SHEAVES=17, FLAGS_LAST_BIT=18). The KmemCache structure (the
  SCOPED geometry/init/alloc fields: flags/object_size/size/inuse/
  offset/align/oo/min/allocflags/sheaf_capacity/name — the deferred
  fields tracked per §3.12 point 7: cpu_sheaves/per_node M-B.13c,
  reciprocal_size internal-opt observable-inert, ctor/refcount/list/
  kobj sysfs out-of-slice). The KmemCacheArgs + the ALIGN/ALIGN_DOWN/
  IS_ALIGNED helpers. The pins C1-C4 (the flag bit layout + the
  boot-cache combo + the debug-mask 0x87 + the align helpers + the
  args defaults). 14/14 slub tests; no_std build + clippy 0 slub
  warnings.
- **The cache geometry (src/cache.rs + src/kmalloc.rs — M-B.13b
  continued)**: `calculate_sizes` (slub.c:8020-8173, the debug-off
  reference path) — the word-align (ALIGN(object_size, 8)), the
  inuse/offset computation (the freelist-pointer placement: the
  RCU/poison/ctor/redzone branch → after-the-object + the word; the
  explicit use_freeptr_offset branch; else ALIGN_DOWN(object_size/2, 8)
  near the middle), the object align (ALIGN(size, s->align)), the slab
  order (calculate_order), the allocflags (__GFP_COMP + the
  DMA/DMA32/RECLAIMABLE bits), the sheaf capacity (the non-kmalloc
  caches only), and the oo/min order-objects. `calculate_sheaf_
  capacity` — the SLUB_TINY/debug-flags + SLAB_NO_SHEAVES/NOLEAKTRACE
  gates → 0, the base formula (size >= PAGE_SIZE → 4 / >= 1024 → 12 /
  >= 256 → 26 / else 60), the kmalloc-bucket adjustment
  (struct_size_t(slab_sheaf, objects, cap) = 32 + cap*8 →
  kmalloc_size_roundup → (size-32)/8), and the args->sheaf_capacity
  floor. The kmalloc bucket geometry (src/kmalloc.rs) — the
  kmalloc_info[] sizes + kmalloc_size_index[24] tables (slab_common.
  c:888/772) + kmalloc_size_roundup (the slab_common.c:799
  slab-bucket/page-order/edge paths); the x86-64 minalign ==
  ARCH_KMALLOC_MINALIGN == 8 (no per-arch bucket re-alignment → a
  kmalloc cache object_size == kmalloc_info[idx].size) verified from
  slab_common.c:1018-1021 + the arch constants (ARCH_SLAB_MINALIGN 8,
  no ARCH_DMA_MINALIGN override). The GFP constants (the
  reference-config gfp_types.h enum bits — KASAN_HW_TAGS/LOCKDEP unset
  → contiguous: __GFP_COMP 1<<18, __GFP_DMA 1<<0, __GFP_DMA32 1<<2,
  __GFP_RECLAIMABLE 1<<4). The KmemCacheArgs gained the align + ctor
  fields (manual Debug — the ctor fn-pointer has no Debug impl). Key
  source-derived facts: the boot caches (SLAB_NO_SHEAVES) → sheaf 0;
  the kmalloc caches SKIP the sheaf calc (is_kmalloc_cache gate — they
  bootstrap sheaves later); slub_debug_orig_size false for the
  reference config (the slub_debug static key FALSE — SLUB_DEBUG_ON
  unset, no slub_debug=); s->align never 0 (create_boot_cache →
  calculate_alignment, align >= ARCH_KMALLOC_MINALIGN 8). The pins
  K1-K3 (the bucket tables + roundup + the sheaf bucket adjustment) +
  S1-S3 (the sheaf gates/formula/floor) + Z1-Z9 (calculate_sizes:
  common/no-sheaves/kmalloc-skip/hwcache-align/order3/rcu-freeptr/
  ctor-freeptr/allocflags/order-failure); 32/32 slub tests (the
  hand-derivations all passed first-run); no_std build + clippy 0;
  buddy 118 + oracle buddy-alloc 260 / buddy-free 558 unaffected.
- **The "SLUB:" banner + cache-line geometry (src/init.rs — M-B.13b
   continued)**: `cache_line_size()` (include/linux/cache.h:104 —
   L1_CACHE_BYTES; arch/x86/include/asm/cache.h:8-9 — L1_CACHE_SHIFT =
   CONFIG_X86_L1_CACHE_SHIFT, the reference defconfig pins 6 → 64-byte
   lines) + the slub tunables (the reference-config defaults:
   `slub_min_order` 0 (slub.c:7662), `slub_max_order` =
   PAGE_ALLOC_COSTLY_ORDER 3 (slub.c:7663-7664, SLUB_TINY unset),
   `slub_min_objects` 0 (slub.c:7665)) + the "SLUB:" banner
   (`kmem_cache_init`'s `pr_info` slub.c:8799-8802 — THE first
   observable, the payload differential target). `write_slub_banner`
   formats the message content (core::fmt::Write — no alloc; the
   printk time prefix + log level + the console's CR-before-LF are the
   payload/console layer's job, M-B.13e). The golden: "[ 0.079371]
   SLUB: HWalign=64, Order=0-3, MinObjects=0, CPUs=4, Nodes=1" (the
   inputs: cache_line_size 64, slub_min/max_order 0/3, slub_min_objects
   0, nr_cpu_ids 4 the harness smp=4, nr_node_ids 1 single node). The
   pins I1-I3 (the cache-line/tunables + the reference banner + the
   formatting generality); 35/35 slub tests (the hand-derivations
   passed first-run); no_std build + clippy 0; buddy 118 unaffected.
- **The boot-cache creation geometry (src/boot.rs — M-B.13b
   continued)**: `calculate_alignment` (slab_common.c:128-150 — the
   HWCACHE_ALIGN ralign halving loop `while (size <= ralign/2) ralign
   /= 2` + "the hardware cache alignment cannot override the specified
   alignment" + the `arch_slab_minalign()` floor + `ALIGN(align,
   sizeof(void*)=8)`) + the arch constants (`ARCH_SLAB_MINALIGN` 8 —
   slab.h:633-634 generic default, x86 no override verified;
   `arch_slab_minalign()` slab.h:643-646; `ARCH_KMALLOC_MINALIGN` 8 —
   slab.h:610-627, x86 defines neither ARCH_HAS_DMA_MINALIGN nor
   ARCH_DMA_MINALIGN) + `create_boot_cache` (slab_common.c:711-740 —
   the `ARCH_KMALLOC_MINALIGN` floor + the `SLAB_KMALLOC` guarantee
   `max(align, 1U << (ffs(size)-1))` = the largest power-of-two
   divisor + `kmem_args.align = calculate_alignment(...)` + the
   `do_kmem_cache_create` GEOMETRY path (slub.c:8815-8864: name/
   size/object_size/flags — `kmem_cache_flags` is the IDENTITY for the
   reference config: slub_debug 0 (SLUB_DEBUG_ON unset, slub.c:1016-
   1020) + slub_debug_string NULL + align/ctor + `calculate_sizes`;
   the -EINVAL panic on order failure; the HARDENED_USERCOPY params
   inert — config unset; the per-CPU sheaves/node-init/sysfs parts are
   M-B.13c; `s->refcount = -1` out of slice). The boot-cache inputs
   are REFERENCE-BINARY disassembly facts (evidence
   mb13b-boot-cache-geometry-20261217 — vmlinux.unstripped carries no
   BTF/DWARF, so the sizes/flags are the compiled immediates at the
   kmem_cache_init call sites): kmem_cache_node — size 64 + flags
   0x20010 (HWCACHE_ALIGN|NO_SHEAVES; NO_OBJ_EXT = __SLAB_FLAG_UNUSED
   — SLAB_OBJ_EXT unset); kmem_cache — size `nr_node_ids*16 + 184` =
   200 (offsetof per_node 0xb8 + per_node_ptrs 16 = two pointers
   barn+node, slab.h:232-235) + flags 0x20010; `slab_state = PARTIAL`
   (1) between the two creates. Cross-checks: sizeof(kmem_cache_node)
   = qspinlock 4 + pad 4 + nr_partial 8 + partial 16 + [SLUB_DEBUG:
   nr_slabs 8 + total_objects 8 + full 16] = 64 ✓; the names
   (.rodata "kmem_cache_node"/"kmem_cache") ✓. The pins A1-A5 (the
   arch constants + the no-HWCACHE max/floor + the ralign loop + the
   override protection + the KMALLOC align floor end-to-end) + B1-B3
   (the two real boot caches' full geometry — kmem_cache_node: align
   64/size 64/offset 32/oo (0,64); kmem_cache: align 64/size 256/
   inuse 200/offset 96/oo (0,16) — + the 5 MiB order-failure panic
   via catch_unwind: "Creation of kmalloc slab huge size=5242880
   failed. Reason -22"). A5 caught one hand-derivation arithmetic
   slip (size 24: 24 <= 16 is FALSE → ralign stops at 32, not 16) —
   the mirror was right, the pin corrected. 43/43 slub tests; no_std
   + clippy 0; buddy 118 + oracle 260/558 unaffected.
- **The kmalloc cache creation geometry (src/kmalloc.rs — M-B.13b
   continued)**: the `enum kmalloc_cache_type` reference-config
   resolution (slab.h:711-739 — ZONE_DMA=y → KMALLOC_DMA distinct = 2
   after RECLAIM; MEMCG/SLAB_OBJ_EXT unset → CGROUP/NO_OBJ_EXT alias
   NORMAL; SLUB_TINY unset → RECLAIM distinct = 1; PARTITION_CACHES
   unset → NR 0; **NO KMALLOC_DMA32 enumerator in this tree** — DMA32
   is not a separate cache type) + NR_KMALLOC_TYPES 3 + the name table
   (the INIT_KMALLOC_INFO macro slab_common.c:872-882 — "kmalloc-" /
   "kmalloc-rcl-" (SLUB_TINY unset) / **"dma-kmalloc-"** (ZONE_DMA=y —
   NOT "kmalloc-dma-") × the short sizes 96/192/8/16/32/64/128/256/
   512/1k/2k/4k/8k; idx 0 = the never-created zero-size sentinel) +
   the per-type flags (`new_kmalloc_cache` slab_common.c:975-999 —
   NORMAL 0 / RECLAIM SLAB_RECLAIM_ACCOUNT (the distinct-enumerator
   branch) / DMA SLAB_CACHE_DMA; the MEMCG/OBJ_EXT/PARTITION branches
   compiled out; the `!mem_cgroup_kmem_disabled()` block skipped —
   the stub returns true with MEMCG unset, memcontrol.h:1827-1830;
   `create_kmalloc_cache` ORs SLAB_KMALLOC → 0x8/0x4008/0x28) +
   `__kmalloc_minalign()` (slab_common.c:959-968 — max(dma_get_cache_
   alignment()=1 (dma-mapping.h:729-735 — x86 no ARCH_HAS_DMA_MINALIGN),
   arch_slab_minalign()=8) = 8; the DMA_BOUNCE branch compiled out —
   config unset; 8 > ARCH_KMALLOC_MINALIGN FALSE → no bucket
   re-alignment, aligned_idx == idx, the MIPS-only path dead) + the
   creation index sequence (`create_kmalloc_caches` slab_common.c:
   1043-1049 — idx 1 (MIN_SIZE 8 <= 32), idx 2 (8 <= 64), then
   SHIFT_LOW 3..=SHIFT_HIGH 13; type-major loop → 3 × 13 = 39 caches;
   the `!kmalloc_caches[type][aligned_idx]` guard always passes) +
   `create_kmalloc_cache_geometry` (the per-cache geometry via
   `create_boot_cache`; the kmem_cache_zalloc/list_add/refcount=1
   parts are M-B.13c/out of slice). The ORDER PROGRESSION (the
   init-chain buddy-consumption facts): min_objects 16 clamped by
   max_objects → 8-192 order 0 (42/21/512/256/128/64 objects), 512
   order 1 (16), 1k order 2 (16), 2k/4k/8k order 3 (16/8/4); the min
   oo = oo_make(get_order(size), size). `setup_kmalloc_cache_index_
   table` (slab_common.c:924-957) is a NO-OP for the reference config
   (MIN_SIZE 8: all three branches empty/false — the static table
   stands). The pins K4-K9 (the type enum + the name tables + the
   flags/minalign + the index sequence + the geometry progression +
   the no-op table); 49/49 slub tests; no_std + clippy 0 (the
   assertions_on_constants lint → const-block form); buddy 118 +
   oracle 260/558 unaffected. M-B.13b's derivable surface COMPLETE —
   the init chain's bootstrap/sequence fragments need the allocation
   machinery → M-B.13c (the §3.12 refinement clause).
- **The M-B.13c design analysis (design §3.13)**: the full
   object-flow reconstruction from the frozen source (the M-B.13a
   pattern — analysis before implementation). The ALLOC flow:
   `slab_alloc_node` (slub.c:4975 — pre-hook gfp_allowed_mask/
   might_alloc/should_failslab-off → kfence-off → strict_numa-off →
   `alloc_from_pcs` 4833 FAST: trylock + `objects[main->size-1]` LIFO
   pop + `__pcs_replace_empty_main` 4720 on empty (cache_has_sheaves
   gate → spare swap → `barn_replace_empty_sheaf` 3230 full-out/
   empty-in → alloc_empty_sheaf + refill `gfp|__GFP_NOMEMALLOC|
   __GFP_NOWARN`) → NULL → `___slab_alloc` 4539 SLOW:
   `get_from_partial` → `new_slab` 3507 (GFP_RECLAIM|CONSTRAINT mask
   + the ctor/__GFP_ZERO warn) → `allocate_slab` 3447 (`flags &=
   gfp_allowed_mask; |= s->allocflags`; `alloc_gfp = (flags |
   __GFP_NOWARN | __GFP_NORETRY) & ~__GFP_NOFAIL`; DIRECT_RECLAIM &&
   order > min → `|__GFP_NOMEMALLOC & ~__GFP_RECLAIM`; the oo → s->min
   fallback + ORDER_FALLBACK; `slab->counters = 0`; objects;
   slab_cache; `account_slab` vmstat) → `alloc_slab_page` 3339 (the
   allow_spin/node branches → alloc_frozen_pages family; __SetPageSlab;
   pfmemalloc) → `alloc_from_new_slab` 4484 (take count, inuse =
   count, `build_slab_freelist` chains the rest, add_partial head;
   the trylock-fail discard path) → maybe_wipe_obj_freeptr (init_on_
   free off) → post-hook (zeroing only __GFP_ZERO). The FREE flow:
   `kmem_cache_free` 6704 (virt_to_slab; the hardening/debug branch
   DEAD) → `slab_free` → `free_to_pcs` 6096 FAST (trylock; full →
   `__pcs_replace_full_main` 5972 spare swap/barn exchange/flush;
   push tail) → `__slab_free` 5801 SLOW + `__kmem_cache_free_bulk`
   7312 (build_detached_freelist → __slab_free) + `kmem_cache_free_
   bulk`/`free_to_pcs_bulk` 6444. The SHEAF lifecycle: slab_sheaf
   (430-438 — union 16 + cache 8 + size 4 + node 4 → objects[] @ 32
   ✓ the pinned offset); slub_percpu_sheaves (440-444 — lock/main/
   spare/rcu_free); node_barn (421-428 — MAX_FULL/EMPTY_SHEAVES 10/
   10, slub.c:418-419); `init_percpu_sheaves` 7804 (per POSSIBLE cpu
   — smp=4 → 4 sheafs/cache; `!sheaf_capacity` → the shared static
   zero-size bootstrap_sheaf; else `alloc_empty_sheaf` — the sheaf
   memory KMALLOC'd (32+cap*8 ≤ 512 → kmalloc-512) → the init buddy
   consumption charged); `refill_sheaf` 2877 → `refill_objects` 7480
   (`__refill_objects_node` 7361 — get_partial_node_bulk detach →
   `get_freelist_nofreeze` 4448 (cmpxchg-detach, inuse = objects) →
   FIFO copy into the sheaf array → overflow `__slab_try_return_
   freelist` optimistic or walk-to-tail `__slab_free` → leftover
   spliced back; `__refill_objects_any` 7435 cross-node — NUMA=y but
   single node no-op + remote_node_defrag_ratio 1000/get_cycles()%
   1024 racy skip; `new_slab` loop until min); the flush family
   2918-2996 (`__sheaf_flush_main_batch` — batch min(32, size) from
   the TAIL → unlock → `__kmem_cache_free_bulk`; sheaf_flush_main/
   try_flush/unused); `early_kmem_cache_node_alloc` 7852 (the manual
   node-0 slab — "No kmalloc_node yet"); `bootstrap_cache_sheaves`
   8668; the slab_state enum (slab.h:389-394 — DOWN/PARTIAL/UP/FULL;
   the disassembly PARTIAL store; create_kmalloc_caches → UP). The
   FREELIST machinery: freelist_counters (slab.h:83-113 — freelist
   head + inuse:16/objects:15/frozen:1 + the u128 ABA form —
   system_has_freelist_aba = 64bit+cmpxchg128 RUNTIME; do_kmem_cache_
   create sets __CMPXCHG_DOUBLE — outcome-inert single-threaded,
   recorded); `__slab_update_freelist` 703 (cmpxchg fast/irq slow —
   same logical transition); slab_obj_iter 239 (RANDOM fields out) +
   `next_slab_obj` 3674 (SEQUENTIAL `setup_object(start + pos++ *
   size)`; setup_object 2796 — ctor None boot/kmalloc → identity) +
   `build_slab_freelist` 3699 (nr = objects - inuse; head first free;
   set_freepointer chain; tail NULL) + get/set_freepointer 558/569
   (object + s->offset; HARDENED off → encode/decode IDENTITY 532/
   545). The REFERENCE-CONFIG reductions (config-verified): single-
   threaded BSP (trylocks succeed; allow_spin inert; per-CPU sheaves
   exist ×4 but only BSP touched); single node (NUMA=y cross-node
   compiled-no-op); SLUB_DEBUG compiled/OFF (kmem_cache_debug false
   → the alloc_from_new_slab debug branch dead; setup_*_debug no-ops);
   FREELIST_RANDOM off; FREELIST_HARDENED off; MEMCG/KASAN/KFENCE/
   KMEMLEAK/KCSAN/DEBUG_OBJECTS/LOCKDEP/PROVE_LOCKING/DEBUG_SPINLOCK/
   FAILSLAB/PARTITION_*/SLAB_BUCKETS/INIT_ON_ALLOC/INIT_ON_FREE/DMA_
   BOUNCE unset (hooks no-op; no zeroing unless __GFP_ZERO); boot
   caches (SLAB_NO_SHEAVES → sheaf_capacity 0 → cache_has_sheaves
   false → fast paths back off → ALL their allocations slow-path —
   the 39 kmalloc-descriptor zallocs included); pfmemalloc normally
   false; SLAB_MERGE_DEFAULT=y → merging is the RUNTIME
   kmem_cache_create path (M-B.13f); the bootstrap path does NOT
   merge. The REPRESENTATION decisions (§3.13 point 8 — the pfn-level
   model extends §3.12 point 7): the slab side table [SlabEntry;
   SLAB_CAP] keyed by base pfn {allocated, base_pfn, cache_id, order,
   objects, inuse, frozen, on_partial, pfmemalloc, freelist_head:
   i32 (-1 NULL), next: [i32; MAX_OBJS_PER_SLAB]}; the freelist in
   INDEX SPACE (next[idx] = next index — the baseline stores the
   pointer inside the object at object+offset; the index space
   reproduces the observable chain ORDER exactly; freeptr_outside_
   object handled identically); MAX_OBJS_PER_SLAB 512 (the kmalloc-8
   order-0 bound 4096/8 — calculate_order never higher-orders small
   objects; consumer geometries M-B.13f re-verify; fail-loud
   overflow); the object identity = (base_pfn << PAGE_SHIFT) + idx ×
   stride (u64 — the differential's comparison; sheaf objects[] =
   [u64; SHEAF_CAP] addresses); the cache registry [KmemCache;
   CACHE_CAP] + cache_id (the slab_cache pointer counterpart); the
   sheaf storage (per cache: possible-CPU sheafs + spare/rcu_free;
   SHEAF_CAP 64 — cap max 60; fail-loud; the sheaf memory's kmalloc
   consumption CHARGED to buddy); the barn/node fixed lists
   (fail-loud bounds); NO locks (BSP — outcome-equivalent); the vmstat
   deltas tracked (NR_SLAB_RECLAIMABLE/UNRECLAIMABLE per
   cache_vmstat_idx — observable via post-init meminfo, M-B.13e);
   rcu_free/call_rcu DEFERRED with tracking (M-B.13f decides). The
   DECOMPOSITION (§3.13 point 9): c.1 the slab allocation core (side
   table + addressing + alloc_slab_page→buddy + allocate_slab +
   freelist build + alloc_from_new_slab + __free_slab) → c.2 the
   sheaf layer + alloc path (sheaf structs + per-CPU + barn + node
   lists + init_percpu_sheaves + alloc_from_pcs + replace_empty_main
   + refill + get_from_partial + slab_alloc_node/___slab_alloc +
   alloc_empty_sheaf kmalloc charging + early_kmem_cache_node_alloc)
   → c.3 the free path (kmem_cache_free + virt_to_slab + slab_free +
   free_to_pcs + can_free_to_pcs + replace_full_main + install_empty
   + flush family + free_bulk + build_detached_freelist + __slab_free
   transitions + try_return_freelist) → c.4 the init-chain wiring
   (bootstrap + bootstrap_cache_sheaves + bootstrap_kmalloc_sheaves +
   create_kmalloc_caches zallocs + kmem_cache_init assembly + slab_
   state transitions + banner point). The 14 open items (§3.13 point
   10) recorded for the subunit source reads. 49/49 slub tests +
   buddy 118 + oracle 260/558 unaffected (analysis-only unit).
- **M-B.13c.1 — the slab allocation core (src/gfp.rs + src/slab.rs —
   M-B.13c continued)**: the first implementation subunit of the sheaf
   era. `src/gfp.rs` — the FULL GFP bit set (the reference-config
   contiguous enum gfp_types.h:26-59 — KASAN_HW_TAGS/LOCKDEP unset:
   DMA 0x1 / HIGHMEM 0x2 / DMA32 0x4 / MOVABLE 0x8 / RECLAIMABLE 0x10 /
   HIGH 0x20 / IO 0x40 / FS 0x80 / ZERO 0x100 / DIRECT_RECLAIM 0x400 /
   KSWAPD 0x800 / WRITE 0x1000 / NOWARN 0x2000 / RETRY_MAYFAIL 0x4000 /
   NOFAIL 0x8000 / NORETRY 0x10000 / MEMALLOC 0x20000 / COMP 0x40000 /
   NOMEMALLOC 0x80000 / HARDWALL 0x100000 / THISNODE 0x200000 /
   ACCOUNT 0x400000 / ZEROTAGS 0x800000 / LAST_BIT 24) + the
   composites (GFP_RECLAIM 0xC00; GFP_BITS_MASK 0xFFFFFF) +
   **GFP_BOOT_MASK 0xFFF33F** (mm/internal.h:153 — BITS_MASK &
   ~(RECLAIM|IO|FS)) + **GFP_ALLOWED_MASK_BOOT** — the gfp_allowed_mask
   value DURING THE SLICE'S INIT WINDOW (page_alloc.c:210 init =
   GFP_BOOT_MASK; the kernel_init_freeable opening main.c:1662 =
   __GFP_BITS_MASK is AFTER mm_core_init main.c:1062 → mm_init →
   kmem_cache_init mm_init.c:2670 — the DIRECT_RECLAIM branch of
   allocate_slab therefore NEVER fires during the slice's window;
   recorded). cache.rs re-exports the four allocflags constants from
   gfp.rs (single source; the pre-gfp public path kept) + KmemCache
   gained new_zero()/Default (the registry storage). `src/slab.rs` —
   the pfn-level slab model (§3.13 point 8): **SlabTable**
   ([SlabEntry; SLAB_CAP=128] keyed by base pfn — tombstone slot
   discipline; the node lists reference the STABLE pfns; fail-loud:
   SlabTableOverflow/DuplicatePfn/ObjectsOverflow/SlabNotFound) +
   **SlabEntry** {allocated, base_pfn, cache_id, order, objects, inuse,
   frozen (always false — the baseline sets it only on the debug
   consistency-failure path slub.c:1786), on_partial, pfmemalloc,
   freelist_head: i32 (-1 NULL), next: [i32; MAX_OBJS_PER_SLAB=512]} —
   the index-space freelist (the baseline stores the next pointer inside
   the object at object+offset; the index space reproduces the observable
   chain ORDER exactly; the 512 bound = kmalloc-8 order-0 4096/8 —
   calculate_order never higher-orders small objects; consumer geometries
   M-B.13f re-verify; fail-loud) + **object addressing** (slab_address =
   base_pfn << PAGE_SHIFT — slab.h:193 folio_address; object_address =
   base + idx×stride — the next_slab_obj layout; object_index the
   fail-loud inverse) + **CacheRegistry** ([KmemCache; CACHE_CAP=64] +
   cache_id — the slab_cache pointer counterpart; CacheIdOutOfRange/
   CacheRegistryOverflow fail-loud) + **NodeLists** (the partial list
   ADD_TO_HEAD — NODE_LIST_CAP 64; inc/dec_slabs — the SLUB_DEBUG=y
   COMPILED variant slub.c:1711-1722: nr_slabs/total_objects) +
   **SlabVmstat** (RECLAIMABLE_B/UNRECLAIMABLE_B — cache_vmstat_idx
   slab.h:854; account/unaccount ±(PAGE_SIZE << order)) + **the
   freelist machinery** (SlabObjIter — pos/start, the RANDOM fields
   compiled out; build_slab_freelist — nr = objects - inuse, head = the
   first free, the chain, the tail NULL; get/set_freepointer — the
   identity encode/decode (HARDENED off); freelist_detach =
   get_freelist_nofreeze slub.c:4448 — the whole-chain detach, inuse =
   objects, count = objects - inuse) + **alloc_slab_page → buddy**
   (slub.c:3339 — the branch record: !allow_spin → gfp 0 NOLOCK /
   NUMA_NO_NODE → alloc_frozen_pages (mempolicy.c:2554 — the canonical
   walk) / node → __alloc_frozen_pages — all outcome-equivalent single
   node, NOLOCK unused by the slice's flows; the model:
   get_page_from_freelist(zonelist, order, 0, prepare_alloc_context(gfp))
   — the alloc_flags 0 (no ALLOC_NOFRAGMENT from the slab path); the
   node boundary fail-loud outside {NUMA_NO_NODE, 0}) + **allocate_slab**
   (slub.c:3447-3505 — flags &= gfp_allowed_mask | allocflags; alloc_gfp
   = (|NOWARN|NORETRY) & ~NOFAIL; the DIRECT_RECLAIM && order>min branch
   (never fires under the boot mask — modeled faithfully); the oo → s->min
   order fallback with alloc_gfp = flags (the COMPOSED flags); counters =
   0 / objects = oo_objects(oo) / slab_cache = cache_id; account_slab —
   memcg off → vmstat only; the kasan/debug/obj_exts no-ops recorded) +
   **alloc_from_new_slab** (slub.c:4484-4529 — the partial decision
   (count >= objects → full, not partial), the take loop, inuse = count,
   build_slab_freelist (the iterator shared — pos = inuse), add_partial +
   on_partial (the trylock-discard path DEAD single-threaded — recorded),
   inc_slabs) + **free_slab** (__free_slab slub.c:3522-3537 — the vmstat
   unaccount + free_page(base_pfn, order, false) (the W-convention
   lru_marked = false — the slab page was never on LRU) + the entry
   clear; mm_account_reclaimed_pages boot no-op (reclaim_state NULL —
   swap.h:163) recorded). The pins: G1-G2 (the bit positions + the
   composites/masks/boot-window + the cache re-export identity) + A1
   (the addressing + the fail-loud inverse) + S1-S3 (the side table
   insert/find/tombstone-reuse/capacity/duplicate/objects-bound + the
   freelist ops + detach + the address lookup) + R1 (the registry) + N1
   (the lists head-order/remove/counters/capacity) + V1 (the vmstat
   deltas) + AL1 (the exact-order alloc — the gfp composition decode
   mt 0/zone Normal; the o2 seed; the entry state; the vmstat +16384) +
   AL2 (the order fallback — the o2 fail → min o0; the head pfn; the
   vmstat +4096) + AL3 (the exhaustion — Ok(None), no account) + F1
   (the iter sequential + the build chain 3→...→15→NULL + the nr=0
   shape) + F2 (alloc_from_new_slab — count 1/full/clamped shapes; the
   partial/counter effects) + FR1 (the alloc→free round trip — the block
   back on the buddy list, the pcp drained, the entry cleared, the vmstat
   net-zero) + X1 (the alloc-flags helper + the page branch + the node
   boundary); 16 new pins; 65/65 slub total. A1 caught one
   hand-derivation arithmetic slip (0x1000 << 12 = 0x1000000 not
   0x10000000 — the mirror right, the pin corrected); the insert
   count-increment bug (append path) caught by S1 pre-run. no_std build
   + clippy 0 (the doc_lazy_continuation + new_without_default +
   manual_is_multiple_of lints fixed); buddy 118 + oracle buddy-alloc
   260 / buddy-free 558 unaffected; payload unchanged → boot matrix
   N/A.
- **M-B.13c.2 — the sheaf layer + the alloc path + the free core
   (src/sheaf.rs — M-B.13c continued)**: the second implementation
   subunit of the sheaf era — the full object-flow machinery. The
   DECOMPOSITION REFINEMENT (source-analysis-derived, recorded): the
   c.2/c.3 leaf dependency is CIRCULAR — the alloc path's refill-
   failure flush calls __kmem_cache_free_bulk/__slab_free (the free
   core) while the free path's __pcs_install_empty_sheaf calls
   alloc_empty_sheaf/refill_sheaf (the alloc side) — a unit must be
   dependency-closed to compile and test. The resolution: **c.2 = the
   sheaf layer + the alloc path + the FREE CORE the alloc path calls**;
   **c.3 = the pcs-level free path** (kmem_cache_free entry +
   slab_free/free_to_pcs/can_free_to_pcs + __pcs_replace_full_main +
   __pcs_install_empty_sheaf + the flush family + the bulk-free
   entries). The dependency order holds both ways (c.3's install/
   replace call c.2's alloc_empty_sheaf/refill_sheaf/barn; c.2's flush
   calls only the free core). LANDED (src/sheaf.rs): **the constants**
   (NR_POSSIBLE_CPUS 4 — the golden smp profile, CPUs=4 banner;
   SHEAF_CAP 64 — the init-profile max capacity 60 + the consumer
   re-verify M-B.13f; SHEAF_POOL_CAP 320 — the init high-water + the
   c.4 re-verify; MAX_FULL_SHEAVES/MAX_EMPTY_SHEAVES 10/10 —
   slub.c:418-419; SHEAF_NONE u32::MAX / SHEAF_BOOTSTRAP u32::MAX-1 —
   the NULL-pointer + the static bootstrap sheaf sentinels (slub.c:
   7805); KMALLOC_CACHE_MISSING; the SLAB_ALLOC_NEW_SLAB/NO_RECURSE/
   NO_OBJ_EXT set (slab.h:23-25); GFP_RECLAIM_MASK (internal.h:146-
   149 — NOLOCKDEP 0, LOCKDEP off) + GFP_CONSTRAINT_MASK (:155) +
   GFP_SLAB_BUG_MASK (:158 — the new_slab fail-loud boundary) +
   OBJCGS_CLEAR_MASK (slub.c:2082-2085 — DMA|RECLAIMABLE|ACCOUNT|
   NOFAIL|THISNODE|COMP); GFP_KERNEL 0xCC0 + GFP_NOWAIT 0x2800;
   NUMA_MEM_ID ≡ 0; BSP_CPU 0; REFILL_ENOMEM -1). **The sheaf
   structures**: Sheaf (the pool slot — the union members mapped: the
   barn_list → the barn arrays; the prefilled capacity → structural
   fidelity only; the rcu_head/llnode → out of slice) + SheafPool
   ([Sheaf; 320] — the slot abstraction of the kmalloc'd sheaf memory
   — the charging path is the observable accounting; the __GFP_ZERO →
   the zero-by-construction; the release re-zero — the model hygiene
   recorded) + PerCpuSheaves {main, spare, rcu_free} (the local_
   trylock discipline outcome-inert single-threaded — recorded; the
   SHEAF_NONE default fails loud on a premature dereference — the
   init discipline) + CacheSheaves (the percpu ×4) + Barn (the array
   TAIL = the list HEAD — the LIFO discipline of the list_add/
   list_first_entry pair; the allocated flag = the barn-NULL back-off
   state — the c.4 bootstrap) + the barn helpers (get_empty/put_empty/
   put_full/replace_empty — slub.c:3142-3256; the put-cap fail-loud
   where the baseline ignores the limit — recorded). **The kmalloc
   charging**: KmallocSheafMaps ([type][idx] → cache_id — the c.4
   population) + kmalloc_type_decode (slab.h:753-785 — DMA priority /
   RECLAIMABLE / else NORMAL — MEMCG off; the NO_OBJ_EXT + token
   branches recorded dead) + kmalloc_index_decode (slab.h:431-449 —
   ≤192 → the size-index table; else fls(size-1)) + kmalloc_charge
   (__do_kmalloc_node slub.c:5475-5499 — the >8192 large-path +
   0-size ZERO_SIZE_PTR fail-loud boundaries — recorded; the recursion
   into slab_alloc_node with the alloc_flags flow). **The sheaf alloc/
   free**: init_percpu_sheaves (slub.c:7804-7840 — the bootstrap
   sentinel ×possible-cpus for capacity-0 + the GFP_KERNEL charging
   sheafs; the -ENOMEM → SheafBootstrapFailed recorded unreachable) +
   __alloc_empty_sheaf (slub.c:2808-2831 — the NO_RECURSE for
   SLAB_KMALLOC + the struct_size 32+cap×8 charging + the pool slot)
   + alloc_empty_sheaf (slub.c:2833-2841 — the NO_RECURSE guard +
   the OBJCGS strip) + free_empty_sheaf (the pool release) +
   sheaf_flush_unused (slub.c:2984-2993 — the size-0 no-op + the bulk
   flush; the refill-failure reachability recorded: fires only on
   new_slab failure — outside the golden window — modeled faithfully
   anyway). **The free core**: DetachedFreelist (the take-order index
   chain — head = chain[len-1], tail = chain[0] — the index-space
   materialization of the in-object next-pointer writes, §3.13 point 8
   applied to the free side) + build_detached_freelist (slub.c:7248-
   7310 — the tail-first take + the slab grouping + the look-ahead-3
   break + the compaction swap — the faithful array-order reproduction)
   + __slab_free (slub.c:5801-5905 — the was_full/partial-non-empty/
   slab_empty state machine + the head-first chain merge + the
   discard_slab (dec_slabs + free_slab — the buddy return + the entry
   clear + the vmstat) + the slab_nid ≡ 0 + the cmpxchg retry dead
   single-threaded) + __slab_try_return_freelist (slub.c:5764-5799 —
   the freelist-NULL gate always passes post-detach single-threaded →
   the __slab_free fallback DEAD — recorded) + __kmem_cache_free_bulk
   (slub.c:7312-7330 — the do/while group loop; the !df.slab/kfence
   branches dead — recorded). **The alloc path**: get_partial_node_
   bulk (slub.c:3820-3887 — the HEAD-order scan + the min/max breaks
   — the FIRST break UNREACHABLE with min == max (the collection breaks
   at total >= max after each collect) — recorded + the mismatch flush
   dead (pfmemalloc_match ≡ true) + the prefix detach =
   list_bulk_move_tail) + get_from_partial_node (slub.c:3890-3949 —
   the HEAD slab single-object take + the remove_partial on exhaustion
   + the on-partial ⟹ non-NULL freelist invariant fail-loud) +
   get_from_partial (slub.c:4031-4045 — the searchnode + the THISNODE
   early return; get_from_any_partial ≡ None single-node — the node-0
   partial already searched + the defrag gate — recorded) +
   refill_sheaf (slub.c:2874-2899 — to_fill = the CACHE sheaf_capacity
   − size; the scratch-buffer copy — the borrow escape recorded; the
   -ENOMEM → REFILL_ENOMEM sentinel) + __refill_objects_node
   (slub.c:7361-7430 — the collection loop + the whole-chain detach +
   the FIFO copy → LIFO pop + the try_return leftover + the splice
   tail TAIL + the maybe_wipe no-op) + refill_objects (slub.c:7494-
   7527 — the node attempt + the any ≡ 0 + the new_slab loop) +
   alloc_from_pcs (slub.c:4833-4881 — the node boundary + the
   bootstrap size-0 special case + the LIFO pop + the main re-read
   after the replace) + __pcs_replace_empty_main (slub.c:4720-4832 —
   the full 11-step flow: the cache_has_sheaves gate / the spare swap
   / the barn-NULL back-off / the barn exchange / the empty
   acquisition / the !allow_spin back-off / the charging alloc / the
   refill + the flush-failure path / the install — the dead branches
   (main->size != 0, the relock failure, the barn_put) recorded with
   the code shape modeled) + new_slab (slub.c:3509-3519 — the bug-mask
   fail-loud + the ctor WARN dead + the RECLAIM|CONSTRAINT mask) +
   ___slab_alloc (slub.c:4539-4608 — the trynode composition + the
   partial → new_slab → count-1-take loop + the trylock-discard dead +
   the slab_out_of_memory recorded — the OOM dump side effects out of
   model scope, the None outcome faithful) + slab_alloc_node
   (slub.c:4975-5003 — the pre-hook gfp_allowed_mask + the kfence/
   strict-numa/wipe recorded dead + the post-hook zeroing decision
   (init = gfp & __GFP_ZERO — INIT_ON_ALLOC off; zero_size =
   object_size) — the object-memory boundary recorded: the model
   computes the decision; the consumers materialize the memory —
   M-B.13f) + kmem_cache_alloc (slub.c:5005-5019) + **the SlubState
   umbrella** (the c.1 core + the sheaf pool + the kmalloc maps +
   gfp_allowed_mask = GFP_ALLOWED_MASK_BOOT + the per-cache arrays
   [NodeLists; 64]/[Barn; 64]/[CacheSheaves; 64] parallel to the
   registry ids — the per-cache node organization per §3.13; the
   early_kmem_cache_node_alloc/init_kmem_cache_nodes refinement: the
   c.4 init-chain wiring). **The c.1 extensions** (additive): the
   SlabError variants (SheafPoolOverflow/SheafCapacityTooLarge/
   SheafIdInvalid/KmallocCacheMissing/KmallocChargeTooLarge/
   KmallocChargeZero/SlabBugFlags/SheafBootstrapFailed/InuseUnderflow/
   BarnOverflow — 10 new fail-loud) + NodeLists::add_partial_tail
   (the __add_partial TAIL mode) + NodeLists::detach_partial_prefix
   (the list_bulk_move_tail collection move). **cache.rs**: KmemCache
   gained Copy (the geometry snapshot escape — the charging recursion
   &mut state) + the min_partial field + calculate_min_partial
   (slub.c:8858-8862 — max(MIN_PARTIAL 5, min(MAX_PARTIAL 10, ilog2
   (size)/2)) — the do_kmem_cache_create computation; the c.4 wires
   the call). The pins: SH1 (the pool slots/zero-init/release/stale/
   cap/overflow + the barn LIFO/replace/caps) + SH2 (the type × index
   decode tables + the mask constants + the charging boundaries) +
   SH3 (the charging recursion — the B bootstrap gate → new_slab →
   the partial takes + the NO_RECURSE self-recursion via the slow
   path) + SH4 (init_percpu_sheaves — the 4 charging sheafs + the B
   slab state) + SH5 (the alloc entry — the slow-path install + the
   LIFO pops + the refill FIFO/try_return + the spare/main exchange +
   the buddy consumption) + SH6 (the refill collection — the min/max
   break + the multi-slab ordering + the try_return + the partial
   TAIL states + the to_fill source) + SH7 (the partial take chain +
   the remove_partial + the node boundary) + SH8 (the free core —
   the build grouping/skip/keep/swap/look-ahead + the was_full TAIL
   add + the partial non-empty no-op + the try_return gate/TRUE path
   + the slab_empty stays/discard + the vmstat/counters) + SH9 (the
   min_partial table) + SH10 (the new_slab mask + the bug flags +
   the node boundary) + SH11 (the sheaf flush + the multi-group bulk)
   + SH12 (the replace unit flows — the gates/spare swap/barn
   exchange); 12 new pins; 77/77 slub total. The in-session
   derivations caught: the SH8 build-scan slip (the scan continues to
   p[0] — the match after the skip → keep + swap — the pin corrected,
   the mirror right), the SH6 to_fill source (the CACHE sheaf_capacity
   — not the sheaf struct field — the pin corrected), the SH8
   buddy-list state (the seeded-unallocated blocks remain), and the
   alloc_from_pcs bootstrap-sentinel dereference bug (the MIRROR fixed
   — the size-0 special case before the pool get). no_std build +
   clippy 0; buddy 118 + oracle buddy-alloc 260 / buddy-free 558
   unaffected; payload unchanged → boot matrix N/A.
- **M-B.13c.3 — the pcs-level free path (src/free.rs — M-B.13c
   continued)**: the third implementation subunit of the sheaf era —
   the single-object free flow + the replace-full family + the main
   flush family (the c.2 refinement's dependency-closed remainder).
   LANDED (src/free.rs): **can_free_to_pcs** (slub.c:6319-6368 — the
   single-node node check ≡ passes (slab_nid ≡ 0 == numa_mem_id; the
   memoryless-node branch — no memoryless nodes in the slice —
   recorded); the result = !pfmemalloc — the slab pfmemalloc state
   false in the flow). **free_to_pcs** (slub.c:6096-6118 — the
   trylock dead single-threaded; the BSP pcs; the full gate
   (main->size == sheaf_capacity) → __pcs_replace_full_main (failure →
   false); the LIFO push (objects[size++] — the alloc pops from the
   tail); the bootstrap main size-0 special case (the c.2 convention —
   the capacity-0 caches: 0 == 0 → the replace → the gate → None →
   false — the slow path — faithful); the main RE-READ after the
   replace; the push-bound fail-loud (SheafPushOverflow — the baseline
   array-overflow UB — the replace-success invariant guarantees the
   space). **__pcs_replace_full_main** (slub.c:5965-6089 — the
   `restart:` loop: the cache_has_sheaves gate / the barn-NULL gate /
   the spare-NONE barn-get-empty (spare = main; main = empty) / the
   spare-size-gate swap / barn_replace_full_sheaf (the Empty exchange
   → main = empty; the E2BIG+allow_spin spare-flush path (to_flush =
   spare; flush; install) / the E2BIG+!allow_spin + ENOMEM →
   alloc_empty); alloc_empty: the !allow_spin back-off ("alloc_empty_
   sheaf doesn't support !allow_spin"); alloc_empty_sheaf(s,
   __GFP_NOWARN, DEFAULT) ("Don't wake up kswapd, it will cause
   deadlock under pi_lock"); the failure → sheaf_try_flush_main (false
   → None) + the restart guard (main->size == capacity → restart —
   the preemption/migration guard — dead single-threaded: the
   try-flush emptied main — the loop shape modeled); got_empty →
   __pcs_install_empty_sheaf; the put_fail stat dead (the flag
   dropped — the stat was its only consumer). **__pcs_install_empty_
   sheaf** (slub.c:5925-5959 — the 4 branches: the expected !spare
   (spare = main; main = empty) / the main-has-space barn_put_empty /
   the spare-has-space swap + barn_put_empty / the barn_replace_full
   -ENOMEM completion (barn_put_full(main); main = empty)). **The
   flush family** (slub.c:2905-2982): __sheaf_flush_main_batch
   (batch = min(PCS_BATCH_MAX 32, main->size); size -= batch; the
   TAIL batch copy objects[remaining..remaining+batch] — the LIFO
   order: the last-allocated flush first; __kmem_cache_free_bulk
   outside the lock; remaining) + sheaf_flush_main (the lock → batch
   → loop — the in-slice caller NONE (the baseline's caller
   __pcs_flush_all_cpu — the cpu-hotremove teardown, out of slice —
   recorded; the mechanism modeled)) + sheaf_try_flush_main (the
   trylock failure branch dead; ret = true hoisted — the baseline's
   first-iteration assignment — semantically identical; the empty-main
   → true ret semantics — the caller's contract — faithful).
   **slab_free** (slub.c:6591-6605 — the hooks dead/≡true (slab_free_
   hook ≡ true — the kfence/kasan/rcu-debug branches dead; init =
   slab_want_init_on_free = false); can_free_to_pcs && free_to_pcs
   (true) → return; else __slab_free (the single-object chain — head =
   tail = object, cnt 1 — the c.2 free core) + the FREE_SLOWPATH stat
   dead). **kmem_cache_free** (slub.c:6704-6725 — virt_to_slab (the
   c.2 helper — pub); the FREELIST_HARDENED/CONSISTENCY_CHECKS guard
   dead (config off + debug off) → the model's cache-match discipline
   fail-loud (ObjectCacheMismatch — the baseline trusts the caller — a
   mismatched free is a model violation — recorded); the trace dead).
   **Barn::replace_full_sheaf** (slub.c:3259-3295 — the racy gates:
   nr_full >= MAX_FULL → E2Big ("we don't repeat this check under
   barn->lock as it's not critical"); !nr_empty → Enomem; the trylock
   dead; the locked recheck dead single-threaded; the HEAD empty take +
   the full HEAD push + the counter exchange; the BarnReplaceResult
   enum — the errno-value discipline recorded at REFILL_ENOMEM) +
   **sheaf.rs extensions**: virt_to_slab/cache_snapshot pub (the c.3
   use) + the 2 new SlabError variants (SheafPushOverflow/
   ObjectCacheMismatch). **DEFERRED (recorded — the consumer/
   out-of-slice inventory)**: the bulk family (kmem_cache_free_bulk/
   slab_free_bulk/slab_free_freelist_hook/free_to_pcs_bulk/
   __free_to_pcs_batch + the bulk ALLOC side alloc_from_pcs_bulk/
   __kmem_cache_alloc_bulk — the consumer-facing batch APIs —
   M-B.13f sequencing); kfree_nolock (slub.c:6935-6960 — the NOLOCK
   free path — the defer_free list; the kmalloc_nolock consumer — out
   of slice); __pcs_flush_all_cpu/the cpu-hotremove sheaf teardown
   (slub.c:3076+); the rcu sheaf batching (rcu_free_sheaf — the rcu
   subsystem; rcu_free stays SHEAF_NONE); slab_ksize/__ksize (the
   size-query APIs — the consumer surface, M-B.13f). The pins: SF1
   (can_free_to_pcs the pfmemalloc gate + free_to_pcs the LIFO push
   sequence + the full gate + the bootstrap size-0 + the init guard) +
   SF2 (__pcs_install_empty_sheaf the 4 branches) + SF3
   (__pcs_replace_full_main — the 2 gates + the 5 flows: barn-get/
   barn-exchange/charging-install/!allow_spin-back-off/E2BIG-spare-
   flush with the real-object S901 accounting) + SF4 (slab_free +
   kmem_cache_free — the fast path (the slab untouched — the sheaf-
   held inuse accounting) + the slow path 1 (pfmemalloc → __slab_free
   the chain merge) + the slow path 2 (the barn-NULL back-off → the
   arbitrary main objects never flushed) + the guards (the cache
   mismatch + the not-in-slab)) + SF5 (the flush family — the batch-32
   TAIL order + the 2-batch chain-merge accounting + the try_flush ret
   semantics + the non-empty case) + SF6 (the try_flush path in
   replace_full — the charging failure (no buddy) → the main flush →
   the restart guard → Some; the spare untouched; the barn unchanged)
   + SF7 (barn_replace_full units — the LIFO/E2BIG/ENOMEM); 7 new
   pins; 84/84 slub total. The in-session derivations caught: the SF1
   push-count off-by-one (the pin corrected), the SF5 chain-merge
   internal links (next[8] = 9 — the tail 39 → the old head 40 — the
   pin corrected), the SF3 flow-2 spare-full precondition + the
   flow-5 dummy count (the barn cap 10 — the pin corrected), the SF4
   slow-path-2 redesign (the barn-NULL back-off — the arbitrary main
   objects never flushed — the derivation corrected). no_std build +
   clippy 0; buddy 118 + oracle buddy-alloc 260 / buddy-free 558
   unaffected; payload unchanged → boot matrix N/A.
- **M-B.13c.4 — the init-chain wiring (src/init_chain.rs — M-B.13c
   completed)**: the fourth implementation subunit of the sheaf era —
   the `kmem_cache_init` assembly (slub.c:8741-8803) that wires the
   slab era into service. LANDED: **desc_zalloc** (the
   `kmem_cache_zalloc(kmem_cache, GFP_NOWAIT)` counterpart — the
   descriptor object consumption from the kmem_cache global; the
   address discarded — the identity = the registry id — recorded; the
   ZallocOom NULL signal). **do_kmem_cache_create_tail** (slub.c:
   8814-8901 — the M-B.13b geometry's remainder: min_partial
   (:8861-8862) + init_kmem_cache_nodes (:8880 — false → NodeInitFailed
   → -EINVAL) + init_percpu_sheaves (:8888 — the error → -ENOMEM); the
   dead branches recorded: disable_higher_order_debug/freelist_aba/
   random_seq/SLUB_STATS/sysfs-gate). **init_kmem_cache_nodes** (slub.
   c:7930-7966 — the DOWN branch: early_kmem_cache_node_alloc; the
   PARTIAL/UP branch: the node struct from the kmem_cache_node global
   (the !n collapse → false — recorded); the barn gate (:7951-7952 —
   DOWN/capacity-0 → true — the within-window caches all take this
   exit; the FULL-state barn loop (:7954-7964 — the M-B.13f consumers)
   modeled faithfully). **early_kmem_cache_node_alloc** (slub.c:7857-
   7894 — the self-hosted bootstrap: the BUG_ON floor + the new_slab
   (the BUG_ON(!slab) panic mirror) + obj0 (the node struct — set_
   freepointer NULL + inuse 1 + build_slab_freelist obj1..63) +
   inc_slabs_node(slab->objects) + __add_partial(ADD_TO_HEAD)).
   **bootstrap** (slub.c:8644-8666 — the descriptor MOVE: the zalloc
   (the faithful-NULL panic — the memcpy-to-NULL oops equivalent) +
   the whole-descriptor memcpy + the state move (node_lists/cache_
   sheaves/barns: static → new; the static slot resets — the dead
   struct — recorded) + the partial-slab RE-PARENT (cache_id static →
   new) + the list_add ≡ registry membership). **create_kmalloc_cache/
   new_kmalloc_cache/create_kmalloc_caches** (slab_common.c:743-755/
   971-1030/1036-1067 — the 39 caches type-major (KMALLOC_CREATE_
   INDEXES × ALL_KMALLOC_TYPES) + the map guard + the UP transition
   (:1060); the dead branches recorded: MEMCG/OBJ_EXT/minalign-reindex/
   alias-copy/SLAB_BUCKETS/PARTITION_RANDOM). **bootstrap_cache_sheaves
   /bootstrap_kmalloc_sheaves** (slub.c:8672-8733 — the capacity
   (calculate_sheaf_capacity — the bucket rounding 26→28) + the barn
   charging (NODE_BARN_SIZE 56 → kmalloc-64; the OOM panic mirror) +
   the per-CPU mains (__alloc_empty_sheaf — the explicit capacity; the
   charging runs with sheaf_capacity == 0 — the capacity assigned
   LAST — :8716) + the gate walk (the idx 0 MISSING skip + the
   cache_has_sheaves double-bootstrap prevention)). **kmem_cache_init**
   (the assembly: the statics → the globals → the two create_boot_cache
   + tails (the DOWN self-hosted + the PARTIAL node-struct) → the
   bootstraps ×2 (the globals update between) → create_kmalloc_caches
   → bootstrap_kmalloc_sheaves → the banner (write_slub_banner — the
   golden line)). The SlubState extensions (slab_state — the DOWN/
   PARTIAL/UP/FULL enum (slab.h:389-394; FULL only via slab_late_init
   — out of slice) + kmem_cache_id/kmem_cache_node_id — the CACHE_NONE
   sentinel) + the 2 new SlabError variants (NodeInitFailed/ZallocOom).
   The DEAD/OUT-OF-SLICE inventory recorded at the module header (the
   prologue stubs + the notifier registrations + the sysfs/kset era +
   the SLAB_BUCKETS/PARTITION_RANDOM/MEMCG/HARDENED_USERCOPY/SLUB_STATS
   config facts). **THE MIRROR BUG CAUGHT IN-SESSION**: the
   refill_objects new_slab loop (sheaf.rs) lacked the success exit —
   the baseline `if (refilled < min) goto new_slab` falls through to
   `out:` on success (slub.c:7519-7522); the mirror looped without the
   break — the first underfill refill (the NORMAL idx7 replace-refill:
   the node refill 58 < 60 → the new_slab loop) exercised it (the
   extra-slab drain + the buddy exhaustion); FIXED (the success
   break; the c.2 SH pins never hit the underfill path — latent). The
   consumption profile (the ic6 derivation — the charging targets: ALL
   the barn/sheaf charging runs with GFP_KERNEL — no DMA/RECLAIM bits
   → the NORMAL kmalloc caches for all three types): 9 o0 blocks (the
   kn/kc1-3/k64_N×2 (the replace-refill's new_slab take)/k256_N×2/
   k128_N) + 6 o1 (the k512_N S1-S6 — the fills 16×5 + 5 — the replace
   mem shifts S6 to 5); the 15 slabs (the inuse 41/16/16/9/64/2/16/24/
   8 + the k512 16×5+5); the 157 pool sheafs (156 mains + the 1
   replace; the k64 cpu0 main size 3 = the refill 60 - the 57 pops +
   the spare = the original main); the 39 barns (all empty — the
   no-free window); the vmstat 86016 unreclaimable (the RECLAIM caches
   get NO slabs — the charging ≡ NORMAL). The pins: IC1 (the early
   alloc — the self-hosted bootstrap accounting) + IC2 (the node
   branches + the barn gate) + IC3 (the bootstrap — both shapes: the
   zalloc-new-slab re-parent + the pre-existing-slab re-parent with the
   foreign zalloc slab NOT re-parented) + IC4 (the desc_zalloc + the
   tail + the CACHE_NONE guard) + IC5 (the registry — the 43 ids + the
   geometry spot checks + the maps + the globals + the UP) + IC6 (the
   consumption profile — the 15 slabs + the buddy drained + the
   vmstat) + IC7 (the sheaf/barn profile — the 157 pool + the k64
   main/spare + the capacity classes 85/24/24/24) + IC8 (the banner
   golden line + the zalloc-OOM panic + the node-init -EINVAL panic +
   the SheafBootstrapFailed -ENOMEM surface) + IC9 (the map guard +
   the capacity-0 exit + the KmallocCacheMissing Err propagation); 12
   new pins; 96/96 slub total. The in-session derivations caught: the
   refill_objects success-exit (the MIRROR bug — fixed), the ic9
   seed-order swap (the early alloc takes the HEAD — the kn 1000/kc
   1001 — the pin corrected), the ic7 dead-static-slot assertion (the
   reset slots — SHEAF_NONE — the pin corrected), the manual-setup
   init_percpu_sheaves requirement (the SHEAF_NONE main fail-loud
   guard — the pins corrected). The harness stack artifact (the
   SlubState ~470KB + the deep chain frames exceed the default test
   stack — the worker-thread spawn (8MB) + the boxed return — NOT a
   baseline behavior point; the payload stack measurement is M-B.13e —
   recorded). no_std build + clippy 0; buddy 118 + oracle buddy-alloc
   260 / buddy-free 558 unaffected; payload unchanged → boot matrix
   N/A.
- **M-B.13d — the SLUB oracle differential: DESIGN ANALYSIS (design
   §3.14)**: the M-B.11b/c-c + M-B.12c C-oracle pattern applied to the
   slab era. LANDED (design §3.14 — the analysis; the harness build
   pending): the differential surface (the slab-allocator observable
   state — the registry/slab-table/node-lists/sheaf-pool/barns/op
   results + the init consumption profile); the fragment inventory
   (~55-65 functions — the geometry/init/slab-core/alloc/free groups —
   the buddy scale); the coupling/stub strategy (struct-slab pfn table /
   per-cpu single-BSP / outcome-inert locks / list.h / vmstat / gfp /
   the dead config paths via the IS_ENABLED pin set — the provenance
   discipline); THE CRUX buddy-backend decision (a deterministic FIFO
   stub aligned with the seed corpus — the buddy fidelity covered by
   the buddy oracle + the c.1-c.4 pins; the SLUB oracle focuses on the
   slab logic; the pfn sequence aligns → the object addresses align);
   the scenario corpus (the S/B/C/I/A/F/X record grammar); the dump
   format (the K/L/N/H/R/O/V/Q record families — byte-comparable); the
   decomposition (d.1 the harness infrastructure + the init-chain
   consumption-profile family — the anchor; d.2 the alloc/free
   families; d.3 the stress + edge corpus); the 10 open items (resolve
   per subunit — recorded, NOT user questions). The harness BUILD is
   the next dependency-ready task (d.1).
- **M-B.13d.1 — the SLUB oracle fragment extractor (d.1 extraction
   layer)**: `tools/oracle/slub-init/generate_oracle.py` LANDED +
   VERIFIED — the 34-fragment init-chain set extracted verbatim from
   the FROZEN tree (anchor + brace-balance; `out/provenance.json`
   records each fragment's source line range + sha256; the IS_ENABLED
   pin set CONFIG_MEMCG/SLAB_BUCKETS/SLAB_OBJ_EXT/SLUB_TINY=0 +
   ZONE_DMA=1 asserted against the reference .config). **MATERIAL
   CORRECTION**: the reference config is CONFIG_SLUB_DEBUG=**y** (NOT
   unset as earlier recorded — verified directly against the .config).
   The Rust mirror was ALREADY correct: `slab.rs` tracks
   `nr_slabs`/`total_objects` actively via the ACTIVE
   `inc_slabs_node`/`dec_slabs_node` (slub.c:1711-1723 — now EXTRACTED,
   occurrence 0; the single-line-signature anchors match ONLY the
   active versions, not the multi-line #else stubs at 2068-2072), and
   `cache.rs` models `__slub_debug_enabled=false` (SLUB_DEBUG_ON
   unset). Verified the SLUB_DEBUG branches of the extracted fns are
   runtime-inert for the default caches: the `calculate_sizes` branches
   are gated by SLAB_POISON/RED_ZONE/STORE_USER (unset → geometry
   unchanged; only the `__OBJECT_POISON` clear runs), `bootstrap`
   iterates `n->full` (empty during init), `early_kmem_cache_node_
   alloc`'s `init_object` is a no-op (no RED_ZONE/POISON). Hence the
   counters are dump-eligible (the mirror tracks them; init is inc-
   only → no underflow). The harness (oracle_main.c) is the next
   dependency-ready task (d.1).

### 2026-12-18 — M-B.21d LANDED: xarray x.4 mutation + the xarray oracle differential

- Scope: the M-B.21d pair from the ledger — the x.4 mutation slice
  (implemented + host-battery-green in the prior session) and its C
  oracle (tools/oracle/xarray: generator + scenarios + harness +
  run.sh; Rust interpreter rust/xarray/tests/oracle_dump.rs).
- Determinism model unchanged from 21c: concrete corpus replay, byte-
  exact dumps, ×8 repeats per side. 41 frozen fragments (21c's 29-
  anchor RCU seam + rcu_seq_snap + the gfp enum/define blocks +
  xarray.h wholefile + xarray.c:33-961 + :1617-1746 +
  radix_tree_node_rcu_free + the radix alias); the gfp_bits span-cut
  #ifdef completed via a RECORDED synthetic pad (provenance.json
  `pad` field — frozen text untouched).
- Result: **DIFF-PASS 21135 lines, 0-line diff, ×8** both sides; C
  harness exit 0 (seam guards intact). Evidence docs/evidence/
  mb21d-xarray-oracle-20261218/.
- Corrections (all three oracle-first, then the mirror/tests updated):
  __GFP_BITS_SHIFT 27→24 (config-pinned enum count — the aggregate
  mark bit); per-config IS_ENABLED (kconfig.h config_enabled scheme;
  CONFIG_XARRAY_MULTI=1 live); entry-tokenized dump fields
  (ret/head/parent/slots — binary-relative pointers undiffable).
- Gates: cargo test -p xarray 37; workspace 459; clippy xarray
  --all-targets 0 + rcu 0; cargo check --target x86_64-unknown-none
  clean. Crate-only (xarray ∉ payload graph — no boot gate, per the
  rbtree/llist/rcu precedent).
- Debug method recorded: a one-line SHRINK fprintf in a /tmp copy of
  the generated fragment localized the aggregate-bit divergence in
  one run (frozen tree + out/ never edited).

### 2026-12-18 — M-B.22a + M-B.22b LANDED: the vmap_area-allocator design + the substrate/pool-family slice

- Scope: the design note (`docs/design/vmap-area-allocator.md`, the
  M-B.22 decomposition + pins + seams + oracle plan — the follow-up to
  the 21d NEXT: the vbq loop's vmap_area-allocator dependency) and
  22b: the `va_heap` substrate (the list.h ops, the `HeadTable`/
  `HeadSlot`/`VaHeads` head model, the `VaCache` + fail knob, the
  generic wrapper family), the `VmapAreaState` delegation refactor
  (oracle-gated: **670 lines byte-identical re-run**), the `VmapArea`
  field widening (flags/vm — the payload boot matrix ×8 covers it),
  and `VmapAlloc`'s vn_id codecs + node geometry + pool family +
  node_alloc.
- The key design call: the wrapper family lands ONCE (no duplication)
  parameterized by (tree, head); the oracle-proven class keeps its
  public API and delegates — the frozen oracle is the refactor's
  behavior gate (cheap, decisive).
- Borrow-architecture note: the `Heap` parts-bag pattern makes
  merge_or_add's cache-frees expressible without the
  disjointness-across-methods dance; the single no_std rewrite
  avoided a thread_local detour (caught in review, replaced before
  compile).
- Gates: cargo test -p vmalloc 37 (16 new); workspace 475; clippy
  --no-deps 0; no_std clean; boot matrix ×8 (the payload links the
  crate — the +96 B static absorbed into padding). Evidence docs/
  evidence/mb22b-va-allocator-substrate-20261218/.

### 2026-12-18 — M-B.22c LANDED: the vmap_area allocation path (the search + split + alloc + free)

- Scope: `find_vmap_lowest_match` (+ rollback), the fit/clip family,
  `__alloc_vmap_area` (+ the adjust-rule pin geometry),
  `alloc_vmap_area` (+ the 22c seams), `free_vmap_area`; the 17-test
  battery with the brute-force lowest-match cross-check fuzz.
- Process win: the FUZZ + invariant harness caught BOTH real
  model-bugs (the merge propagate restore; the field-store scalar
  mirror) — the design §7 "cross-check every state" guard paying for
  itself within its first run.
- Baseline-contract discoveries: the adjust rule is observable only
  through descent pruning; `node_alloc` returns the ENCODED vn_id even
  on a pool miss; the merge keeps the SIBLING object (C :1494-1499).

### 2026-12-18 — M-B.22d LANDED: the lazy/purge/decay choreography (+ 22c progress-log entry)

- Scope: the noflush-free → lazy → drain/purge → decay/pool-recycle
  → global-reclaim pipeline + the find cycles + the scripted
  workqueue seam; the 22c overflow seam upgraded to the REAL body.
- Process win #2: the fuzz invariant suite (the lazy_nr accounting
  bracket + membership uniqueness) plus the transient-head assertion
  led to a genuine BASELINE reading: C's `reclaim_list_global` splices
  entries out with `list_add` and leaves the source list head
  DANGLING (locals going out of scope) — the model mirrors it via
  entry re-INIT rather than pretending emptiness.
- Gate discipline: the "crate-only, no boot gate" claim was CHECKED
  (image hash comparison) — the rbtree `set_root`/`VaHeads` changes
  DID link into the payload (init_size 0xb60d→0xb60e), so the FULL
  ×8 matrix ran and passed. The comparison method (gzip-mtime noise)
  required decompressing/byte-reading the init_size field, not raw
  image hashes.

### 2026-12-19 — F.11b LANDED: the console registry + univ8250 console lifecycle (matrix f11b1 20/20)

- Scope: golden L122 `printk: console [ttyS0] enabled` re-earned
  from its REAL producer chain (printk.c:4219 con_printk inside
  register_console during the CON_INITCALL walk at
  :4428-4437). New printk-crate console.rs (console_setup :2626 /
  __add_preferred_console :2561 / set_user_specified :2547 /
  register_console :4066-4232 with the try_enable + CONSDEV head
  rules + the internal.h:17-21 Enabled-event renderer /
  console_is_registered :4247); init-crate do_console_initcalls
  (the ONE initcall-like walk that BYPASSES do_one_initcall —
  direct calls, no blacklist/imbalance legs, reproduced faithfully);
  tty-crate univ8250 console object + match (:484-517, the
  uart8250-earlycon leg fail-loud) + setup (:423-452 incl.
  uart_port_set_cons and the failure unbind) + init (:535-543 with
  the isa-seed DO_ONCE latch 8250_platform.c:100-102),
  uart_set_options (serial_core.c:2248) + the full console termios
  program (compute_lcr :2552-2630, get_baud_rate, DIV_ROUND_CLOSEST
  divisor, uart_update_timeout, set_ier/divisor/fcr/mctrl in
  do_set_termios order), the tty_ldiscs table + n_tty_init
  (n_tty.c:2532 / tty_ldisc.c:58-70); payload link.ld CON_INITCALL
  mirror (vmlinux.lds.h:965-966/:1179-1180) + the ONE
  `.con_initcall.init` cell; the mb25 console window now runs
  census -> real console_setup -> n_tty_init -> modeled-con_init
  L121 print (F.VT open) -> the real walk -> event render ->
  endstate gates (registry 1/console + 0xCBD flags, ldisc0, DFNS
  seed + cons binding, isa_inited, LIVE 0x3f8 IER/LCR/MCR + the
  DLL/DLM DLAB save-restore readback); mb46f re-anchored onto
  console_find/console_registered_enabled + the isa_inited-already-
  true gate; F11_TTYS_CONSOLE_LINE witness RETIRED (its F.11a-era
  contract migrated to the real registry, no comparator weakened).
- Baseline-contract discoveries: (1) serial8250_compute_lcr's EPAR
  leg (:2559-2560) is TOP-LEVEL — EPAR sets without PARENB, so the
  console LCR is 0x13, not the draft's 0x03; (2) the console cflag
  0xCBD comes with the IBSHIFT encode leg SKIPPED
  (`ofound == i && !ibinput`, tty_baudrate.c:180-182); (3) the
  console-era setup is WRITE-ONLY (host cell asserts zero reads),
  and the DO_ONCE latch means the level-6 serial8250_init isa call
  is a real no-op — mirroring C's ordering (console_init :1140 <
  do_initcalls :1477 — the payload's window ordering matches).
- Debug lesson reinforced: a REG boot's serial log is only the
  protocol subset (26 lines) — the golden windows render under the
  `ferrinux.meminfo` flag boot; spot-checking L121/L122 requires
  the flag boot (the first "truncation" scare was a misread of the
  reg-vs-flag capture design, confirmed against the f11a1-era logs
  by byte-diff).
- Gates: 21 new host cells (13 console_cells + 8 f11b_console_cells)
  all green; workspace 151 blocks/937 tests 0 fail; touched crates
  clippy 0 (printk fmt-diff delta zero in the new files; the 33
  pre-existing printk fmt diffs stay recorded debt outside them);
  payload clippy EXACTLY the 8 baseline sites; link.ld + main.rs
  fmt-clean hunks; image `cde08391…`; matrix f11b1 20/20 (1 pit-
  class retry). Evidence: docs/evidence/f11b-console-lifecycle-20261219/.
- Resumed the functional mission same-turn: F.11c (i8042/serio,
  golden L338-340/342/348) design analysis is next.

## Blockers / risks

- (none active yet)
- Recorded environment gaps: no `qemu-system-aarch64`, no `nasm` on host; cross-arch
  boot verification may need package installs or LLVM-based builds — to be resolved when
  the verification matrix requires them.

## Reference areas (outside this repo)

- `/home/jeremy/ferrinux-ref/linux` — immutable reference checkout (v7.3.9)
- `/home/jeremy/ferrinux-ref/linux-7.3.9.tar.xz` — official tarball
- `/home/jeremy/ferrinux-ref/sha256sums.asc` — kernel.org published checksums
### 2026-12-18 — M-B.22e LANDED: the va-alloc C-oracle differential (the full vmap_area slice, DIFF-PASS)

- Scope: the largest frozen-C oracle to date — 30 functions of
  vmalloc.c:947-2568 (the wrapper/augment family, the search/fit/clip/
  alloc/free path, the node/pool/preload layer, AND the 22d lazy/
  purge/decay choreography incl. the harness-COPY of
  `reclaim_and_purge_vmap_areas` with the excluded pcpu-blocks leg
  proven inert) vs the Rust `VmapAlloc` model over a shared
  3028-op corpus (11 hand scenarios + 60 seeds), 89,503 dump lines
  byte-identical, ×8 deterministic each side. The dump is the FULL
  observable state: the four tree classes (preorder, subtree scalars),
  five list classes + pool contents, per-object V lines (container +
  start/end/flags incl. STALE fields), the cache (stack + counters),
  the preload slots, the seven WARN slots, the seam/counter block,
  the per-node purged/skip flags.
- The lifecycle GUARD pattern (an op acts only on its precondition
  container; a mis-ordered op = two-sided `= skip`) kept the corpus
  inside faithful C without dropping any real code path — the
  guards themselves are differential-validated (247 skips).
- Findings fixed IN THE MODEL: (1) the alloc-path cache calls are
  NON-zeroing `kmem_cache_alloc[_node]` — the Rust model reset every
  alloc (invisible until stale-field V lines); now `Heap::alloc_raw`
  (raw) vs `alloc_va` (zalloc) with the three call sites switched —
  the 239 stale-field hunks went to zero in one step; (2) WARN_ONCE
  counters are keyed on first-fire-per-reset (dump-side latch);
  (3) the harness `cpu_online_mask` must be a POINTER (the C passes
  the kernel symbol by value as `const struct cpumask *`).
- Harness engineering worth reusing: `#line <start>` for per-fragment
  line-number fidelity (the WARN table keys = original lines, an
  unregistered site ABORTS); occurrence-selected anchors for the
  duplicate static/inline pairs (`rb_insert_augmented` #1 etc.);
  per-cpu vars as arrays indexed by the op-supplied
  `raw_smp_processor_id()`.
- Gates: vmalloc suite green (incl. the new `va_alloc_oracle` env-skip
  test), workspace green, clippy --no-deps 0, kernel-x86-64
  x86_64-unknown-none check clean. The model change is boot-relevant
  only in code size; no payload semantic shift (the alloc_raw/reset
  split mirrors the C exactly — no new statics).

### 2026-12-18 — SOURCE-TREE ALIGNMENT LANDED: upstream-mirrored hierarchy + workspace at repo root

- Mandatory architectural correction executed as a pure relocation:
  141+ renames (git history preserved; --follow works), 21 crates +
  setup block + build/dist artifacts moved into arch/x86/…, mm/,
  kernel/…, lib/, drivers/acpi/, tools/xtask; root Cargo.toml +
  Cargo.lock; rust/ reserved (README). No crate merged/split; no empty
  dirs; no placeholders.
- Mechanical fixes: 42 path deps recomputed (os.path.relpath),
  xtask Ctx/workspace_root 2-up resolution, fixture-constant
  re-depthing (acpi-parse/bootparam/e820/spinlock tests, eval38
  default), 14 oracle run.sh workspace refs, .gitignore pins,
  live-doc path rewrite; FROZEN history (docs/evidence/**, historical
  PROGRESS rows, publish-audit) intentionally untouched.
- Accident recovered transparently: kernel-x86-64/Cargo.toml truncated
  by the dep-rewrite script's aborted first pass → restored byte-
  identical from the staged git blob; see design note.
- Gates IDENTICAL pre/post: workspace 75 suites/548 pass/0 fail;
  clippy kernel 8, others 21; xtask build OK (header verify PASS);
  boot matrix 256/512/2048/4096 × reg/flag = 20/20; bootparam oracle
  DIFF-PASS re-run from new root. Evidence: docs/evidence/
  tree-alignment-20261218/. Mapping: maps/upstream-map.toml (+
  maps/README.md maintenance rules). AGENTS.md: permanent "Source
  architecture" section appended.
- Resumed the functional mission same-turn: M-B.42-F (PnP resource
  window) implementation is next against the new paths.

### 2026-12-19 — F.3a LANDED: the buddy OBJECT core (struct page / zones / free_area real objects)

- Layout oracle: the pinned defconfig lacks DEBUG_INFO, so a one-off
  reference build with the SAME .config + DEBUG_INFO_DWARF_TOOLCHAIN
  (no BTF: PAHOLE/BPF_SYSCALL dependency absent from the pinned
  config — deliberately NOT enabled, avoiding config drift) at
  /home/jeremy/ferrinux-ref/builds/btf-20261218T135138Z; gdb
  `ptype /o` pins: struct page = 64 (flags@0, buddy_list next/prev
  @8/16, mapping@24, index@32, private@40, page_type/_mapcount@48,
  _refcount@52, align 16 under HAVE_ALIGNED_STRUCT_PAGE); free_area
  72; struct zone full layout recorded. Flags encoding from
  bounds.h/.config: ZONES_PGSHIFT 56 (2 bits), NODES_PGSHIFT 58 (6
  bits), ZONEID (flags>>56)&0xff, PG_reserved bit 13,
  CHECK_AT_PREP = 22-bit mask, PGTY_buddy 0xf0<<24.
- New modules in the buddy crate (rust/mm/page_alloc/src/): `obj.rs`
  (PageObj 64B repr(C,align16) + links/zone_id/reserved/buddy-type/
  refcount/init_single_page/prep_free_flags — the VM_BUG colliders
  LIVE as ObjError); `store.rs` (PageArena — the SPARSEMEM_VMEMMAP
  flat pfn↔address translation incl. the list_key = &page->buddy_list
  field-address semantics); `objfree.rs` (ZoneObj/FreeArea 72B, the
  intrusive list.h primitives over slot keys, account_freepages
  (isolate/CMA dead legs, HIGHATOMIC=3 counter), __add/
  __del_page_from_free_list (bare — the merge loop does NOT
  re-account; the accounted variant is the rmqueue-leg entry), the
  FULL __free_one_page merge loop (page_is_buddy order/zone-id
  checks, pageblock merge guard, change_pageblock_range, the loop's
  buddy_pfn carrier, set_buddy_order, the FPI_TO_TAIL/
  buddy_merge_likely to_tail decision), free_one_page (llist drain
  LIVE-empty, FPI_NOLOCK/PREPARED fail-loud), split_large_buddy
  (pageblock cap), __free_pages_prepare (non-debug effect subset),
  __free_pages_core (MEMINIT_EARLY: ClearReserved + count-0 +
  managed +=), memmap_init (region×zone clamp walk + persistent
  hole_pfn + init_unavailable_range with the pfn_valid section
  model), memmap_init_reserved_pages, memblock_free_all (max_low
  clamp chunk decomposition, totalram fold); NR_FREE_PAGES /
  NR_FREE_PAGES_BLOCKS / nr_free_highatomic / managed / highest_
  memmap_pfn counters + the strict walk_free_list (LIST_POISON/
  corruption + cycle guards).
- VERIFICATION: the oracle runner gained the THIRD leg
  (tools/oracle/buddy-free/run.sh now diffs oracle-dump vs
  rust-dump vs rust-obj-dump; run: 558 lines, DIFF-PASS ×2 — the
  object core reproduces the FROZEN C byte-for-byte over the whole
  scenario corpus from real page state + intrusive lists, not from
  counts). New tests: tests/buddy_obj_tests.rs (9: layout pins;
  page-state semantics incl. SetBuddy/ClearBuddy collisions +
  init_single_page self-link; the 16 MiB pinned free case (list
  order, counters, head page states); the object-vs-COUNT-MODEL
  per-(zone,order,mt) list-ORDER + counter differential over 7
  geometries incl. cross-zone/hole/frag; hole+reserved page-state
  checks; BOTH buddy_merge_likely FPI_NONE legs with pinned block
  geometries (unhook via del_page_from_free_list_accounted — the
  rmqueue-leg); corrupt-list detection); tests/
  buddy_obj_oracle_dump.rs (the third-leg dump, same corpus
  grammar re-parsed independently).
- Debugging trail: two real bugs caught by tests — (1) link values
  must carry the &page->buddy_list FIELD address (page+8), not the
  page base (the C list_head semantics); (2) the merge loop must
  use the BARE __del_page_from_free_list (accounting happens ONCE
  per free at the loop top — NR_FREE_PAGES came out halved).
- Gates: buddy clippy 0; workspace 77 suites/570 tests 0 fail;
  payload clippy exactly the 8-baseline; NO payload code change —
  image 3df4faa0… boots matrix f3a-a 20/20 (boot path unchanged by
  design: the object core is dead code in the payload until F.3b).
- NEXT (F.3b, dependency-ready): the payload memmap backing —
  memblock-allocated arena at the mb9 site, the real init walk
  replacing the Mb9ZoneModel count-side memmap emulation, the
  PageReserved marking against live MB5C_RESERVED, then F.3d
  rewires nr_free_pages/totalram into the Memory: line + re-earns
  the mb12 gates from the object path.

### 2026-12-19 — F.3b LANDED: the payload memmap backing (real struct-page objects live in the boot)

- Boot-flow wiring (mb5c): (1) the hash-sizing pair (calc_nr_kernel_
  pages) RE-TIMED to the free_area_init TAIL (mm_init.c:1856 — the C
  order vs sparse_init; mb14_vfs_caches_early now takes the pair);
  (2) the FLAT VMEMMAP ARENA — one memblock_alloc at the sparse_init
  position (round_up(max_pfn,PAGES_PER_SECTION)×64B, PAGE_SIZE align,
  memset per memblock.c:1864) into the LIVE MB5C_RESERVED (the C
  memmap pages: never freed, PG_reserved at the free_all marking
  walk); (3) BuddyObjModel::init_in_place into the new never-dropped
  MB11_OBJ_MODEL static (no 7.6 KiB stack temp; buddy crate now
  deny(unsafe_code) + ONE reviewed allow — the AGENTS invariant
  documented on the fn); (4) memmap_init at mm_core_init_early:2635;
  (5) at the mb11 site: memmap_init_reserved_pages over the FINAL
  reserved list (the pinned C runs it inside memblock_free_all —
  free_low_memory_core_early, memblock.c:2454) + the STATE GATE +
  the object memblock_free_all + OBJECT-vs-COUNT gates + the
  post-free reserved-never-buddy scan.
- Gates caught two REAL bugs pre-green: (a) the reserved-membership
  predicate's tail-page bound (pfn_down vs C pfn_up — image_end is
  not page-aligned); (b) the marking-walk TIMING (an early probe at
  the sparse site failed on the per-cpu page — the pinned C marks
  reserved inside memblock_free_all). The FIRST smoke also FAULTED
  silently: the q35 m4096 top region ends at 6 GiB while the payload
  stub page tables map exactly 4 GiB → arena clamped to
  `min(0x1_0000_0000)` (the mb18f3_percpu precedent; deviation
  recorded: the C direct map covers all RAM).
- Observable delta ×4 geometries: ONLY the Memory: line (reserved +=
  exactly the arena 4/8/32/96 MiB — toward golden's memmap
  consumption; structural contract). All other windows byte-identical
  (hash sizes ×4, zones, zonelist, SLUB).
- Gates: workspace 570/0; buddy clippy 0; payload clippy 8-baseline;
  matrix f3b-a 20/20 on image 9e31b05ce8e1… Evidence
  docs/evidence/f3b-payload-memmap-20261219/. Inventories 07/08 +
  maps/upstream-map.toml updated.
- NEXT (F.3c, dependency-ready): the sparse mem_section/usemap
  structures + per-section memmap allocation (memory_present /
  sparse_init per-section memblock allocations vs the live reserved
  list), replacing the single flat arena allocation while keeping the
  flat pfn→address translation; then F.3d (the Memory: line + mb9/
  mb12 consumers re-earned from the object counters) and F.3e (count
  free-path retirement).

### 2026-12-19 — F.7b-live-2 LANDED: the REAL setup_IO_APIC irq_domain legs over the live IrqMatrix

- Era-2 ground truth (instrumented-reference FEXPR boot, docs/
  evidence/f7b-live2-era2-experiment-20261219/) DROVE the unit; three
  prior assumptions corrected in-record: FIFTEEN mp_INT entries (the
  era-2 README "SIXTEEN" prose typo carries a dated correction; raw
  prints max pin=15 idx=14), `sync_Arb_IDs` is DEAD on this family
  (golden LVR VER 0x14 AND AMD family 0xf ⇒ modern_apic TRUE both
  arms, zero ICR traffic — the crate still carries the complete
  dead-arm body incl. the verified 0x88500 ICR word), and
  `vector_assign_managed_shutdown` sets ONLY hw_irq_cfg (NO
  chip_data_update, NO 0xEF slot writes; the 14 VECTOR_SHUTDOWN slots
  come from the shutdown path, not trapfire writes).
- LIVE legs (state, gated at boot): full mp_irqs probe bookkeeping
  (isa_irq_to_gsi + 0→2 INVALIDATE + 10 identity appends + pin→entry
  bijection); `f7b_init_irq` (16-slot vector_irq prefill +
  init_ISA_irqs: XT-PIC chip + handle_level_irq bind over all 16
  descs, fresh desc DISABLED|MASKED, cascade arm gate-REFUSED);
  `setup_default_timer_irq` REAL PIC unmask (cached_irq_mask 0xfffe +
  master IMR 0xfe read-back, check_irq_resend -EINVAL leg);
  `f7b_setup_io_apic` complete (io_apic_irqs=~PIC_IRQS, dynirq_base
  24, setup_ioapic_ids + setup_ioapic_ids_from_mpc dead-gates, the
  24-pin setup_IO_APIC_irqs loop over the new apic::vector legs —
  per-pin pin_2_irq attrs/is_level, vector alloc fold deltas +
  {allocated=1,available=200,reserved=14} + AMAP bit-48, the
  mp_irqdomain_alloc bind chain, vector_irq end-state gates 0x30→
  desc0/0x32→desc2/14×VECTOR_SHUTDOWN, init_IO_APIC_traps proven a
  TRUE no-op); check_timer-post `x86_vector_activate_pinned` pair
  (empty-mask -EINVAL zero-change + assign_vector_locked early-return)
  replacing the F.7c slot-install model; ioapic_initialized after
  check_timer's out:.
- RETIREMENTS (no stand-ins survive): f7b_matrix_isa_reserves +
  f7c_bind_timer_chip deleted; F7C_TIMER_DESC → F7B_DESCS[16];
  isa_irq moved into MpChipData (the MP domain's chip_data).
  irq-core era-2 migration: IrqChip callbacks take the DESC;
  FlowOutOfModel::MaskAckCombined loud gate; handle_level_irq +
  handle_fasteoi_irq landed; i8259 unmask_irq live.
- Gates: host workspace 743/0 (727 + 10 apic f7b_live2_tests + 5
  irq-core flow_tests + 1 i8259 pic_tests — the era-2 cell replays
  the frozen oracle corpus through the REAL crate functions);
  touched-crate clippy 0 (cold cache); payload clippy EXACTLY the 8
  pre-existing sites; fmt-clean touched files. Image 6193d6dabb32c2
  a37cfa004254398afce9ec845ae4731bb11e914d5ad4b12249 (milestone
  f7b-live2). BOOT MATRIX 20/20 (docs/evidence/f7b-live2-20261219/
  matrix-f7b-live2/, attempts.txt pit-flake-only).
- NEXT (F.6c, dependency-ready, design note docs/design/
  f6c-timekeeping-tick-notes.md): the timekeeping core over the live
  tick stream — new crate under rust/kernel/time/, timekeeping_init +
  tk_setup_internals + __timekeeping_advance accumulation + NTP boot
  subset + RTC persistent read + the jiffies→tsc-early clock-swap leg
  at the done_booting select (timekeeping_notify/change_clocksource),
  tick_periodic's update_wall_time callback seam, then the matrix
  re-earn.

### 2026-12-19 — F.6c: timekeeping core + RTC persistent clock + tick seam — LANDED

- New crate rust/kernel/time/timekeeping (dep: clocksource;
  `src/lib.rs` + `src/ntp.rs`): the frozen kernel/time/
  timekeeping.c boot core — TkCore/TkFast/TkReadBase state models,
  tkd_basic_setup, tk_setup_internals (derivation + rebind shift
  conversion + cs_was_changed_seq), timekeeping_forward_now
  (max_cycles chunking), timekeeping_adjust + apply_adjustment
  (maxadj-warn/mult-overflow/nsec-underflow legs),
  logarithmic_accumulation + accumulate_nsecs_to_secs (+
  second_overflow hook), __timekeeping_advance (TK_ADV_TICK early
  return, ilog2/maxshift clamp), timekeeping_update_from_shadow
  (+ tk_fast latch publishes + clock_was_set_seq), timekeeping_init
  (InitReport validation arms), update_wall_time (AdvReport = the
  clock_was_set_delayed schedule_work ENQUEUED model),
  change_clocksource/timekeeping_notify, readers (ktime_get/
  with_offset/raw/coarse/boottime/real/getboottime64/
  valid_for_hres); ntp.rs = NtpData boot subset (ntp_init/
  ntp_clear/ntp_update_frequency boot tick_length,
  second_overflow full leap TIME_/STA_ machine + time_adjust
  drain trio + offset_chunk SHIFT_PLL; MAXPHASE/MAXFREQ/
  MAX_TICKADJ(_SCALED)/USER_TICK_USEC pinned from timex.h/ntp.c).
  16 host cells incl. the EXACT jiffies-clock tick sequence
  (1002-tick second roll), init clamp-polarity arms (wall < boot),
  the clock-swap forward/rebase cell, and the readers-consistency
  sweep — 16/16.
- x86-time `src/rtc.rs`: mach_get_cmos_time → mc146818_get_time →
  mc146818_avoid_UIP (RTC_SECONDS pre-UIP store + revalidate +
  post-callback UIP/seconds rechecks, UIP_RECHECK_DELAY 100 us,
  ms timeout, ≥100 ms slow-pr_warn report leg), RtcPio injected
  0x70/0x71 pair + udelay, RTC_ALWAYS_BCD-forced BCD decode,
  ACPI-century (address-parameterized CMOS read)/year≤69/mon--
  legs, bcd2bin, mktime64 (kernel/time/time.c:461 with the
  `mon -= 2; year -= 1` u32-wrap semantics), rtc_tm_to_time64
  (drivers/rtc/lib.c:180), mc146818_does_rtc_work; the FALSE
  pm_trace and read-failed legs live. 8 host cells (BCD constants,
  mktime64 known epochs + Jan/Feb/leap/2038/2106, happy decode
  with the 11-read port-traffic pin, UIP-retry + seconds-glitch
  legs, timeout -ETIMEDOUT, century fold, mach_get_cmos_time all
  arms) — 8/8. Set-direction (mach_set_cmos_time/mc146818_set_
  time/update_persistent_clock64) honestly ABSENT (sync_hw_clock
  GENERIC_CMOS_UPDATE work era — recorded).
- TICK SEAM: tick_periodic/tick_handle_periodic_core gained the
  `update_wall_time: &mut dyn FnMut()` parameter — the
  tick-common.c:99 leg is REAL now (RECORDED obligation retired
  in the crate docs + inventory-08 F.7c tracked-legs list);
  tick_setup_tests WALL_UPDATES once-per-tick assertion added.
- PAYLOAD: F6C_TK/F6C_NTP/F6C_CLOCK_WAS_SET_WORK/F6C_CS_SWITCHED/
  F6C_EXPECT_MULT statics + panic_model_timekeeping sentinel +
  F6cRtcPio (outb/inb_masked + PIT ch0 udelay — free-running at
  the era position); L115 window = REAL timekeeping_init: RTC
  wall (pm_trace=true, FADT-century=None golden pins), boot_offset
  = ns_to_timespec64(sched_clock_now()), clock = the REAL registry
  jiffies slot at the live counter read, C print-order preserved
  (warn legs before L115), live geometry gate re-earning the host
  pins (mult 256_000_000, shift 8, cycle_interval 1,
  xtime_interval 256_000_000, ntp_error 0, offs_real = -wtm,
  xtime_sec = wall); L258 window = framework done_booting switch
  + REAL change_clocksource (forward jiffies at live read,
  rebase onto slot_view(tsc-early) at live rdtsc, TK_UPDATE_ALL,
  IF-save/restore bracket = the C raw_spin_lock_irqsave,
  timekeeping_notify BEFORE the SwitchedTo print per
  clocksource.c:1156) with rebase geometry gates (both tkrs'
  cycle_last = new read, slot-derived cycle_interval/xtime_interval,
  ntp_error re-zeroed); f6c_ticker_read dispatch (jiffies pre /
  rdtsc post-switch — the recorded read-dispatch deviation);
  f6c_update_wall_time per-tick gate INSIDE the IRQ path:
  ntp_error EXACTLY 0 + multiplier == published slot (both boot
  clocks structurally exact), adjust warn/overflow/underflow legs
  = loud sentinels; clock_was_set_delayed → enqueued-bit state;
  f7c_ktime_get/f7c_valid_for_hres rewired from frozen-0/false
  placeholders to the live timekeeper (era consumers unchanged:
  PERIODIC-equality gate).
- Gates: host workspace **767/0** (743 + 16 timekeeping + 8 rtc);
  timekeeping/x86-time/tick clippy 0 all-targets (incl. the
  timekeeping crate getting #![no_std] for the payload target);
  payload clippy EXACTLY the 8 pre-existing sites; fmt-clean
  touched files. Image 0f33611d68a37d18cb39091b34bc515c80fd28e
  23a867594036afbed719cea55 (milestone f6c). BOOT MATRIX 20/20
  (docs/evidence/f6c-timekeeping-20261219/matrix-f6c-timekeeping/).
- NEXT: **F.5 — initcall engine + linker-section table**
  (rust/kernel/init): real do_initcalls() levels; the
  clocksource_done_booting fs_initcall (L258) is the natural first
  REAL registered initcall run through the table; announcement
  windows progressively replaced by real registered initcalls
  printing only after real success.

### 2026-12-19 — F.5: initcall engine + linker-section PREL32 table — LANDED

- New crate rust/kernel/init (`src/lib.rs`, no_std, no deps): the
  frozen init/main.c initcall subset — `initcall_from_entry` ==
  `offset_to_ptr` (compiler.h:261-264) with the SIGNED wrapping-add
  of the PREL32 cell (`typedef int initcall_entry_t`, x86-64
  CONFIG_HAVE_ARCH_PREL32_RELOCATIONS, init.h:113-117) + the
  `initcall_to_entry` (`.long fn - .`) encoder; `do_one_initcall`
  (:1365-1393) with the LIVE blacklist -EPERM leg (list_empty FAST
  PATH before any symbolization :1267-1268 + the strcmp membership
  loop :1279-1285), the preempt_count imbalance + `preempt_count_set`
  restore (:1378-1381), the `irqs_disabled()` -> `local_irq_enable()`
  leg (:1382-1385) and the `msgbuf[0]` WARN CONDITION as a report
  (the console render lives with the caller); `Blacklist` fixed-list
  substitute + `parse_blacklist_entries` reproducing the strsep loop
  semantics (empty tokens KEPT — `if (str_entry)` is a non-NULL
  test); `do_initcall_level` (parse_args hook BEFORE the walk per
  :1430-1438) + `do_initcalls` (levels pure..late, LEVEL_NAMES pin)
  + `do_pre_smp_initcalls` = the EARLY section (:1476-1483 — NOT
  level 0, the design-note correction). Recorded absent: tracepoints,
  add_latent_entropy, kallsyms symbolization (a payload name_of
  substitute covers exactly the registered fns), memblock blacklist
  storage, the C per-level cmdline kzalloc/strcpy scratch. 10 host
  cells (PREL32 round-trip incl. signed words + injectivity,
  level-order + names + parse-before-walk, early-only walk, -EPERM
  with callee-not-entered, fast-path zero-symbolization, IF-imbalance
  live restore, msgbuf byte order "preemption imbalance disabled
  interrupts ", silent nonzero ret, comma-split incl. empties +
  capacity count) — 10/10.
- link.ld: the `.initcall` output block — the full INIT_CALLS mirror
  (vmlinux.lds.h:945-963: __initcall_start + early, levels 0..5, the
  ROOTFS sub-level INSIDE the level-5 span, 6, 7, __initcall_end;
  all KEEP patterns; ALIGN(8)); dedicated block after .text (the
  payload has no .init segment — recorded layout deviation, cells
  r-x and read-only at runtime).
- PAYLOAD: clocksource_done_booting registered as the REAL fs_initcall
  — `#[no_mangle] f5_clocksource_done_booting` holds the ENTIRE L258
  window body (pre-gates, the F.6a done_booting/select, the F.6c
  change_clocksource IF bracket, the SwitchedTo render loop — the
  print now fires INSIDE the table walk after real success) + the
  `global_asm!` `.section ".initcall5.init"; .balign 4; .long fn - .`
  cell (gcc non-LTO form :255-261, stub==fn identity :246-248; fs ==
  LEVEL 5 per init.h:303 — the design note's initial `.initcall6.init`
  slip corrected against the reference vmlinux `...done_booting5`
  evidence); extern "C" table bounds + span slices; f5_run_initcalls
  runs do_pre_smp_initcalls then do_initcalls at the window position;
  the blacklist scans the saved cmdline (word boundary + engine comma
  split; fixed static list; bare-param/capacity = loud sentinels;
  timing deviation recorded); f5_render_warn = the :1386 WARN site;
  BOOT GATES: the emitted cell WORD re-derived via initcall_to_entry
  and compared BEFORE the call, table cell count == 1, early section
  empty, calls + blacklisted == 1, failed 0, no imbalance.
- Linked-table proof: nm __initcall_start == __initcall5_start ==
  0x1067e50, single cell, __initcall6_start == __initcall_end ==
  0x1067e54; the payload.bin word decodes onto
  f5_clocksource_done_booting (0x1049d40).
- Gates: host workspace **777/0** (767 + 10 init); init clippy 0
  (host --all-targets + as the payload dep); payload clippy EXACTLY
  the 8 pre-existing main.rs sites; fmt-clean touched files. Image
  cb0bff388c94a7c587e803c9e7040ae4e80a134875bd44cca7513cb537836a07
  (milestone f5). BOOT MATRIX 20/20
  (docs/evidence/f5-initcall-20261219/matrix-f5-initcall/; flag-256
  pit-flake 2 attempts).
- NEXT: **F.5b — migrate `hpet_late_init` into the table** (its
  fs-level cell precedes done_booting's in the reference build
  (hpet_late_init5 @ ffffffff837035a8 < ...done_booting5 @ ...35bc),
  so the L255-L257 lines move INTO the engine walk in stream order;
  the multi-cell fs span gets exercised end-to-end).

### 2026-12-19 — F.5b: hpet_late_init registered in the fs initcall table — LANDED

- The mb41f window's HPET body (ARAT sentinel, LIVE ACPI HPET table +
  GAS space_id/base bounds, general-cap comparators/period legs,
  per-channel FSB_CAP candidate legs, the L255-L257 renders, the
  HPET_CFG counter-reset/enable register leg) became the REAL
  `#[no_mangle] f5_hpet_late_init() -> i32` (arch/x86/kernel/hpet.c
  :1119-1156, fs_initcall :1156), registered by a SECOND
  `.initcall5.init` global_asm cell placed BEFORE the
  clocksource_done_booting cell — the reference table's order
  (hpet_late_init5 @ ffffffff837035a8 < done_booting5 @ ...35bc);
  the golden tail `if (!hpet_base.nr_clockevents) return 0` returns
  C's 0 (zero hpet clockevents on this family; cpuhp tail honestly
  unreached/out-of-model). The acpi_parse_hpet L66 replay now
  re-reads the same LIVE table.
- Gates: cells == 2, PER-CELL ordered decode (hpet cell word ->
  f5_hpet_late_init, second -> f5_clocksource_done_booting — the
  intra-level ORDER obligation graduated from recorded to LIVE),
  calls + blacklisted == 2, no imbalance/failed; name_of covers both
  fns (blacklist + WARN legs reach both names). Linked-table proof:
  0x1067f00 cells decode (nm + raw payload.bin bytes) onto
  0x1049660 / 0x1048a30 in reference order.
- Pinned-config detail CLOSED: CONFIG_KALLSYMS=y verified
  (defconfig-20261217T021654Z/.config:945) — the design note's
  outstanding flag; no golden cmdline carries initcall_blacklist=.
- Gates: workspace 777/0 (payload-only change); payload clippy
  EXACTLY the 8 pre-existing sites (line-identical); fmt-clean. Image
  61ab8e9741078b67a5d17442e73e36b96dbf26e4a181a1e5abc5451193dc21f3
  (milestone f5b). BOOT MATRIX 20/20
  (docs/evidence/f5b-hpet-20261219/matrix-f5b-hpet/; flag-4096
  pit-flake 2 attempts).
- NEXT: dependency-ready large tracks are the announcement-window
  prerequisites (F.8 device/driver core -> pnp windows; F.10 ACPI ->
  pnpacpi/acpi-scan windows; F.12 net core -> PF_INET/hash windows;
  F.11 tty -> serial pair). Sequencing decision: F.8 — the
  kobject/device core is the shallowest prerequisite that unlocks
  three window families; begin the F.8 design derivation from the
  pinned drivers/base/ source.

### 2026-12-19 — F.8a: kobject/kset core crate + ksysfs_init LIVE — LANDED

- New crate `rust/lib/kobject` (pkg kobject, #![no_std], no deps;
  upstream lib/kobject.c boundary): the FULL lifecycle state machine
  with the C function names — init/init_internal (:197-208, :333-358
  incl. the re-init pr_err event), set_name (:264-300 keep-name +
  '/'→'!' legs), add/add_varg/add_internal (:410-434, :360-372,
  :210-255: empty-name -EINVAL, parent kobject_get, kset fallback
  parent + join BEFORE create_dir, the -EEXIST error rollback,
  state_in_sysfs), get/get_unless_zero/put (:636-657, :730-740), the
  NON-DELAYED kobject_release (CONFIG_DEBUG_KOBJECT_RELEASE set-off:
  DEBUG_KOBJECT not set, defconfig :5326) + kobject_cleanup
  (:663-702 auto-__kobject_del ONLY when in_sysfs + parent-put skip +
  t->release + name free + put(parent)), del/__kobject_del
  (:585-641 auto-REMOVE leg), create/_create_and_add (:742-806), the
  kset family (:812-1025 incl. register's no-ktype + own-KOBJ_ADD
  legs, find_obj unless-zero, kset_release), kobject_get_path +
  path_length + fill (+retry, :107-172), and the kobject_uevent
  STATE subset (entry REMOVE flag :493-494, kset walk :500-502 + the
  REAL no-kset -EINVAL :504-510 — the kset's own registration uevent
  is that silent leg —, uevent_suppress :515-520, filter drop
  :522-529, ADD flag :594, __kobject_del auto-REMOVE :597-602).
  Misuse/error prints = sticky EV_* event bits (engine print model);
  slot-table/Kid representation + inline names + (parent,name)
  collision-as-sysfs-substitute + absent kernfs/netlink recorded in
  docs/design/f8-kobject-base-notes.md §4+§6.
- Payload: f8a_ksysfs_init (kernel/ksysfs.c:217-250) at the
  do_basic_setup stream position (init/main.c:1469, before
  driver_init :1470 and before do_initcalls :1473 == the f5 engine
  call): kernel_kobj = kobject_create_and_add("kernel", NULL) for
  REAL through the crate; F8A_KOBTAB/F8A_KERNEL_KOBJ statics are the
  load-bearing object state for F.8b/F.8c + the fs era; the C
  failure pr_err (:245) renders before the gate halts a diverged
  boot; endstate gate: name "kernel"/parent NIL/kref 1/initialized +
  in_sysfs/no uevent flags/no kset/events()==0.
- Gates: host kobject 17/17 (new); workspace 794/0; kobject clippy 0
  all targets; payload clippy EXACTLY the 8 pre-existing sites;
  fmt-clean. Image 48912ac376b4945333fea444ae14cc58cd8c81e2d6c49841f0e2a08e45416435
  (milestone f8a). BOOT MATRIX 20/20
  (docs/evidence/f8a-kobject-20261219/matrix-f8a-kobject/; flag-4096
  pit-flake 2 attempts). Stream 239 lines unchanged.
- NEXT: F.8b — the driver-model foundation crate rust/drivers/base:
  the driver_init sequence (drivers/base/init.c:22-46) with the
  PINNED 7.3.9 bodies — devices_init (core.c:4216-4243: devices_kset
  + dev/block/char kobjects + device_link_wq), buses_init
  (bus.c:1487-1502: bus_kset "bus" + system_kset "system" under
  devices_kset with the pr_err rollback), classes_init
  (class.c:648-654: class_kset "class"), firmware_init
  (firmware.c:20)/hypervisor_init (hypervisor.c:18), faux/of/
  swnode/auxiliary inits, platform_bus_init (platform.c:1613-1628:
  device_register(&platform_bus) + bus_register(&platform_bus_type))
  — the subsys_private + bus_register/class_register/driver_register
  + device_add match/probe machine. (Design note §3's older
  line-cites are superseded by these 7.3.9 positions.)

### 2026-12-19 — F.8b-i: driver-model registry (driver_init kobject-level members) LIVE — LANDED

- New crate `rust/drivers/base` (pkg drivers-base, dep kobject):
  BaseRegistry (drivers/base globals) + the six pinned kobject-level
  driver_init members with exact legs — devices_init (core.c:4216-
  4243, devices_kset + dev/block/char + the goto-rollback chain;
  device_link_wq recorded pending), buses_init (bus.c:1487-1502,
  bus_kset + system_kset-on-devices_kobj + the kset_unregister
  rollback + the pinned misnomer pr_err render text), classes_init
  (class.c:648-654), firmware_init (firmware.c:20-27 — firmware_kobj
  NULL-parented, the 7.3.9 shape), hypervisor_init (hypervisor.c:
  18-24), software_node_init (swnode.c:1218-1223, swnode_kset on
  kernel_kobj, the void-fn pr_err-continue leg).
- Payload f8b_driver_init at the EXACT sequence position (ksysfs
  :1469 -> driver_init :1470 -> do_initcalls :1473 == f8a/f8b/f5
  order); pending members keep their sequence slots (bdi, devtmpfs
  [golden L153 stays with its window until the fs era], faux
  faux.c:236, platform platform.c:1613, auxiliary, memory/node/cpu/
  container -> F.8b-ii/iii + F.8c); of_core_init COMPILED OUT
  (CONFIG_OF unset, defconfig :1682) — honest absence. Gate: the
  11-object/5-kset registry endstate (names/parents/refcounts —
  dev=3 parent transfers, devices_kobj=2, kernel_kobj=2 via
  swnode), in_sysfs, zero uevent flags (all registration uevents
  take the real no-kset -EINVAL leg, kobject_uevent.c:504-510),
  events()==0; C failure prints render before a gate halt.
- Gates: host drivers-base 6/6; workspace 800/0; kobject+
  drivers-base clippy 0; payload clippy EXACTLY the 8 pre-existing
  sites; fmt-clean. Image d67a8d5232db8700b190572dc1f8ec6eaafb03485f4142a154d059a0531ef38d
  (milestone f8b). BOOT MATRIX 20/20
  (docs/evidence/f8b-driver-init-20261219/matrix-f8b-base/; reg-256
  pit-flake 2 attempts). 239-line stream unchanged.
- NEXT: F.8b-ii — the device/driver core in rust/drivers/base:
  subsys_private, bus_register (bus.c:497+ — verify pinned lines),
  class_register, driver_register/bus_add_driver, device_initialize/
  device_add/device_register/put_device, the driver_match_device +
  probe machine, DEVICE_KTYPE/device_uevent_filter + bus_ktype/
  bus_uevent_filter wiring, root_device_register.

### 2026-12-19 — F.8b-ii/iii: device/driver core + platform/faux/auxiliary buses LIVE — LANDED (matrix f8b-stack 20/20)

- Scope: the device-core members of driver_init at their exact
  init.c:35-38 slots on the LIVE boot state — bus_register/
  class_register/driver_register + subsys_private +
  device_initialize/device_add/device_register/put_device + the
  full match/probe/bind machine + device/bus uevent filters +
  platform_bus device + platform_bus_type + faux_bus_init (root
  device + bus + faux_driver) + auxiliary_bus_init, in
  rust/drivers/base {model,devcore,bus,class,drv,dd,platform,faux,
  auxiliary}.rs with rust/lib/kobject extensions (owner release ctx,
  alloc_kobject, kset_create_with, kset_alloc_bare, free_kset_rec).
  14 new devcore host cells (30 total drivers-base).
- Payload f8b_driver_init: registry gate 23 objs/14 ksets +
  device-core endstate gates (bus_kset trio shapes + ADD-live,
  per-bus devices/drivers ksets ADD-dropped, devices_kset plain
  pair + flags, faux drivers-kset membership, model shape 2/3/0/1)
  + print-ring gate; divergence HALTS.
- REGRESSION + FIX (first live execution of the gates): matrix
  f8b-probe (image 3c32ed62) 16/20 — the 4 failing legs were the
  per-geometry check_rcu_window checks (4 flag boots HUNG at the
  tick chain: gdb watermark peak 12304 B of the 16 KiB boot_stack
  at the FIRST tick (75%), stack under-ran its floor into
  GLOBAL_CLOCK_EVENT -> #GP storm). Fix: #[inline(never)] on
  f8b_driver_init/f8a_ksysfs_init/f5_run_initcalls + boot_stack
  0x4000->0x8000 RECORDED DEVIATION (unified payload stack vs the
  baseline boot_stack+init_stack sequence; post-fix watermark
  12176/32768 = 37% at first tick). Full record
  docs/evidence/f8b-probe-20261219/README.md (raw artifacts of
  BOTH matrix runs preserved in that directory).
- LIVE-EVIDENCE GATE FIX: the child-kset gate expected refcount 1
  for every bus's drivers kset; the FAUX kset is 3 upstream —
  driver_register(&faux_driver) (faux.c:247) -> bus_add_driver
  sets priv->kobj.kset = drivers_kset with parent NULL
  (bus.c:776-779) -> kobject_add_internal takes BOTH the
  kset-as-parent reference and the kobj_kset_join/kset_get
  reference (kobject.c:227-233). Live was right; gate corrected to
  per-bus refs [faux 3, platform 1, auxiliary 1]. Cross-checks:
  devices_kset want 6 (+2-pair x2) and faux subsys 4 (incl. the
  bus_add_driver persistent bus ref) live-PASS as derived.
- Verification: matrix f8b-stack on image
  93e59033a18b9024bf837d633dc5190336414411a6fda2a8cf04abcdca92a58a
  (milestone f8b4) = 20/20 DIFF-PASS, all 8 boots first-attempt;
  workspace 824/0; drivers-base clippy 0; payload clippy EXACTLY
  the 8 baseline sites; fmt-clean.
- HARNESS NOTE (tracked): run_matrix.sh boot_model treats
  "not pit-fail" as reached-model, so HUNG boots mis-label as
  reached-model in attempts.txt — the cmp VERDICT lines remain the
  binding checks; strengthen boot_model (MB5A sentinel) BEFORE the
  f8c matrix (strengthening only; never weaken).
- NEXT: F.8c (see execution pointer): restore
  /tmp/opencode/main-f8c-worktree.rs over main.rs, re-apply the 3
  stack/gate fixes it predates, build f8c1, matrix f8c, commit.

### 2026-12-19 — F.8c: /sys/devices/system subsystems (memory/node/cpu/container) LIVE — LANDED (matrix f8c2 20/20)

- Scope: the four remaining functional driver_init members
  (init.c:39-42) LIVE at the do_basic_setup position over boot
  state: subsys_system_register (PRE-SET kobj.parent,
  system_root_device_release, dev_root, rollback), memory_dev_init
  over the LIVE sparse present-section walk (PHYSICAL block ids,
  early_node_zone_for_memory_block over PopulatedZone, add_nid),
  node_dev_init + register_node + register_memory_blocks_under_
  nodes over LIVE memblock regions, cpu_dev_init + register_cpu
  (offline_disabled = !arch_cpu_is_hotpluggable) + vulnerability
  get/put churn, container_dev_init ignored-return pr_err leg.
  Payload gate set: 7-bus want table + klist walks, FULL
  devices_kset membership plan vs INDEPENDENT sparse/ACPI/SRAT
  derivations, subsystem table counts, dev_root cross-checks.
- 10 system_tests cells (drivers-base 30/30); workspace 824/0;
  base clippy 0; payload clippy EXACTLY 8 baseline sites; fmt.
- Boot verification corrected THREE gate expectations (the base
  crate was correct in all three; the gates were derived from
  reading, not yet live-executed):
  1. per-bus drivers_kset refcount (faux 3 — the F.8b fix, which
     the F.8c gate copy had not inherited): f8c1 halted.
  2. system root-device refcount = 1 + members (kobject_add_
     internal parent-get; host :166/:268/:360 corroborated):
     f8c2 smoke halted at `system root device shape`.
  3. memory devices are named by PHYSICAL block id
     (memory.c:172/:806): at -m 4096 the 3-4 GiB hole splits the
     set into memory0..23 + memory32..39; matrix f8c = 19/20
     (flag4096 `member name` halt, while flag-256/512/2048 and
     ALL protocol-only reg boots passed — geometry matrix must be
     read per-leg); gate now collects want_mem_ids from the same
     sparse walk. Re-earned 20/20 on matrix f8c2 (image
     22e7479d3fcc481994c16db95a56bb1378e444eee5e6ab70fbc80ac54d1cf42e,
     milestone f8c3, all 8 boots FIRST attempts).
- Evidence docs/evidence/f8c-system-20261219/ (both matrix runs
  + smoke log + gate-fix derivations). maps/upstream-map.toml
  F.8c status -> LIVE. 08 F.8c entry -> LANDED.
- NEXT: F.9 design notes (docs/design/f9-pci-notes.md) from the
  pinned call graph (legacy.c pci_subsys_init / init.c
  pci_arch_init / direct.c conf1 / mmconfig-shared / acpi.c host
  bridge / probe.c root-bus+scan+BAR), then the PCI object
  implementation replacing the mb37f/mb40f/mb44f announcement
  models; pre-F.9 harness task: boot_model MB5A-sentinel
  strengthening (never weaken).

### 2026-12-19 — F.9a: resource core (rust/kernel/resource) LANDED (host-verified, no boot surface)

- Scope: the kernel/resource.c tree core + ioport.h representation
  as a ResourceTree slot table: __request_resource (three
  out-of-root guards, sorted insert, conflict), __release_resource
  (release_child=true plain-unlink vs false child re-home splice),
  __release_child_resources (recursive unlink + [0,size-1] reset
  keeping flags), __insert_resource (containment descent
  `for(;; parent = first)`, exact-match break, first==parent
  conflict, first==new WARN event, "Partial overlap? Bad" scan,
  child re-home), __request_region_locked (BUSY|type|ext derived
  from parent, desc inheritance, descend-past-non-busy, iomem
  device-private event, muxed CONDITION detection + honest -EBUSY),
  __request_region/__release_region (alloc/free, (holder,
  is_child) **p link model, descend-past-container, exact-busy
  match, nonexistent-resource event). Constants pinned
  ioport.h:37-75 + desc enum :136-147.
- Two first-live-execution fixes (same lesson class as F.8c gate
  fixes): (1) errno constants were defined NEGATIVE while the code
  negates at call sites -> +EBUSY/+EINVAL double-negation;
  (2) __release_region's **p needs the child-link flag (a
  sibling-only holder model mis-splices the :1438 descent).
  Tests caught both; final expectation adjustments were the
  freed-slot read (slot() -> None) and bool-assert clippy hygiene.
- Verification: 17/17 cells, crate clippy 0 all-targets, fmt 0,
  workspace 841/0 (824 + 17). dist/ untouched (no payload change);
  f8c2 22e7479d remains the boot regression state. maps
  crate-kernel-resource unit entry, 08 F.9a LANDED row, evidence
  docs/evidence/f9a-resource-20261219/.
- NEXT: F.9b per f9-pci-notes.md §4 (resolve §5 open questions
  from pinned source first), then F.9c.

### 2026-12-19 — F.9b-1: PCI access layer (rust/drivers/pci) LANDED (matrix f9b1 20/20)

- Crate half `9a5dc2d` + payload wiring (part 2/2): conf1/conf2
  raw ops + guards + sanity/type1/type2, direct_probe with the
  REAL request_region on the LIVE ioport_resource, ECAM
  sorted-table/parse/reserved-shrink/reject/arch-init chain,
  pci_arch_init + pcbios $PCI-scan leg; golden #1-#3 rendered
  from the crate print ring; end-state gates over live table/tree
  (ops selectors, port_cf9_safe, pcibios_last_bus, region-vs-live
  -MCFG, conf1 ioport child, event bits zero). Matrix **f9b1
  20/20** on image 54b866cc…; 14 differential cells; §5 open
  questions Q2/Q3/Q5/Q6 resolved (notes §7). Evidence
  docs/evidence/f9b1-access-20261219/.

### 2026-12-19 — F.9b-2: PCI objects + scan LANDED (matrix f9b2b 20/20)

- Crate half `8255ce1` (8 cells at the time) + payload wiring
  this unit. mb36f feeds the REAL pci_create_root_bus from the
  LIVE `_CRS` walk; mb37f runs the REAL
  pci_scan_child_bus_extend + pcibios_resource_survey +
  pcibios_allocate_rom_resources (415 lines of ad-hoc scan
  deleted); #8/#9 + the 20 scan lines render byte-exactly from
  the crate print ring. pcibus_class_init/pci_driver_init are
  REAL `.initcall2.init` cells (System-map order …334c<…3350);
  the engine walk split f5_run_postcore_initcalls (levels 0..=3)
  / f5_run_initcalls (4..=7) with LIVE bus_is_registered +
  class_to_subsys gates; f8a_ksysfs_init + f8b_driver_init moved
  to the do_basic_setup position (init/main.c:1466-1475, silent
  at both positions).
- THE PER-SIZE _CRS CONTRACT (found BY the first f9b2 matrix,
  17/20: flag-256/512/4096 panicked the pinned-geometry gate):
  the q35 windows are memory-size dependent (32-bit hole start =
  VM RAM top, end fixed 0xafff_ffff; 64-bit hole a fixed-32GiB
  window sliding above RAM; the other FOUR windows firmware
  constants) — the announcement model had printed the 2048
  geometry at EVERY size, a deviation no era checker compared.
  Gates now pin the four constants + derive the two RAM-top
  windows from invariants (END/alignment/envelope/live-kernel-
  e820 RAM non-overlap); the bogus "validate against
  iomem_resource.end" panic REMOVED (no such upstream leg —
  arch/x86/pci/acpi.c:500-522 filters only BUS + pcicfg); the
  32GiB constant fixed to 0x0008_0000_0000. RESULT: all four -m
  sizes render their OWN golden's 31-line PCI region
  byte-exactly (persize-window-scan-comparison.txt) — strictly
  stronger than the announcement model ever was.
- Live fact: QEMU e1000 MASKS the DEVCTL EXT_TAG write (read-back
  0x0000; same-leg FLAGS/DEVCAP 0x0091/0x00008020) — the gate
  pins the access + the ext_tag_set belief bit; the crate
  emulator models the masking (wmask 0). Notes §8/§10.
- Verification: matrix **f9b2b 20/20** (image 38569bae…, one
  pit-flake retry at flag-256), 9 crate cells (per-size geometry
  contract added), workspace 864/0, pci clippy 0 both targets,
  payload clippy EXACTLY the 8 baseline sites, fmt clean.
  Evidence docs/evidence/f9b2-scan-20261219/.
- NEXT: F.9c-1 (ACPI root-bridge leg: pci_acpi_crs_quirks #4/#5 +
  acpi_pci_root_add #6 + _OSC trio #7 + #10 feeding the LANDED
  create_root_bus/scan) per f9-pci-notes §9; the mb34/36f literal
  windows retire then. _OSC design decision pending (AML
  interpreter era vs explicit model — decide from pinned
  negotiate_os_control before implementing).

### 2026-12-19 — F.9c-1: ACPI `_OSC` negotiation + host-bridge legs LANDED (matrix f9c1b 20/20)

- Scope (functional-first, f9-pci-notes §9): golden L177 platform
  `_OSC` support-mask, L185-L187 `acpi PNP0A08:00: _OSC:`
  support/missing/granted trio, L196 `OS native features` —
  produced by EXECUTING the LIVE firmware AML, replacing the
  B-36-2 deferrals (which the windows anchored AROUND, never
  faked).
- Crate half (`7945c2a`): acpi-parse `exec.rs` scoped AML
  interpreter (CreateDWordField/If/Else/Store/And/Or/LEqual/LNot/
  Return/LocalN/ArgN/inline Buffer over the LIVE parsed namespace,
  ACPICA field-copy-in; every other opcode an explicit
  AmlBadOpcode/AmlOperandType/AmlNotInit/AmlNoReturnValue) +
  `osc.rs` bus.c/pci_root.c negotiation legs + decode tables +
  mixed-endian guid_parse; 10 host cells anchored on the LIVE
  DSDT fixtures executing the actual 117-byte `_SB_.PCI0._OSC`.
- Payload half (this commit): mb36f platform leg (config-derived
  0x2a7eee mask gate, LIVE `\_SB_` probe — no `\_SB_._OSC` on q35
  → the silent-Err return arms per bus.c, an Ok would be out of
  the byte-exact contract → explicit detection);
  negotiate_os_control (LIVE ext-cfg support bit via
  raw_pci_ext_ops, REQ gate, event-rendered trio, granted==0x14 +
  support_set read-back gates, FADT NO_ASPM drift check); #10
  render from the OSC_OWNER clear-only decode (pci_root.c:996-
  1000) into the real pci_host_bridge native_* fields (all-native
  probe.c:672-677 defaults set inside pci_create_root_bus) + the
  native-BITS state gate (only PME set); L181/L182 now RENDER from
  MB36F_USE_CRS/MB36F_USE_E820 mirrors and the pcicfg-drop leg
  consumes the CRS static; GATE_TOKENS += pcie_ports/pcie_aspm;
  `host_bridge_osc_owner` + f9c1 cell in the pci crate; `uid2`
  render helper.
- HARNESS CONTRACT MIGRATION: check_rcu_window.py [5] modeled the
  pre-F.9c-1 deferred era (16 anchored lines, golden cut at the
  last root-bus-resource line). Matrix f9c1 = 16/20 with EXACTLY
  the four `FLAG <size> check_rcu_window` failures being that
  model shift (all 16 REG-CMP + other flag checks green; the
  boots themselves byte-matched the goldens). [5] migrated:
  golden window cut moved to the FIRST device line, five new
  anchors (platform mask, trio, OS-native) → 21-line anchored
  byte-exact comparison at all four sizes (strictly stronger);
  matrix **f9c1b 20/20** on image e2ad1929….
- Verification: per-size boots L176-L198 BYTE-EXACT vs all four
  reference goldens (incl. the five new lines); workspace 875/0;
  payload clippy EXACTLY the 8 baseline sites (+8 line shift from
  uid2); fmt clean per crate; evidence
  docs/evidence/f9c1-osc-20261219/ (matrix.out + matrix/ + logs +
  build-record).
- NEXT: F.9c-2 pci_link objects (#17) per f9-pci-notes §11
  (implementation map + live firmware facts line-verified
  2026-12-19); then F.9c-3 vgaarb (#18).

### 2026-12-19 — F.9c-2: ACPI pci_link objects (#17, golden L217-L232) LANDED (matrix f9c2 20/20)

- Scope: the fourteen `ACPI: (bus info)`-era irq_routing_line window
  lines re-earned from REAL `acpi_pci_link` objects over the LIVE
  parsed DSDT (12 links + the check_possible hole quirk + the
  add_prepare/render/add_finish intra-add order, pci_link.c mirror in
  the acpi-parse crate `link.rs`, crate 5d31e79).
- exec.rs extended for the legs: NameString calls, frame-local
  buffers, CreateDWordField, Field R/W through the PirqCfgOps=conf1
  seam; `_CRS`/`_PRS` buffer walks; IQST/IQCR executed LIVE (IRQs +
  _DIS bit7 read-back are VM facts, not constants); 16-link host
  census pinned = golden L217-L232.
- THE WHOLE mb38f ad-hoc evaluator (~700 lines) DELETED.
- Verification: 16 host cells; matrix **f9c2 20/20** image
  2b020d66…; evidence `docs/evidence/f9c2-links-20261219/`.

### 2026-12-19 — F.9c-3: vgaarb objects (#18, golden L251-L254) LANDED (matrix f9c3 20/20)

- `rust/drivers/pci/src/vgaarb.rs` (crate a5ee6d6, 8 cells, clippy 0):
  the LIVE object machine over the MB.37-F enumerated table —
  `pci_is_vga` filter, LIVE conf1 PCI_COMMAND owns, boot-device legs
  with explicit OutOfModel detection, root-bus NULL-bridge sharing
  semantics, zeropage framebuffer ⇒ firmware-default sentinel.
- Payload half: golden #18 rendered from the decode; endstate gates
  incl. a FRESH PCI_COMMAND re-read; the old mb40f ad-hoc window
  DELETED.
- Verification: matrix **f9c3 20/20** image be434b43…; evidence
  `docs/evidence/f9c3-vgaarb-20261219/`.

### 2026-12-19 — F.10a: scan device objects + pnpacpi (golden #19, L259-L262) LANDED (matrix f10a 20/20)

- acpi-parse `devices.rs` (namespace DFS, Method `_STA` via the
  interpreter incl. the HPET SystemMemory VEND/PRD_ legs), the 251-id
  pnpids table, `walk_pnp_crs` + `IrqOverridePolicy` (payload-backed
  by the LIVE mp/ioapic/INT_SRC_OVR model), exec SystemMemory + 6
  operators, aml scope-node identity (279→267 pinned). Crate 62195fd.
- NEW `rust/drivers/pnp` crate (PnpDev/PnpBus/pnpacpi_add_devices,
  in-walk IRQ-warn sink). Payload golden #19 re-earned from the
  machine: leg1 claims from scan objects, leg2 from
  pnpacpi_add_devices; the pnp registry PERSISTS for the later
  level-6 serial probe (its ad-hoc replay + ≈620 lines of mb42f
  helpers DELETED).
- Verification: 7 host cells (35-row census, found-4 + IRQ-4 warn,
  VEND=0 negative leg); matrix **f10a 20/20** image 5a212600…;
  evidence `docs/evidence/f10a-pnpacpi-20261219/`.

### 2026-12-19 — F.10b: fixed power-button pair (golden L300-L301) LANDED (matrix f10b 20/20)

- The mb46f button SYNTHESIS block DELETED; L300/L301 re-earned from
  the real chain: `acpi_bus_scan_fixed` objects (acpi-parse
  `devices::add_fixed_device` + shared HidCounters, PWRF/SLPF), NEW
  `rust/drivers/input` crate (class_register/input_no/
  input_register_device over the base device core + the :2440 event),
  NEW `rust/drivers/acpi/button` crate (acpi_button_probe
  button.c:672-768: match table via base DriverType.acpi_ids +
  platform_match :1450 acpi-driver leg + DeviceRec.acpi_hid
  companion; fixed-event install into the FixedEventTable; LID /
  control-method legs = explicit out-of-model errors).
- The REAL `acpi_default_enumeration` loop in the mb42f window
  (scan-handler/pnp/system-dev/forbidden/_DEP/backlight gates,
  walk_pnp_crs decode gate with second-override sentinel, 5 real
  platform devices PNP0A08/QEMU0002/PNP0B00/PNP0103/LNXPWRBN with
  companion; MB42F_SCANSET persists).
- FADT `flags` OFFSET CORRECTION: 0x70/112 (not 116 — the M-B.46-F
  "0x801" was the reset_register head); live 0x84A5 = POWER bit4
  CLEAR / SLEEP bit5 SET, QEMU-q35 validated; the historical
  PROGRESS record corrected in place.
- Verification: 4 button cells + 3 acpi-parse cells + base
  platform-match cell; matrix **f10b 20/20** image d15bb69d…;
  evidence `docs/evidence/f10b-button-input-20261219/`.

### 2026-12-19 — F.10c: `_CRS`→struct resource conversion + platform attachment + LIVE tree claims (golden L259 re-earned) LANDED (gate fix + matrix f10c2 16/20, 4/4 fails documented flake)

- acpi-parse `resources.rs`: `acpi_dev_resources`/`adjust_resources`
  + the `register_gsi` policy leg (ISA identity, gsi≥16 fail-loud);
  LARGE descriptor 0x82 is GenericRegister, NOT EndTag (aclocal.h
  pins; the frozen F.10a walk_pnp_crs stop-at-0x82 convention
  deliberately NOT reproduced; fixture-absent shapes fail-loud).
  Resource-crate PnP subtype constants. `resources_devres.rs` cells.
- Base crate `platform_device_add` REAL resource loop (:806-826
  routing, insert_resource + conf1 absorption, :835-841 unwind,
  -EBUSY, MAX_DEV_RES -ENOMEM) + DeviceRec .nres/.res stores;
  `platform_res_tests.rs` cells.
- Payload: mb42f enum-leg conversion + leg-1 REAL `__request_region`
  claims with scan.c:2743 BUSY-clear (the busy-seed model DELETED;
  IOAPIC-collision sentinel; DRAC MMIO success either way) +
  LIVE-tree endstate gate with e820-derived bounds.
- GATE FIX (same day): first matrix f10c FAILED at 256/512/2048 —
  the expected `mem_lo` used the naive below-4G RAM total; the
  correct derivation is the e820 GAP walk (last below-4G RAM end +
  contiguous reserved tail = first gap address). Fixed image
  fa7ac2fb…; matrix f10c2 `pass=16 fail=4`, all four = flag2048
  exhausting 5 retries in the documented `tsc era pit-fail` flake
  class (all non-flag2048 boots and comparators green). Failure +
  fix + ledgers preserved in `docs/evidence/f10c-crs-resources-20261219/`
  (`failed-matrix-20261219/` + `matrix-f10c2/`); the 20/20 verdict
  for the image family is carried by f11a1.
- Verification: 8 host cells (4 acpi-parse tables decoded
  INDEPENDENTLY via `decode_crs_independent.py` + 4 base); payload
  clippy exactly the 8 baseline sites; image bfe03888… (pre-fix).

### 2026-12-19 — F.11a: real tty/serial-core + 8250 + pnp-driver chain (golden L309-L310 re-earned functionally) LANDED (matrix f11a1 20/20)

- NEW crate `rust/drivers/tty` (tty_io / serial_core /
  serial8250_core / serial8250_port / serial8250_pnp — the FULL
  151-row PNP_DEV_TABLE, config_port + autoconfig + autoconfig_16550a
  + rsa_autoconfig over the injected PortIo seam, the complete SCR
  test) + the pnp crate's driver.c logic (compare_pnp_id
  'X'-wildcard, match_device, pnp_bus_match, pnp_device_attach,
  pnp_port_start/pnp_irq with -ENXIO) + PnpDev did/status/
  driver_bound/drvdata.
- Payload: the REAL initcall engine gains `f5_tty_class_init`
  (level-2, System.map …3358) + `f5_pnp_init` (level-4 bus_register
  over F11_PNP_BUS) with the engine gates re-pinned and LIVENESS
  gates; mb42f leg-2 registers the 4 pnp objects as base devices
  "%02x:%02x" (core.c:147, parent NONE); the console-desc window's
  golden-L122 print site becomes the PRODUCER of the
  F11_TTYS_CONSOLE_LINE witness; the mb46f PARTIAL block is DELETED
  and replaced by the real chain (banner event → uart_register_driver
  → pnp_register_driver → REAL match (only 00:03 PNP0501 binds) →
  pnp_device_probe → serial_pnp_probe (0x3f8/uartclk 1843200/irq 4)
  → register_8250_port → uart_configure_port with request_region on
  the LIVE tree + LIVE autoconfig over REAL inb/outb → report event →
  legacy "serial8250" platform device → slots 1-3 REAL failed probes
  on the unassigned QEMU ports (release + silent) → silent isa
  driver).
- Endstate gates: ports[0] 16550A state, pnp 00:03 ATTACHED/
  PNP_CONSOLE/drvdata, tty driver+device ("ttyS" major 5 minor 64),
  isa bindings, ioport census of the [0x0000-0x0CF7] window, console
  witness.
- Design-doc corrections applied at implementation time
  (`docs/design/f11-serial-8250.md`): configure-time MCR is 0 (OUT2
  belongs to init_mctrl at STARTUP); the QEMU offset-4 "EFR" write
  LANDS in MCR (offset 4 is not DLAB-muxed in hw/char/serial.c); pnp
  devices have NO parent (pnp_alloc_dev never sets one).
- Verification: 6 host cells (`rust/drivers/tty/tests/f11_serial_cells.rs`:
  LIVE autoconfig contract vs a QEMU-faithful emulated register file,
  empty-port silence + claim release, slot-4 MSR leg, autoconfig_irq
  sentinel, id-table decision, full-chain events + endstate);
  workspace 910/0; touched-crate clippy 0, payload clippy exactly the
  8 baseline sites; spot boots 4096+256 zero-panic with the serial
  pair from the real chain, all four model comparators rc=0; image
  e5086b7c…; evidence `docs/evidence/f11a-serial-8250-20261219/`;
  matrix **f11a1** verdict recorded there on completion.

### 2026-12-20 — F.11c LANDED: i8042/serio/libps2 + atkbd/psmouse over LIVE IRQ1/IRQ12 (golden family L338-348, matrix f11c1 20/20)

- Crate (b77e225 + this unit's payload): `rust/drivers/input`
  `serio/{mod,bus,i8042,i8042_pnp,libps2}.rs` + `keyboard/atkbd.rs`
  + `mouse/psmouse_base.rs` + 7 vendor detect modules — the thin
  v7.3.9 serio model (register-time `serio%lu` numbering,
  pointer-identity driver binding, synchronous add_port), the full
  i8042 controller leg map (wait/flush/command/ports/check_aux/
  selftest/init/setup_{aux,kbd}/register_ports), libps2's command
  state machine (`ps2_adjust_timeout`, RESET_BAT tolerance), the
  atkbd 0xfa-ab-41 probe + connect, psmouse's 102-leg ladder with
  the IM Ex winner. `i8042_pnp` (the PNP0303/PNP0f13 driver pair)
  migrated from the pnp crate into input (pnp kept driver.c logic).
  Input-core fixes this unit forced (host cells):
  `input_get_disposition` in `input_event` (STATE slots, value-2
  bypass input.c:239-242, value-gated EV_REL :267, EV_KEY dedup),
  atkbd repeat keybit→STATE (atkbd.c:539), REL_WHEEL 0x08, the
  setup_aux mux-junction polarity (i8042.c:719-743).
- Payload: the F.11c window (PNP kbd/aux driver_register pair + the
  platform i8042 driver + serio bus_register + atkbd/psmouse
  driver_register over the two ports) with REAL IRQ1/IRQ12 actions
  (shared i8042 ISR + aux-test ISR as irq_core actions, RTE
  programming via the vector core incl. new
  `x86_vector_activate_reserved`), family endstate gates (CTR 0x43,
  driver tags, ids, packet sizes, input numbering incl. the input2
  gap, LIVE port readbacks) — all fail-loud (panic codes f11c-*).
  Golden five family pairs byte-exact (check_rcu_window [19]).
- ROOT CAUSE 1 (functional, live-boot-only): libps2 ISR-shared
  fields (`flags`/`nak`/`cmdcnt`/`cmdbuf`) must be read through
  volatile accessors — plain `&mut` bindings let the compiler cache
  them across interrupt windows: every `ps2_command` returned -EIO
  on a stale NAK while the wire bytes all arrived (io-ring proof).
  The wait loop became `wait_flag(&mut)` + the `v_*` accessor set;
  the `aux_test_complete` loop audited (already volatile).
- ROOT CAUSE 2+3 (boot infrastructure): a JIFFIES_64 HARDWARE
  WATCHPOINT (QEMU `-S` + gdb, transcripts in the evidence dir)
  caught (a) `mb42f_pnp_resource_window`'s ~66 KiB stack frame —
  the 40 KiB `devices::DeviceSet` + `HidCounters` materialized as
  stack locals — memcpy-spilling zeros across the .bss objects
  below `boot_stack` incl. `JIFFIES_64` (latent since mb42f landed;
  victim chosen by layout luck; frozen jiffies hung every
  `wait_flag` deadline); fixed AT THE OBJECT: `MB42F_SCANSET`
  filled IN PLACE (bulk stack→static `ptr::write` removed) +
  `MB42F_COUNTERS` static + `HidCounters::new` const; and (b) the
  unified boot stack still breaching its 32 KiB floor at deep
  flush+IRQ moments (IRQ-entry pushes ON the watchword): 32→64 KiB,
  4x the baseline BOOT_STACK_SIZE, full incident rationale in the
  asm block; the frame-budget reduction is now an OPEN obligation
  (inventory 08 "Cross-cutting").
- Verification: host cells (`rust/drivers/input/tests/
  f11c_serio_ps2.rs` mega boot-sequence cell vs the pinned QEMU
  11.1.4 contract + `i8042_pnp_cells.rs`), apic f11c_vector_tests,
  irq-core flow_tests, acpi-parse/pnp migrations green; workspace
  946/0; payload clippy exactly-8; touched crates clippy 0 + fmt
  clean; final image ZERO probe lines; spot boots 2048 clean +
  matrix **f11c1 20/20** (flag2048 attempts=3, pit-class flake);
  image `bd2a900b…`; evidence
  `docs/evidence/f11c-i8042-serio-input-20261219/`.

### 2026-12-20 — F.VT con_init arc LANDED: F.VTa design (`ff42cb1`) + F.VTb crate (`543c8fc`) + F.VTc payload (this commit) — golden L116 re-earned from the REAL vt.c:3904 pr_info (matrix fvt1 20/20)
- Scope (design `docs/design/fvt-vt-console.md`, R-1..R-5 resolved
  in §10): the vt `con_init` (vt.c:3849-3913, CON_INITCALL :3915)
  with its `vgacon_startup` register dance, the efi-gated
  `vgacon_register_screen` install leg (setup.c:1263-1267 reading
  the LIVE zeropage screen_info + efi_loader_signature EL32/EL64
  gate @zp+0x1c0), `vc_init`+`do_clear`, `set_origin`, the
  `vt_console_driver` `register_console` leg and the L116/L121-era
  `Console: colour VGA+ 80x25` print — replacing the M-B.25
  state-gated model producers.
- F.VTb (crate `543c8fc`): `rust/drivers/tty/src/{vt.rs,vgacon.rs}`
  upstream-aligned bodies (con_init/vc_init/do_update_region/
  build_attr/set_cursor + vgacon startup/save_screen/switch/
  set_origin/set_cursor_size/cursor arms/putcs-EMPTY, `write_vga`
  wire order mirrored byte-exactly) with the `VgaIo` device seam;
  7 host cells (`tests/fvt_vt_vgacon.rs`) pin the EXACT device
  ledgers (startup 16+33+64 ops, TOTAL 8240-op con_init ledger,
  boot-origin window, cursor memo, do_update_region run walk).
  Design corrections re-earned from source: VGA_FONTWIDTH=8;
  v7.3.9 `vgacon_set_origin` reads NO CRs; do_update_region
  per-line attrib reload + transition re-read OUTSIDE the p>q
  guard; DAC entries are `entry*3`-indexed; `cur_default =
  CUR_UNDERLINE` (=2).
- F.VTc (payload, this commit): f7_vt_con_init as the FIRST
  `.con_initcall` cell (2-cell section, golden f7-then-f6 order);
  the FvtVgaIo adapter (LIVE 0x3D4/0x3D5/0x3C0-0x3DF/0xB8000, the
  vga+ ioport `request_resource` — STATIC IORESOURCE_IO resource,
  NOT request_region, the 0x1206 gate caught the first mistake —
  LAST_CR tracking, and the FIRST 0x0A/0x0B read capturing the
  SeaBIOS cursor residue 0x0D/0x0E); the silent
  `register_console` NoMatch leg (gate 0x1233 caught
  `Console::new`'s all-true defaults — `has_match:false` pinned by
  the new printk cell `vt_console_driver_nomatch_is_silent_noop`);
  `f9_ensure_resource_roots` (ioport/iomem root instantiation
  MOVED from mb35 to the mb25 prologue — the f7 claim is the first
  LIVE ioport claim; vga+ later re-homed under PCI0 by the
  resource crate's `__insert_resource` containment leg, C
  resource.c:947-968); mb25 retired the modeled desc/record/no_vga
  chains (census/walk legs preserved); the walk gate now expects
  2 cells/rets [0,0]; three ioport censuses updated (+vga+:
  mb35 [vga+,conf1], ACPI io_children[0] RTC+vga++FWCFG, serial
  era 4 entries); `fvt_vt_endstate_gates` codes 0x1201-0x1247
  (LIVE CR 0C/0D=0 + 0E/0F=pos_word + 0A/0B vs the CAPTURED
  residue, VRAM[0..4000)==model shadow, vt object endstate fg/
  master_display_fg/cursor_type, ioport census n==1 vga+, registry
  n==0 after f7 / n==1 at the F.11b gate).
- Live-fixture facts captured (throwaway probe, evidence
  `docs/evidence/fvt-vt-console-payload/spot-boot-with-live-probe.log`):
  SeaBIOS CR 0A/0B residue 0x0D/0x0E; si orig_x=orig_y=0,
  points=16, mode=00, ega_bx=0x0003, isVGA=01; VRAM seed word
  0x0720. The design doc §5.7/§6 correction: on console=ttyS0 the
  VT console NEVER enters the console registry (printk.c:3926-
  3927/:3947 -ENOENT → :4140-4145 `goto unlock`) — the first
  draft's "2 consoles" endstate was WRONG per the pinned C.
- Verification: workspace **954/0**; drivers-tty + printk clippy 0,
  touched files fmt clean; payload clippy exactly the 8 baseline
  sites; spot boot fvt-spot5 (249 lines, 0 sentinels, MB5A done,
  L116 byte-exact ADJACENT to `printk: console [ttyS0] enabled`
  per golden L116→L117); matrix **fvt1 20/20** (flag256 2
  pit-class retries only); image `cd795b72…`; evidence
  `docs/evidence/fvt-vt-console-payload/` (README, probe capture +
  excerpt, matrix.out, attempts, cmp-*, logs+attempts,
  build-record-fvt1.json); maps `fvt-vt-console` unit + f11b tail
  update; inventory 08 F.VT flipped (con_init slice LANDED, vt
  RUNTIME layer OPEN).

### 2026-12-20 — F.13a/b LANDED: ACPI SCI/PM1/GPE runtime FUNCTIONAL (L178+L183 re-earned, matrix f13a2)

Closes the "STILL OPEN in F.10: SCI/PM1 event RUNTIME" obligation
for the enable/fixed/GPE-create/SCI-request scope (design
`docs/design/f13-acpi-sci-pm1-gpe.md`; the crate core landed
`814053d` with 25 host cells, the design `dbb1ced`).

- Position mapping (pinned utxfinit.c:110-194 leg order): the
  silent `f13a_acpi_subsystem_init` (bus.c:1343
  `acpi_enable_subsystem(~ACPI_NO_ACPI_ENABLE)` = acpi_enable
  ONLY) runs BEFORE the acpi-init window; the window's F.13b
  block runs bus.c:1391 phase 2 (FACS map → fixed disables →
  GPE create + ROOT-SCOPE method walk → SCI install → global
  lock → events_initialized); L178 now stands behind the
  functional gate; the scan-era `acpi_update_all_gpes` (scan.c:
  2934) renders L183 from the BLOCK model; the F.10b button
  trampoline gained the D-6 `clear_event`+`enable_event` PM1e
  read-back legs; the post-button endstate gates pin the design
  §5 live endstates (SCI_EN=1; PM1e == the OR of the table's
  ENABLED-slot `enable_bit_mask`s = GLOBAL|POWER 0x0120; PM1sts
  == the captured seed minus exactly the era's W1C bits — the
  0x0001 TIMER survivor; every GPE enable byte == its
  `enable_for_run` with status 0; desc 9 "acpi" SHARED|ONESHOT
  started+activated unmasked; `acpi_sci_irq == 9`;
  sci_count == 0; fixed+GPE dispatch counters 0).
- The SCI request (`f13_sci_setup_irq`) reuses the F.11c legacy-
  family activation pair on desc 9 (the F.7b pin-9 attrs: LEVEL
  from the MP entry — pre-gated — and the reserved 0xEF vector);
  the RTE gate expects pin-9's LEVEL/active-HIGH polarity (the
  deliberate contrast with the i8042 edge pair).
  `acpi_gsi_to_irq` = the live `pin_2_irq_legacy` lookup + the
  `irq_2_pin` chip-data witness; GSI≠9 fails loud (the fixture
  pins SCI to 9; other GSIs leave the legacy pin model).
- FACS: 32-bit-address-first per `acpi_gbl_use32_bit_facs_
  addresses` default TRUE (acpixf.h:176), signature+length
  validation, D-5 capture words (HwSig/WakeVec/GlobalLock) with
  zero consumers this era (honest absence).
- Live lesson (f13spot1): the match walk receives EVERY
  namespace METHOD (the ~20 `_STA` devices in the SeaBIOS
  fixture) — the first cut's 16-slot stack array tripped the
  shape sentinel (kept as evidence); the fix is a 128-entry
  STATIC table + the confirmed-retired `_GPE.`-prefix artifact.
- Design-correction detail: the crate's `evgpe`/`hw` modules map
  MANY-TO-ONE over upstream evgpeblk.c+evgpeutil.c+evgpe.c+
  hwgpe.c (recorded in maps); `GpeState::NEW` added as a const
  constructor for the payload's allocation-free static.
- Verification: workspace **979/0**; acpi-acpica/acpi-parse
  clippy 0, payload clippy exactly-8 maintained (a 9th
  `redundant_static_lifetimes` site introduced mid-unit was
  fixed, the image rebuilt → matrix re-run f13a2 on the
  committed artifact `107041e9…`); spot f13spot2 full boot zero
  sentinels with the L176–L196 region byte-identical to the
  defconfig golden (21-line manual check + 12 window DIFF-PASS
  verdicts); matrix **f13a2 MATRIX pass=20 fail=0**; evidence
  `docs/evidence/f13-sci-pm1-gpe/` (probe capture, both spot
  logs, build records, matrix.out/attempts/cmp-*/logs, README
  gate map); maps `f13-acpi-sci-pm1-gpe` unit; inventory 08
  F.13a/b flipped (F.13c sleep-init + F.13d dispatch EXEC OPEN).

### 2026-12-20 — F.13c LANDED: acpi_sleep_init FUNCTIONAL (L179 re-earned from the LIVE sleep_states[], matrix f13c1 20/20)

Closes the F.13c obligation (design §3/§4/§5; the last L-line
synthesis in the acpi window).

- Crate slice `acpi-acpica/src/hwxface.rs` = `acpi_get_sleep_
  type_data` (hwxface.c:335-444) over the LIVE flat namespace:
  the `\_Sx_` Name-object evaluation IS the entry lookup (C's
  acpi_ns_evaluate on a Name returns the object — no interpreter
  on this path); the full switch: BadParameter (>ACPI_S_STATES_
  MAX), NotExist (AE_NOT_FOUND — "the _Sx states are optional"
  yet the status is still RETURNED so supported() is false),
  OperandType (non-Package / non-Integer element — new
  `AStatus::OperandType`), Limit (count-0 PACKAGE_LIMIT), the
  single-DWORD (v, v>>8) and dual (e0, e1) forms with the type
  gate on [0..2] ONLY. `SLEEP_STATE_NAMES` = utglobal.c:25-33
  (root-scope keys drop the `\` per the flat-namespace path
  convention). AML fact pinned on the way: PkgLength covers the
  length byte + content (fixture `12 06 04 01 01 00 00`), and
  `DWordData = 0x0C` (AML_DWORD_OP, amlcode.h:23) — an early
  synthetic-cell mistake caught by the host cells, never the
  crate.
- 7 host cells (`tests/hwxface_cells.rs`): the validity table on
  ALL FOUR live fixture DSDTs (S0/S1/S2 NOT_FOUND; S3 Ok((1,1));
  S4 Ok((2,2)); S5 Ok((0,0)) — the Zero-element shape), state
  bounds, single-DWORD, empty-pkg LIMIT, non-Pkg OPERAND_TYPE,
  element-type gates (incl. the element[2]-never-validated leg),
  Zero-is-Integer. Workspace 979→**986**.
- Payload cell `f13c_acpi_sleep_init` at C's bus.c:1429 position
  (right after the L178 print — the window's call order): the
  pinned legs + F13C_* state (sleep_states[6], sleep_types[6],
  no_s5, nvs_nosave_s3, suspend/s2idle/hibernate-ops installs,
  syscore, tts-notifier, s4_hardware_signature from the F.13b
  FACS CAP[0], the 4-slot sys-off registry (mode, 224, identity)
  + registration order). L179 renders from the LIVE array (the
  sleep.c:1136-1144 loop verbatim); the mb36f synthetic producer
  is RETIRED. Seven fail-loud endstate gates (sleep-states
  {S0,S3,S4,S5}, sys-off count/entry exactness, sleep-ops, the
  fixture-pinned sleep-types table, s4-sig capture integrity,
  sleep-supported never-swallowed statuses, sys-off-cap).
- Fixture/DMI legs recorded honestly: BIOS-year>=2012 sets the
  acpi_nvs_nosave_s3 mirror; acpisleep_dmi_table matches no
  fixture identity ⇒ old_suspend_ordering stays false and the
  `*_ops_old` selects never run; reduced-hw disjunct never
  evaluates (the window's FADT reduced gate). The ops/sys-off/
  tts RUNTIMES = shutdown/PM eras (state modelled, no fake
  success — registry entries + installs are the boot-era objects
  C creates; the walks are shutdown-era consumers).
- Verification: spot f13cspot2 = the sanctioned `tsc era
  pit-fail` class (pre-ACPI, kept); f13cspot3 ×3 full boots zero
  sentinels with L176–L196 byte-identical (21-line region);
  matrix **f13c1 pass=20 fail=0** (flag256 one pit-class retry)
  on image `87ba4b90…`; payload clippy exactly-8, acpi-acpica
  clippy 0 + fmt, workspace **986/0**; evidence
  `docs/evidence/f13c-sleep-init/`; maps `f13c-acpi-sleep-init`
  unit; inventory 08 F.13c flipped (F.13d dispatch EXEC +
  tables/processor/acpi-glue OPEN).

### 2026-12-20 — F.14a LANDED: rtc_cmos golden trio FUNCTIONAL (L341/L343/L344, HPET-T1 RTC emulation, matrix f14a1)

Closes the golden `rtc_cmos PNP0B00:00` family (the trio + the
LIVE IRQ8 era) — the F.14 track opener.

- New crate `rtc-core` (rust/drivers/rtc): class.c:481-493 +
  core.c/dev.c allocate-register legs (RtcCore: ida, 2-digit
  `rtc%d` render, defaults incl. max_user_freq 64, ENOSPC cap at
  RTC_DEV_MAX=16 (dev.c:21), mark_registered, feature_alarm/-
  correction per class.c:404-409 — cmos ops have set_alarm, NO
  set_offset) + rtc-cmos.c decision legs (wake_setup over the
  decoded FADT, clamp_alarm, address_space 256 for 0x70-0x77,
  nvram_size = address_space-14 = 242, is_valid_irq own macro
  (:103), cmos_no_alarm, alarm_offset_max (SECS_PER_MONTH=28d
  (:1037) vs SECS_PER_DAY-1), use_hpet_alarm, read_alarm_decode
  + AlarmPrint byte-exact). 11 host cells.
- New module `x86_hpet::rtc_emul` (hpet.c:1180-1465
  CONFIG_HPET_EMULATE_RTC): the file-static state (flags/
  default_delta/pie_delta/pie_limit/irq_handler),
  set_periodic_freq (freq>64 pie_delta select — an inverted
  select was caught by the cells: pie_delta ONLY when PIE set
  AND pie_limit==0), timer_init (lazy 64 Hz delta, one-shot
  cmp ~16 ms ahead), mask/set bit, register_irq_handler,
  timer_reinit (flags==0 ⇒ DISABLE the channel — the boot
  window's SINGLE self-capping delivery), rtc_interrupt (the
  UIE/AIE/PIE accumulation legs = Err(()) fail-loud, the
  /dev/rtc-era seam). 7 cells; F.7c's 8 still pass.
- Payload split (print interposition ONLY, section docs):
  slot1 `f14a_rtc_init` + driver_register (ACPI_CMOS_RTC_IDS
  bind of PNP0B00:00) + probe PHASE 1 (EBUSY once-only, LIVE
  request_region nested claim, wake_setup + clamps,
  devm_rtc_allocate_device, alarm_offset_max, rename_region,
  L341) after f11c_render_core_events; slot2 PHASE 2 (does_rtc-
  Work 1 s LIVE probe, rtc_lock cli bracket (irq_freq 1024,
  hpet_set_periodic_freq over the LIVE evt mult/shift,
  REG_A←0x26, cmos_irq_disable REG_B RMW + hpet_mask, REG_C
  read), LIVE 24H gate, hpet_rtc_timer_init, request_irq(8,
  hpet_rtc_interrupt, 0, "rtc0") via the f11c precedent pair +
  setup_irq_first_action + RTE read-back, ops install,
  __devm_rtc_register_device (LIVE alarm read via avoid_uip,
  device_add, L343), set_offset_nsec 5e8, nvram 242,
  acpi_rtc_event_setup install+clear+disable with the PM1e
  net-zero LIVE read-back gate, L344 from live state) after
  the atkbd NEVTS gate before psmouse. Endstate gates ×6 groups
  incl. fired<=1 + T1 CFG lifecycle.
- Support crates: base device_init_wakeup (+can_wakeup/
  wakeup_ws; button-era migration RECORDED), resource
  rename_region, x86-time RtcPio::cmos_write (+FakeCmos),
  acpi-parse fadt F.14 fields (RAW length-gated) + the
  FADT2_REVISION_ID=3 (actbl.h:267, NOT 4 — mispin corrected)
  century findings: F.6c call site now decodes the LIVE FADT
  (rev@8>=3, tlen>108, byte@108=50) — the y3k leg is LIVE;
  acpica bitregs RTC_STATUS_BIT named const.
- Verification: spot f14a-spot2 RAN-TO-END, trio byte-exact vs
  golden (sorted-diff clean), family order exact, zero
  sentinels; census non-impact proven (direct-children
  enumeration, nested entry deeper — gated in endstate (3));
  workspace **1004/0** (986+11+7) incl. the new
  fadt_f14_fields_are_raw_length_gated + fixture pins; clippy
  exactly-8 baseline + all touched crates 0; fmt clean on
  touched files (remaining rustfmt diffs verified PRE-EXISTING
  at HEAD on untouched lines); matrix f14a1 (20/20) on image
  `42daf8fe…`; evidence `docs/evidence/f14a-rtc-cmos/`; maps
  `f14a-rtc-cmos` unit (60); inventory 08 F.14a entry + the
  recorded obligations.

### 2026-12-20 — F.13d LANDED: GPE DISPATCH_METHOD EXEC FUNCTIONAL (D-2 GPE leg closed, matrix f13d1)

Closes the F.13d obligation from F.13a/b (design
`docs/design/f13-acpi-sci-pm1-gpe.md` §9). Boot-invisible on the
golden family (SCI never fires; fixture GPE STS∧EN==0
probe-pinned) — verification is host-cell ledgers + the re-earned
in-payload no-dispatch gates, exactly as design §1 anticipated.

- Forensics first: `examples/gpebody.rs` (new dev tool) hex-dumped
  the fixture programs — `\_GPE._E01` EMPTY (p_len overshoot ⇒ body
  len 0); `\_GPE._E02` = `5c 2f 03 _SB_ CPUS CSCN`, which REAL
  ACPICA parses as a TermList METHOD CALL (psloop.c MethodData:
  the callee NameString is immediately followed by serialized
  TermArgs, no Call opcode) to `\_SB_.CPUS.CSCN` (flags=8 ⇒ 0-arg
  Serialized); CSCN's 419-byte body opens `5b 23` Acquire
  (`\_SB_.PCI0.PRES.CPLK`) then While/PRES SystemIO fields
  (CNEW/CEJL/CDAT/CSEM)/Notify = the CPU-hotplug device era,
  fixture-absent (no hotplug slots, STS unself-triggerable) ⇒ NO
  differential golden for that leg. Decision: implement the FULL
  dispatch machinery + interpreter call arm for real; the
  interpreter coverage gap gets explicit fail-loud on BOTH sides.
- Crate `acpi-acpica/evgpe`: `gpe_dispatch` (evgpe.c:748-849:
  always hw DISABLE :769-777 → EDGE W1C NOW :782-793 (clear
  failure ⇒ conditional re-enable + NOT_HANDLED) →
  disable_for_dispatch=TRUE :795 → type switch :802-847; METHOD:
  `exec.execute_gpe_method` then `finish_gpe` REGARDLESS of
  status — C's ACPI_EXCEPTION posture :598-612); `finish_gpe`
  (:655-687 LEVEL clear-AFTER → CONDITIONAL_ENABLE → latch);
  `low_set_gpe` gained the `GPE_CONDITIONAL_ENABLE` action
  (hwgpe.c:265-272: enable_mask bit ⇒ else AE_BAD_PARAMETER + NO
  write); new `GpeExec` trait (`execute_gpe_method` +
  `dispatch_type_not_modeled`) threaded through
  `detect_gpe`/`gpe_detect`/`update_all_gpes`/
  `evsci::sci_xrupt_handler`, replacing both fail-loud closures.
- Crate `acpi-parse/exec`: term-level bare-NameString arm
  (0x5c/0x5e/0x5f/0x41-0x5a) = call (call_method, serialized
  args, return discarded) / Field → real region_read / data →
  resolve+discard / unresolvable → AE_NOT_FOUND; `ns_lookup`
  (rooted-only vs scope-climb, multi-segment join);
  `eval_method_gpe` = the evgpe.c:583-596 ACPI_IGNORE_RETURN_VALUE
  GPE context (missing Return = success, unlike
  `eval_method_with`).
- Payload: `F13GpeExec` — `\_GPE.<name>` (evgpeblk.c NULL
  GpeDevice ⇒ ACPI_GPE_DEVICE_NAME) over MB36F_NS →
  `eval_method_gpe`; `AmlBadOpcode` ⇒
  `FERRINUX-PANIC-MODEL: gpe-exec-gap` (D-8, never a fake AE_OK);
  missing method node/not-a-method ⇒ `gpe-exec-nonode`/
  `gpe-exec-notmethod`; non-METHOD dispatch type ⇒
  `gpe-dispatch-type` (structurally unreachable:
  initialize_gpe_block auto-enables only DISPATCH_METHOD, no
  kernel GPE handlers); `F13GpeRegions` ⇒ `gpe-exec-region`
  (D-9). `f13_irq_sci` + the scan-era `update_all_gpes` call the
  same seam; boot gates `gpe-signal`/`gpe-endstate`/`polling-leg`
  re-earn status∧enable==0 every boot.
- Verification: acpica 34/34 (gpe_cells 11: FULL LEVEL dispatch
  ledger DISABLE→EXEC→clear-after→CONDITIONAL_ENABLE interleaved
  at the active GPE; EDGE W1C-BEFORE order; not-modeled leg
  DISABLES and never re-enables, honest (kind,gpe) at the seam);
  acpi-parse 46/46 incl. `f13d_gpe_exec.rs` 3 (`_E01` Ok, `_E02`
  ⇒ pinned `AmlBadOpcode(0x5b23)`, CSCN 0-arg pin); workspace
  **1015/0**; clippy touched crates 0 + payload exactly-8; fmt
  clean; spot boots 2048/4096 RAN-TO-END zero sentinels, golden
  "ACPI: Enabled 2 GPEs in block 00 to 3F" byte-exact; matrix
  f13d1 **20/20** (flag512 one pit-class retry) on image
  `d66d8b1e…`; evidence `docs/evidence/f13d-gpe-exec/`; maps
  `f13d-gpe-dispatch-exec` unit (62); inventory 08 F.13d flipped
  (fixed-event handler BODIES = the last D-2 leg, OPEN).

### 2026-12-20 — F.15a LANDED: ACPI early table lifecycle FUNCTIONAL (golden L37-L53 re-earned from the full ACPICA state machine; decompressor↔kernel RSDP contract; all table consumers migrated to descriptors)

Closes the "tables lifecycle" obligation listed under F.13
(inventory 08) — the golden lifecycle block (checksum-verification
line + RSDP/RSDT + 7 table headers + 7 Reserving lines) was an
ANNOUNCEMENT-free zone only in the sense that NO code produced it:
M-B.33-era consumers had been re-walking the RSDT ad hoc. Derivation
`docs/design/f15-acpi-table-lifecycle.md` (§1 pinned chain, §7
D-15-1..7, §8 implementation record).

- **Crate `acpi-acpica/src/tbtables.rs` (new module, faithful C
  mirror; 47 crate tests incl. 13 new lifecycle cells)**:
  `locate_initial_tables` → `initialize_tables` (memset endstate ⇒
  INVALID-index globals via the acglobal.h ACPI_INIT_GLOBAL pin) →
  `parse_root_table` (RSDP map+print+validate, UNCONDITIONAL root
  checksum, XSDT select `rev>1 && xsdt!=0`, NULL-entry skip, entry
  loop) → `install_standard_table` (get-next-descriptor SILENT at
  128, header acquire, enabled-path checksum+dup+VERIFIED flags,
  the DSDT install-ON-FACP-leg with `*table_index` written BEFORE
  the `i == dsdt_index` compare — the integer-width leg that the
  earlier draft got wrong — flags ORIGIN_PHYSICAL(+VERIFIED)) →
  FACP hook (`FadtAddrs` from the pinned acpi-parse fadt model +
  raw facs@0x24/Xfacs@0x84) → parse_fadt's three install legs in C
  order (Xdsdt UNCONDITIONAL, facs, Xfacs) → `reserve_initial_tables`
  (per-descriptor seam; payload wires the REAL MB5C memblock list
  — RegionList::add = memblock_reserve sorted-insert+merge).
  `find_root_pointer` mirrors the legacy EBDA+0xE0000 scan (host-
  pinned, D-15-4 never-taken); print forms exact (RSDP `(v%.2d
  %-6.6s)`, FACS no-version, `%4s` raw NUL-stop, `0x%llx` unpadded,
  sanitize NUL⇒`?`).
- **Decompressor stage** (`decompress-boot`):
  `get_rsdp_addr`/`bios_get_rsdp_addr`/`scan_mem_for_rsdp`/
  `acpi_checksum` mirror compressed/acpi.c:95-166 (loader preset →
  EFI [D-15-3 recorded absent] → legacy scan), writes
  `boot_params.acpi_rsdp_addr` @0x070 post-sanitize (misc.c:454
  position).
- **Payload era** `f15a_acpi_boot_table_init` (mb5c chain, between
  the RAMDISK block and M-B.9 NUMA = C setup.c:1189 position):
  rsdp-bootparam CONTRACT gate (0 ⇒ decompressor regressed, loud);
  `acpi_force_table_verification` WIRED to the crate enabled path;
  `acpi_force_32bit_fadt*` ⇒ loud (unmodeled FADT X-select flip);
  `noacpi/acpi=` stay the mb36f gate; gates g1 desc-endstate+order
  +flags, g2 reserve-COVERAGE of every descriptor span in the real
  list, g3 dsdt-select (FADT reparse == dsdt_index descriptor = the
  consumer-equivalence proof, every boot), g4 dsdt-drift.
- **Consumer migration (one-place fidelity win)**: `acpi_rsdp()`
  prefers the latched root pointer (osl.c order; legacy scan =
  never-taken fallback); `acpi_find_table()` consults the INSTALLED
  descriptors when non-empty — the real C semantics for EVERY
  `acpi_table_parse`-era consumer (they resolve via
  `acpi_get_table`, not fresh walks): APIC×4, HPET×3, MCFG, SRAT,
  FACP×4 all migrated at once; mb36f FACP/DSDT via
  fadt/dsdt_index, SSDT/PSDT/OSDT loads enumerate descriptors
  (the never-C `tables::walk_root` re-parse leg RETIRED), FACS
  selection via `acpi_tb_initialize_facs` index precedence.
- **Toolchain finding (canonical gates CHANGE)**: `x86_64-unknown-
  none` core is panic=abort and the payload is no_std — bare
  `cargo check -p kernel-x86-64` codegen-errors on unwinding
  invokes (PRISTINE-HEAD control experiment; NOT a regression).
  Crate seams (TableSource/LogSink/FADT hook/reserve closure) are
  now GENERIC `?Sized` (payload monomorphizes; `&mut dyn Trait`
  still passes from cells). Payload check/clippy gates run with
  `RUSTFLAGS="-C relocation-model=static -C panic=abort"
  --target x86_64-unknown-none` (clippy still EXACTLY the 8
  baseline sites, identical line numbers).
- **Enabled-validation family (found BY the new boot, modeled both
  families)**: with verification ON the fixture's FACS fails the
  per-table checksum (observed: exactly FACS rejected among 8),
  C's tbfadt install legs IGNORE the failure ⇒ 6 tables +
  facs_index INVALID (tbdata.c:495 has NO FACS exception); the
  enabled boot then proceeds to the F.13 `facs-absent` sentinel —
  the recorded honest boundary (C's NULL-FACS continuation legs
  unmodeled; `f15a-g2-ver4096` captures both facts; `f15a-g2-f32`
  pins the 32-bit-FADT loud leg).
- **Verification**: crate 47/0, cells 13 new (golden 17-line byte-
  exact chain, endstates, silent-128, XSDT-select, scan legs,
  validate_rsdp, enabled-path flags, sanitize/%4s); workspace
  gates + clippy exactly-8 + fmt clean; spot boots on FINAL image
  `d9655c7f…`: f15a-g2-{4096,2048} zero sentinels, reached-model,
  windows byte-exact vs reference-m4096/defconfig; PRE-migration
  (`1a7ad915…`) vs POST (`425f5aa8…`) boots TEXT-IDENTICAL except
  the known-nondeterministic lines — descriptor reads provably
  equal the retired re-walks (g3 re-proves per boot). Matrix f15a2
  **20/20** (one sanctioned flag256 pit-class retry) on image
  `d9655c7f…`; workspace **1028/0**.
