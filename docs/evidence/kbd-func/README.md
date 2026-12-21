# KDGKBSENT / KDSKBSENT func_table legs

Unit id `kbd-func`. Image `1e00a901…`
(`dist/build-record-kbd-func.json`).

## What landed

`drivers/tty/kbd.rs`: `vt_kdskbsent` (in-place copy when
the current string is at least as long, else replace with
kmalloc-ownership tracking) and `vt_do_kdgkb_ioctl`
(KDGKBSENT readback, KDSKBSENT with perm + strndup NUL
requirement) over the `KbsEntry` model of the user buffer
(keyboard.c:2069-2128).

## Verification

- Host cells (`drivers/tty/tests/kbd_ioctl.rs`, 10/10):
  empty readback, set/read, in-place shorten, no-perm
  refusal, no-NUL `-EFAULT`.
- Matrix: `kbd-func pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-tty` clippy-clean.
