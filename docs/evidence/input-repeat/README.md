# Input software autorepeat

Unit id `input-repeat`. Image `bb9c2cc8…`
(`dist/build-record-input-repeat.json`).

## What landed

`drivers/input` (input.c:87-101, 2288-2323):
`input_enable_softrepeat` (rep[] + timer-function flag),
`input_start_autorepeat` / `input_stop_autorepeat`
wired into the EV_SYN flush, and `input_repeat_key`
(value-2 re-report + REP_PERIOD re-arm, inhibited /
key-up guards).

## Verification

- Host cells (`drivers/input/tests/softrepeat.rs`, 4/4):
  arm + fire + re-arm, release disarm, no-softrepeat
  no-arm, inhibited no-fire.
- Matrix: `input-repeat pass=20 fail=0 (of 20)`;
  workspace tests green; clippy clean.

## Recorded absences

Wheel-callback wiring (the timer wheel delivers
`input_repeat_key` in the payload era; the core drives
it from `now_jiffies` here), `input_inhibit_device` /
`input_uninhibit_device` user-space setters.
