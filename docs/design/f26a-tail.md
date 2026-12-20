# F.26a — the tail-initcall cluster (FINAL design)

Landed unit: `f26a-tail` (maps/upstream-map.toml unit 87).
Golden witnesses: L156 (`PM: RTC time`), L366-L380 (IPI
shorthand, sched_clock marking stable, taskstats, X.509
certificates, demotion targets, PM magic number, netconsole,
cfg80211 regdb certs + failed load).

## 1. The C call chain (line-verified, 7.3.9)

Initcall order (core_initcall `early_resume_init` in the
post-Memory window; late_initcall cluster after the net
families):

1. `early_resume_init` (drivers/base/power/trace.c:277):
   `read_magic_time` reads the RTC (`mc146818_get_time`,
   prints `RTC time: %ptRt, date: %ptRd`), computes the hash
   (tm_year ≤100 fold, months ×100, days ×1200, hours
   ×33600, 3-minute intervals ×806400) and stores it.
2. `print_ipi_mode` (arch/x86/kernel/apic/ipi.c:26,
   late_initcall): `IPI shorthand broadcast: %s` (enabled
   unless `no_ipi_broadcast=`).
3. `sched_clock_init_late` (kernel/sched/clock.c:228) →
   `__set_sched_clock_stable`: stamps tick_gtod (ktime_get_ns)
   + tick_raw (sched_clock), computes `__sched_clock_offset
   = tick_gtod + __gtod_offset - tick_raw`, prints
   `Marking stable (%lld, %lld)->(%lld, %lld)`. The values
   are TSC measurements (permitted-drift class).
4. `taskstats_init` (kernel/taskstats.c:697):
   `genl_register_family` + `registered taskstats version 1`.
5. `load_system_certificate_list` (certs/system_keyring.c:284,
   late_initcall): `Loading compiled-in X.509 certificates`
   (the system list load; the Loaded prints come from the
   regdb loader below).
6. `dump_demotion_targets` (mm/memory-tiers.c:412): single
   node, no demotion tier → `Demotion targets for Node 0:
   null`.
7. `late_resume_init` (drivers/base/power/trace.c:286):
   `  Magic number: %d:%d:%d` from user/file/dev (USERHASH
   16 / FILEHASH 997).
8. `netconsole_init` (drivers/net/netconsole.c:2768):
   `netconsole: network logging started`.
9. `reg_init` (net/wireless/reg.c:749): the regulatory
   database Loading print + the two shipped regdb cert
   prints (`Loaded X.509 cert 'sforshee: …'`, `'wens: …'`)
   + `failed to load regulatory.db` (the firmware request
   finds no regulatory.db on this fixture).

## 2. Implementation

- `rust/kernel/tail`: `ipi_shorthand_line`, 
  `sched_clock_marking_stable` (offset computation + line),
  `taskstats_init` / `certs_init` / `netconsole_init` /
  `cfg80211_reg_init` (registration state + print line(s)),
  `demotion_targets_line`, `read_magic_time`,
  `magic_number_line`, `rtc_time_line`.
- Payload `f26a_early_resume_init` (mb34, after the futex
  line): the RTC read via `mc146818_get_time` + the FADT
  century walk (the F.6c era's LIVE pattern) → the PM: RTC
  time print + the hash store.
- Payload `f26a_tail_initcalls` after `f25c_net_families`:
  the eight legs in golden order (the sched_clock stamps
  from live `ktime_get` + `sched_clock_now`).

## 3. Harness contract

`check_rcu_window` [4]: the `PM: RTC time:` anchor is now
included, shape-checked on BOTH sides (host-derived values;
the magic number is RTC-derived and equally drift-tolerant).
The rest of the cluster sits outside every checker window.

## 4. Honest absences (recorded)

- The sched_clock stable-mark's `__gtod_offset` is modeled
  as the early-init value (0 in this model; the golden's
  26641693 is a measurement from `sched_clock_init` — a
  permitted-drift class, like the TSC frequency lines).
- The kworker stack-depth line (L374, async) and the ALSA
  device list (L377-378) belong to later units.
- The regdb firmware load machinery (the failure print is
  the fixture's -ENOENT outcome).

## 5. Verification plan

- fmt clean; clippy exactly the 8 baseline payload sites + clean
  kernel-tail; workspace tests.
- Spot boots (zero sentinels, reached-model, the cluster in
  order): reg/flag × 4096 + 2048, reg × 512/256.
- compare_boot DIFF-PASS (m4096 + defconfig); 8 window-checker
  runs rc=0 (incl. the new [4] RTC-time shape check).
- Matrix f26a: 8 boots × {reg,flag} × {256,512,2048,4096},
  20 comparisons.
