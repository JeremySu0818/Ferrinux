# Driver banner pr_fmt prefixes

Unit id `banner-prefixes`. Image `78894eab…`
(`dist/build-record-banner-prefixes.json`).

## What landed

Three registration prints were already functional
but missing their pr_fmt prefixes, so they did not
match the golden:

- `sky2: driver version 1.30` (sky2_init_module)
- `hid: raw HID events driver (C) Jiri Kosina`
  (hidraw_init)
- `9pnet: Installing 9P2000 support` (p9 init)

## Verification

- Spot boot: all three lines byte-match the golden.
- Matrix: `banner-prefixes pass=20 fail=0 (of 20)`.
