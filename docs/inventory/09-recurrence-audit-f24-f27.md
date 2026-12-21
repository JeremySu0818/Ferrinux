# Historical recurrence audit of F.24–27 (2026-12-21)

The queue below records the audit-time state. Verify later changes against
source and evidence. Use [the dependency plan](../../PLAN.md) for current work.


Scope: re-inspection of the actual implementation paths of the
F.24–F.26b units (and the F.27a work in flight) against the
permanent functional-first enforcement rules in `AGENTS.md`.
Passing boot-log comparisons were NOT treated as evidence.
Historical evidence and legitimate implementations are
preserved; inaccurate `FUNCTIONAL` classifications are
corrected here and in `maps/upstream-map.toml` / `PROGRESS.md`
by the follow-up docs commit. No implementation was deleted.

## Classification legend

- **FUNCTIONAL** — real upstream-equivalent state transitions,
  resource allocation, registration in a live registry, side
  effects, and downstream consumers; print originates from the
  operation.
- **PARTIAL** — real computation/rendering from live inputs,
  but a named subsystem operation is absent (recorded honest
  absence); the print is not a false success claim about the
  absent operation.
- **ANNOUNCEMENT-ONLY** — Boolean flag / unconditional print
  with no underlying registration, allocation, or side effect.
  Counts as unimplemented under `AGENTS.md` §Acceptance.

## Findings

### F.24a AHCI probe — FUNCTIONAL (verified)
`drivers-ata::ahci_probe` performs live BAR5 register reads,
HOST_RESET/HCTRL writes, banner from live version/cap/cap2/
port_map, port descriptors, and `ScsiHostRegistry` host
numbering. Host-detection legs recorded absent (fixture has
no devices). No change.

### F.24b Intel Ethernet (e1000e) — FUNCTIONAL (verified)
Real MMIO probe + RAR0 MAC read after CTRL.RST. No change.

### F.25a driver banners — PARTIAL
- `drivers-usb::UsbDriverRegistry`: real register/deregister
  with duplicate-name `-EINVAL`. FUNCTIONAL as registration
  (upstream `usb_register_driver`'s boot effect is exactly
  this; no fixture devices match).
- `drivers-net-marvell::sky2_init_module`: returns a
  `PciDriver` record + version string; there is no
  `pci_register_driver` side effect in any PCI driver
  registry. Reclassify the sky2 leg as PARTIAL (record
  only); the usb legs stay FUNCTIONAL.
- `drivers-hid` (F.25b): `hidraw_init` is print-only (no
  class/cdev registration) — ANNOUNCEMENT-ONLY; `usbhid_init_print`
  is print-only — ANNOUNCEMENT-ONLY. (The F.25b i801 probe
  and dm misc registration are real; see below.)

### F.25b cluster — MIXED
- dm (`drivers-md`): real `MiscRegistry` registration, minor
  253. FUNCTIONAL.
- i801 (`drivers-i2c`): real enable/host-enable MMIO and
  `i801_read_byte` transaction engine; SPD type from the
  live DMI memdev walk. FUNCTIONAL (block/PEC/host-notify
  legs recorded absent).
- hidraw + usbhid: ANNOUNCEMENT-ONLY (see F.25a).

### F.25c net families — MIXED
- `inet6_init` / `packet_init`: real `SocketCore::sock_register`
  slot fills. FUNCTIONAL.
- `xfrm_init`, `seg6_init`, `ioam_init`, `p9_client_init`,
  `dns_resolver_init`, `nf_ct_irc_init`: Boolean-flag + print,
  no netlink socket, FIB registration, key-type registration,
  or helper registration. ANNOUNCEMENT-ONLY.

### F.26a tail-initcall cluster — MIXED
- FUNCTIONAL: `sched_clock_marking_stable` (real offset
  computation from live TSC stamps), `read_magic_time` +
  `rtc_time_line` + `magic_number_line` (real hash from the
  live CMOS RTC), `ipi_shorthand_line` (parameter reflection
  of the real `no_ipi_broadcast` flag), `demotion_targets_line`
  (real conditional on live NUMA node count).
- ANNOUNCEMENT-ONLY: `taskstats_init` (no genl family
  registration — no genl registry exists in the tree),
  `certs_init` (no certificate parsing/keyring — none exists),
  `netconsole_init` (no net device / netlink notifier — none
  exists), `cfg80211_reg_init` (hardcoded "Loaded X.509
  cert" lines; no cert load/verify).

### F.26b tail remainder — MIXED
- PARTIAL: `firmware_load_failed_line` (real renderer; the
  `-2` is supplied by the payload — no firmware search
  machinery exists to produce it), `check_stack_usage_line`
  (real renderer; the kworker measurement is pinned by the
  payload — no stack-usage accounting exists).
- ANNOUNCEMENT-ONLY: `alsa_device_list_lines` (unconditional
  "No soundcards found."; no soundcard registry scan exists),
  `cfg80211_reg_load_failed` (unconditional failure print;
  no firmware search exists).

### F.27a port probe — FUNCTIONAL (in verification)
`ahci_port_start` / `ahci_hardreset` / `ata_identify_device`
perform real MMIO register programming, COMRESET, PxCI
command issue, and PRDT data transfer; link/device prints
originate from live PxSSTS/PxSCTL and the IDENTIFY block.
(See `docs/design/f27a-port-probe.md` debugging record.)

## Replacement queue (dependency order)

1. **genl registry + real `taskstats_init`** — netlink
   generic-netlink family table in `rust/net/core`, then
   `taskstats_init` registers the real family (family id,
   ops, version) and prints from success. Unblocks the
   F.26a taskstats leg.
2. **firmware-loader search** — `firmware_loader` core
   (direct path + fallback) over the initramfs cpio; re-earns
   the F.26b regulatory.db `-2` and the F.26a regdb failure
   from a real search miss. Unblocks the two firmware legs.
3. **keyring + compiled-in cert parsing** — `security/keys`
   keyring + X.509 DER parse for the compiled-in lists;
   re-earns `certs_init` and the regdb cert loads. Large;
   sequenced after (1)–(2).
4. **netconsole device** — net_device + netlink notifier
   registration; re-earns `netconsole_init`. Sequenced with
   the net-device core.
5. **hidraw class/cdev + usbhid driver registration** —
   re-earns the F.25b hid legs from real registration.
6. **xfrm/seg6/ioam/p9/dns/irc registrations** — each from
   its subsystem's registry once that subsystem lands;
   until then the legs stay ANNOUNCEMENT-ONLY and are
   reported as such.
7. **ALSA device registry scan** — re-earns
   `snd_last_device_init` from a real scan (empty on this
   fixture, but computed, not hardcoded).
8. **stack-usage accounting** — `check_stack_usage` from
   live per-task stack low-water marks at exit.

Until a leg is re-earned from its real producer, its print
remains byte-exact (the window gates stay green) but its
status is reported as above — never as FUNCTIONAL. The
`Run /init` line must not be emitted until a real
fork/execve + ELF loading path exists.
