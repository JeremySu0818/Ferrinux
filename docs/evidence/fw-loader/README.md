# Firmware-loader search (evidence)

Unit id `fw-loader` (recurrence-audit queue item 2).
Image `49754dae…` (`dist/build-record-fw.json`).

## What landed

The F.26b `regulatory.db` failure prints are earned from a
real search miss:

- `rust/kernel/firmware` — newc cpio parsing
  (`parse_cpio_newc`, `init/initramfs.c` semantics) +
  `fw_get_filesystem_firmware` (drivers/base/firmware_loader/
  main.c:489): the `fw_path` candidate walk
  (`updates/<release>`, `updates`, `<release>`, plain;
  no compression legs — `CONFIG_FW_LOADER_COMPRESS` off)
  with `-ENOENT` on a miss, and `request_firmware`
  (direct search + platform/sysfs fallback returning the
  original error).
- Payload: `populate_rootfs` now really gunzips the initrd
  (`decompress-gz::gunzip_to`) and parses its file table
  into the retained `INITRAMFS_CPIO`/`FW_TABLE` statics
  (fail-loud on gunzip/parse failure or overflow);
  `f26b_tail_remainder` searches for `regulatory.db` and
  prints the `-2` failure + cfg80211 failure only on a
  real miss.

## Verification

- Matrix: label **fw pass=20 fail=0 (of 20)** on image
  `49754dae…` (`/tmp/opencode/matrix-fw/`); all 8 boots
  reached-model on first attempt.
- All 8 spot logs: `Unpacking initramfs...` + both
  `regulatory.db` failure prints, zero
  `FERRINUX-PANIC-MODEL` sentinels.
- Host tests: `cargo test -p kernel-firmware` 4/4
  (fixture-shaped archive miss, candidate precedence,
  dotdot refusal, malformed archive); workspace 1091/0.
- fmt clean, clippy clean (kernel-firmware).

## Honest absences

The unpacked file table is not yet a ramfs VFS (no
`kernel_read_file_from_path_initns` inode walk, no
`populate_rootfs` rootfs population beyond the table);
compression decompression, platform/sysfs fallback
providers, and async `request_firmware_nowait` are not
modeled. The search miss itself is computed from the
real archive bytes.
