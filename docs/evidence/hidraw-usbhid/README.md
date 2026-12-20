# hidraw + usbhid registration (evidence)

Unit id `hid` (recurrence-audit queue item 5).
Image `c6be14c9…` (`dist/build-record-hid.json`).

## What landed

- New crate `rust/fs/chardev` (fs/char_dev.c subset):
  `find_dynamic_major` (255..=234 then 511..=384),
  `alloc_chrdev_region` / `unregister_chrdev_region`,
  `cdev_init` / `cdev_add` (WHITEOUT + overlap
  rejection) / `cdev_del`, and the `MKDEV`/`MAJOR`/
  `MINOR` dev_t encoding.
- `drivers-hid::hidraw_init` is functional:
  `alloc_chrdev_region(0, 64, "hidraw")` (major 255),
  `class_register(&hidraw_class)` into the real
  `DeviceModel`/`KobjectTable`, `cdev_init` +
  `cdev_add`, with the C error-unwind paths. The
  `raw HID events driver` print is gated on success.
- `hid_init`: `hid_quirks_init` modeled (no-param
  success; malformed `vendor:product:quirks` rejected
  with -EINVAL) ahead of the already-real F.25a
  `usb_register`; the `usbhid:` print is gated on both.

## Verification

- Matrix: label **hid pass=20 fail=0 (of 20)**; 8 boots.
- Host tests: fs-chardev 3/3, drivers-hid 3/3
  (major 255 allocation, class+cdev registration,
  duplicate-class failure unwind, quirks legs);
  workspace 1108 individual tests, 0 failures.
  fmt clean, clippy clean.
