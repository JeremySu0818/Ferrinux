# F.14a — rtc_cmos golden trio (L341 wake / L343 registered / L344 alarms)

Landed 2026-12-20 (matrix `f14a1`; image sha256 `42daf8fe…`
in `image-sha.txt`; spot boot `f14a-spot2-boot.log`).

## Scope

`rtc_init` (class.c:481-493) + `platform_driver_probe
(cmos_platform_driver)` + `cmos_do_probe` (rtc-cmos.c:963-1200)
over the crate stack `rtc_core::{core,cmos}` (NEW crate),
`x86_hpet::rtc_emul` (NEW module), base class/device/resource/irq
layers, `acpi_acpica::{bitregs,hw,evevent}` and the LIVE CMOS seam
(`x86_time::rtc::RtcPio` via `F6cRtcPio`). The three golden lines
render byte-exact (diff-clean vs the reference capture) at their
golden slots:

```
rtc_cmos PNP0B00:00: RTC can wake from S4            (after serio: i8042 AUX port)
rtc_cmos PNP0B00:00: registered as rtc0              (after input1)
rtc_cmos PNP0B00:00: alarms up to one day, y3k, 242 bytes nvram, hpet irqs   (before input3)
```

## Print interposition (the ONLY reordering)

C runs the cmos probe on the init thread while the atkbd kworker
prints input1 concurrently. The payload SUSPENDS the probe after
`rename_region` (phase 1, inside the driver_register/binding leg,
slot 1 after `f11c_render_core_events`) and RESUMES after the
input1 render (slot 2, before the psmouse block). The split point
sits in the probe's print-free middle (between
`device_init_wakeup` and `mc146818_does_rtc_work`), touching
nothing the atkbd ladder reads; every leg keeps upstream order
within its phase.

## FADT decode findings (all re-verified against pinned source)

- `header.revision` is byte @8 of the FADT (QEMU fixture = 3);
  `minor_version` is @16 (0x42 on the fixture — an earlier
  mispin read it as the revision).
- `FADT2_REVISION_ID = 3` (include/linux/acpi.h:267) — NOT 4.
  The century consumer gate is `revision >= 3 && century`
  (rtc-mc146818-lib.c:131-133).
- The fixture century byte @108 = 50 (0x32) ⇒ the F.6c
  wall-clock century leg is LIVE: the F.14a call site decodes
  the live FADT (`rd8(fadt+8) >= 3`, `tlen > 108`,
  `rd8(fadt+108)`, `None` if 0) and feeds `f6c_century`.
- `Fadt::parse` keeps century/alarm-flag fields RAW
  length-gated (ACPICA copies by declared length); the
  rev-gate lives at the consumer, matching upstream.
- Decode leg `if (century > 19) year += (century-19)*100`
  already landed in x86-time (F.6c era); the y3k print leg
  takes `century != 0` ⇒ "y3k" on this fixture.
- Alarm flags: DAY_ALARM @0x6A = 0, MONTH_ALARM @0x6B = 0
  ⇒ `alarm_offset_max = SECS_PER_DAY - 1` and the day/month
  alarm registers are skipped by `cmos_read_alarm` (decode
  leaves them -1).

## HPET RTC emulation (CONFIG_HPET_EMULATE_RTC)

`x86_hpet::rtc_emul` mirrors arch/x86/kernel/hpet.c:1180-1465:
`hpet_set_periodic_freq(1024)` (freq > 64 ⇒ pie_delta,
pie_limit stays 0), `hpet_rtc_timer_init` lazily derives
`default_delta` from the LIVE channel-0 mult/shift and arms T1
one-shot ~16 ms ahead; `hpet_rtc_interrupt` runs
`hpet_rtc_timer_reinit` FIRST and its `flags == 0` leg DISABLES
the channel ⇒ a single self-capping delivery, then silent
`IRQ_HANDLED`. The endstate gate accepts fired==0 (channel still
armed) OR fired==1 (self-disabled), asserts fired ≤ 1 and the
matching T1 CFG state — never requires firing (the timing vs the
psmouse ladder is host-dependent). The UIE/AIE/PIE accumulation
legs (mc146818_get_time + rtc_update_irq dispatch) are the
ioctl-era seam: `Err(())` fail-loud, never a fabricated dispatch.

