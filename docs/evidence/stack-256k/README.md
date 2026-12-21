# Boot-stack 256 KiB bump (stack-256k)

Unit id `stack-256k`. Image `a5e179ae…`
(`dist/build-record-stack-256k.json`).

## Diagnosis

The intermittent boot hang after the F.14a
`rtc_cmos … RTC can wake from S4` line was a
**stack underrun**, not a subsystem race:

- `libps2::wait_flag` spins while `JIFFIES_64 <
  deadline`; the timer IRQ fires (`v=30` in the
  `-d int` trace) but `JIFFIES_64` held
  `0x10af733` — a return address, not a tick count.
- `JIFFIES_64` sits 88 bytes below `boot_stack`
  (the `.bss` object directly under the unified
  boot stack). A deep probe chain (F.11c
  atkbd/psmouse `driver_attach` → `wait_flag`,
  plus IRQ entry frames) exceeding the 64 KiB
  floor writes saved return addresses into it,
  freezing the deadline check forever.
- QEMU monitor confirmed: `RIP` pinned in
  `wait_flag`, `JIFFIES_64` unchanged across 5 s.

## Fix

`boot_stack` `.fill` 0x10000 → 0x40000 (64 KiB →
256 KiB, NOBITS — no image-size cost), following
the documented 2x → 4x capacity precedent for the
unified-stack architecture. The frame-budget pass
(`#[inline(never)]`, static tables) remains the
follow-on; this restores headroom.

## Verification

- 5/5 spot boots (2048 MiB) pass; previously the
  same image hung ~50% of boots.
- Matrix: `stack-256k pass=20 fail=0 (of 20)`;
  workspace tests green.
