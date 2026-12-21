# Fixed-event handler bodies (power/sleep buttons)

Unit id `fixed-events`. Image `83607c99…`
(`dist/build-record-fixed-events.json`).

## What landed

The last D-2 leg of F.10: the fixed-event handler
bodies in `rust/drivers/acpi/button`:

- `acpi_button_event` (button.c:511-515): queues the
  deferred notify and returns `ACPI_INTERRUPT_HANDLED`.
- `acpi_button_notify` (button.c:473-507): wakeup
  event, suspended/WAKE gate, KEY_SLEEP-vs-KEY_POWER
  selection from the device keybit, press/sync/
  release/sync via the input core, `++pushed`
  netlink counter.
- The SCI dispatch sink in the payload routes
  POWER_BUTTON/SLEEP_BUTTON events to the button
  crate (previously a fail-loud panic); other fixed
  events (RTC) stay fail-loud.

The boot fixture never dispatches (PM1 STS 0), so
boot behavior is unchanged — the value is host-cell
verification of the bodies.

## Verification

- Host cells: button crate 6/6 (2 new: power notify
  path with suspended/WAKE gates, sleep keycode);
  workspace 1134/0.
- Matrix: `fixed-events pass=20 fail=0 (of 20)`.
