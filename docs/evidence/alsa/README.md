# ALSA device registry scan (evidence)

Unit id `alsa` (recurrence-audit queue item 7).
Image `4d1f4ac1…` (`dist/build-record-alsa.json`).

## What landed

- New crate `rust/sound/core` — `snd_cards[]` registry
  (32 slots, `CONFIG_SND_MAX_CARDS` default):
  `snd_card_add` (device_add occupancy), `snd_card_ref`
  / `snd_card_unref` (slot lookup + refcount),
  `alsa_sound_last_init` scanning all slots in order.
- The payload prints `ALSA device list:`, one
  `  #<idx>: <longname>` line per card found from the
  real scan, or `  No soundcards found.` when the
  registry is empty (this fixture). Retired
  `kernel-tail::alsa_device_list_lines`.

## Verification

- Matrix: label **alsa pass=20 fail=0 (of 20)**.
- Host tests: sound-core 3/3 (empty scan, ordered
  two-card scan with balanced refcounts, occupied /
  out-of-range rejection); workspace 1117 individual
  tests, 0 failures. fmt clean, clippy clean.
