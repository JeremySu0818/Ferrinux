# Netconsole device (evidence)

Unit id `netconsole` (recurrence-audit queue item 4).
Image `d88b4015…` (`dist/build-record-netconsole.json`).

## What landed

The F.26a netconsole Boolean-flag leg is FUNCTIONAL:

- `rust/drivers/net/netconsole` — `init_netconsole`
  (netconsole.c:2699) with the `netconsole=` `__setup`
  split on `;`, `alloc_param_target` (`+`/`r` prefixes),
  `netconsole_parser_cmdline` (ports, IPv4/IPv6 via
  `netpoll_parse_ip_addr`, dev-name/dev-MAC, remote MAC,
  trailing-`/` requirement, version-mismatch rejection),
  the target list, `alloc_workqueue("netconsole")`,
  `register_netdevice_notifier` (+ duplicate/ENOENT
  handling), the non-dynamic `dynamic_netconsole_init`
  no-op, and `netconsole_netdev_event` deactivation /
  resume-queueing transitions.
- The payload registers the `netcon_ext` / `netcon`
  consoles through the real printk `register_console`
  (new printk.c:4134 `CON_ENABLED` self-enabled
  acceptance leg) only for kinds present in
  `console_type_needed`, and prints `network logging
  started` only after a successful init plus the
  workqueue/notifier endstate gates. Failure prints
  `netconsole: cleaning up` and panics fail-loud.
- Retired `kernel-tail::netconsole_init` /
  `NetconsoleState`.

## Verification

- Matrix: label **netconsole pass=20 fail=0 (of 20)**;
  8 boots, first attempt each.
- Host tests: `drivers-netconsole` 9/9 (empty-config
  golden path, basic/IPv6/omitted-field parsing,
  malformed configs, `+r` prefixes, whole-init failure
  cleanup, notifier transitions); printk 14/14 (new
  `CON_ENABLED` leg); workspace 1104 individual tests,
  0 failures. fmt clean, clippy clean.
- Spot boot with `netconsole=@192.168.1.2/eth0,
  @192.168.1.1/`: target parsed, console registered,
  `network logging started` printed, zero sentinels.

## Honest absences

`netpoll_setup`'s real `dev_get_by_name` binding (no
net_device core yet — dev-name/dev-MAC presence models
the lookup), packet emission, configfs dynamic
reconfiguration, and the skb-pool refill work are not
modeled.