## Fixed-event net-zero proof

`acpi_rtc_event_setup` = `acpi_install_fixed_event_handler`
(which itself clears+enables, evxface.c:614-616) then
`acpi_clear_event` + `acpi_disable_event` (rtc-cmos.c:815-822).
The payload reads PM1e before/after and asserts the RTC enable
bit (0x0400) ends CLEAR with every other bit UNDISTURBED; the
endstate gate additionally checks the slot installed with
handler id 3, enabled==false, and the PM1 STATUS RTC bit W1C'd.

## Census non-impact

Both ioport censuses (`PNP0B00:00` entries) enumerate the PCI0
window's DIRECT children. The F.14a claim nests the new `rtc0`
entry one level DEEPER (inside the F.10c PNP0B00:00 firmware
claim — the C `__request_region` descend-into-contained-
non-BUSY-child leg), and does not change the PNP0B00:00 entry's
own span/flags/name. No census expectation needed changing;
the nested entry is gated instead by the F.14a endstate group
(3) (name "rtc0" post-rename, (0x70,0x77), flags
IORESOURCE_IO|IORESOURCE_BUSY, parent PNP0B00:00, childless).

## Recorded absences (never falsely reported)

cdev core + rtc chrdev MAJOR (unobservable; bsg-251 pin stays
separate); nvmem provider registration (size leg live); procfs
`/proc/driver/rtc`; hctosys (config unset on this family — the
golden has no line); the wakeup_source OBJECT behind
`device_wakeup_enable` (attach state real, sysfs/debugfs legs
PM-era); suspend/resume/shutdown ops; the `rtc_dev`
fops/ioctl runtime (the Err(()) seams above are its fail-loud
boundaries); the button-era `device_init_wakeup` migration onto
the new base leg (later PM unit).

## Verification record

- Workspace tests: **1004/0** (986 + 11 `rtc_cells` + 7
  `rtc_emul_tests`; x86-time FakeCmos gained `cmos_write`).
- Clippy: kernel-x86-64 exactly the 8 pinned main.rs baseline
  sites; rtc-core/drivers-base/x86-hpet/x86-time/resource/
  acpi-acpica/acpi-parse clippy 0 (4 `result_unit_err` allows
  documented at the rtc_emul Err(()) seams).
- fmt: clean on every touched file; the remaining
  `hpet/src/lib.rs`/`hpet_tests.rs`/`devices_scan.rs` rustfmt
  diffs are PRE-EXISTING debt verified at HEAD on untouched
  lines.
- Spot boot `f14a-spot2`: RAN-TO-END, trio lines byte-exact vs
  golden (sorted-diff clean), zero model sentinels, family
  order L340-AUX → wake → input1 → rtc0 → alarms → input3 →
  `FERRINUX-MB5A: done`.
- Matrix `f14a1`: 20 boots (4 memory sizes × 5 configs), gate
  = the committed artifact; result appended below on completion.

## Matrix f14a1 result

**pass=20 fail=0 (of 20)** on image `42daf8fe…` (`image-sha.txt`).
Per-config `cmp-*.txt` verdicts: all DIFF-PASS / byte-exact
(meminfo, cmdline/logbuf, rcu window, zonemap, mem-map census
across 256/512/2048/4096 × reg/flag). Retries
(`attempts.txt`): `flag256 attempts=2` — the ONE retry ended in
`FERRINUX-PANIC-MODEL: tsc era pit-fail out of model 0x0`
(`logs/attempts/flag256.try1.log`), the sanctioned pre-existing
tsc-era flake class (same class and config as the F.13c
matrix's retry); every other config green on the first attempt.
Ledger + raw logs preserved under
`/tmp/opencode/matrix-f14a1/` (copied: `matrix.out`,
`attempts.txt`).
