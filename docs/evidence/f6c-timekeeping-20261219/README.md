# F.6c — timekeeping core + RTC persistent clock + tick seam (2026-12-19)

Scope (design `docs/design/f6c-timekeeping-tick-notes.md` + the
crate module headers, all line-cited against the pinned
`/home/jeremy/ferrinux-ref/linux` v7.3.9):

- **New crate** `rust/kernel/time/timekeeping`
  (`src/lib.rs` + `src/ntp.rs`, 16 host cells in
  `tests/timekeeping_tests.rs`): the frozen
  `kernel/time/timekeeping.c` boot core (timekeeping_init,
  tk_setup_internals, forward_now, __timekeeping_advance +
  logarithmic_accumulation + accumulate_nsecs_to_secs + the
  adjust/apply_adjustment warn/overflow/underflow legs,
  timekeeping_update_from_shadow + tk_fast latches,
  change_clocksource/timekeeping_notify, readers + valid_for_hres)
  and the `kernel/time/ntp.c` boot subset (ntp_init/ntp_clear/
  ntp_update_frequency/second_overflow leap machine + drain trio +
  offset_chunk).
- **RTC read** `rust/arch/x86/kernel/time/src/rtc.rs`
  (8 host cells in `tests/rtc_tests.rs`): mach_get_cmos_time →
  mc146818_get_time → mc146818_avoid_UIP over the live 0x70/0x71
  pair (payload `F6cRtcPio`: outb/inb_masked + PIT udelay),
  RTC_ALWAYS_BCD decode, ACPI-century/year≤69/mon-- legs,
  mktime64/rtc_tm_to_time64. Set-direction legs recorded absent.
- **Tick seam**: `tick_periodic`'s `update_wall_time()`
  (tick-common.c:99) is now a REAL `&mut dyn FnMut()` parameter —
  the RECORDED obligation retired; the tick host cell pins
  once-per-tick firing (WALL_UPDATES).
- **Payload**: F6C_TK/F6C_NTP statics; the L115 window runs the
  REAL timekeeping_init (RTC wall + sched-clock boot offset +
  jiffies bind, exact-geometry live gates); the L258 done_booting
  window additionally runs the `change_clocksource` leg (forward
  jiffies + rebase tsc-early at rdtsc, IF-save/restore bracket,
  C `if (curr != best && !timekeeping_notify(best))` order);
  f6c_ticker_read dispatch (jiffies→tsc-early at the switch);
  the per-tick era-exactness gate (ntp_error EXACTLY 0, multiplier
  pinned to the published slot value — both boot clocks are exact);
  f7c_ktime_get/f7c_valid_for_hres rewired to live timekeeper
  state.

## Gates

- Host workspace: **767 passed / 0 failed** (743 F.7b-live-2
  baseline + 16 timekeeping + 8 rtc).
- `cargo clippy` (host, all targets): timekeeping, x86-time, tick —
  **0 warnings**.
- Payload clippy `--target x86_64-unknown-none`: **exactly the 8
  pre-existing main.rs warning sites** (103, 2269, 2987, 2988,
  3761, 3847, 3954, 4335 at HEAD post-edit — none in F.6c code).
- `rustfmt --check`: all touched files clean (main.rs had exactly
  one F.6c-region diff, applied).
- Image: `dist/ferrinux-mb1-x86_64.bin` sha256
  `0f33611d68a37d18cb39091b34bc515c80fd28e23a867594036afbed719cea55`
  (milestone f6c, record `f6c-timekeeping`).
- Boot matrix `f6c-timekeeping`: **20 pass / 0 fail** —
  `matrix-f6c-timekeeping/` (raw per-boot logs + attempts ledger;
  flag-512 took 3 attempts — pit-fail class only, the frozen
  documented flake policy, other boots 1-attempt).

## Verification contract (functional, not log-only)

The boot matrix re-earns the byte-exact windows (L115 jiffies
registration, L258 switch line) UNCHANGED; the F.6c functional
claims stand independently on: (1) the 16+8 host cells asserting
real state transitions with exact derived values; (2) the payload
live gates at both window sites (bind geometry, rebase geometry,
forward consumption via cycle_last, ntp_error exactness); (3) the
per-tick era-exactness assertion executed on the BOOT VMs inside
the IRQ handler path (any drift = loud sentinel, all 20 boots
clean); (4) downstream consumers rewired to real state
(ktime_get, valid_for_hres) with the golden stream unchanged.

## Still tracked (recorded, never faked)

clock_was_set kworker execution (enqueued bit modeled);
tsc_cs_enable vclocks (vdso era); adjtimex syscall NTP inputs;
suspend/resume + pvclock/vsyscall actuation; sleeptime injection;
aux timekeepers (empty); mach_set_cmos_time/mc146818_set_time
(sync_hw_clock era); update_process_times/profile_tick.
