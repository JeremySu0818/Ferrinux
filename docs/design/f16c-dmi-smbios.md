# F.16c — DMI/SMBIOS scan era (golden trio)

Golden lines (identical in all four goldens): m4096 **L28-30**
(m256/m512 L27-29, defconfig L27-29):

1. `DMI: SMBIOS 2.8 present.`
2. `DMI: QEMU Standard PC (Q35 + ICH9, 2009), BIOS Arch Linux
   1.17.0-2-2 04/01/2014`
3. `DMI: Memory slots populated: 1/1`

Position: between `APIC: Static calls initialized` (F.16a) and the
`tsc:` pair (F.6b era 1) — the `dmi_setup` slot at setup.c:1011.

## Pinned producers (drivers/firmware/dmi_scan.c, line-verified;
the cluster-doc sketch's line numbers predated the tree layout —
corrected: dmi_present :585, dmi_smbios3_present :653,
dmi_scan_machine :677, dmi_setup :831; enum dmi_field lives in
include/linux/device-id/dmi.h:9-34, NOT mod_devicetable.h)

- `dmi_setup` (:831-843): scan ⇒ !available return ⇒ memdev_walk
  ⇒ `Memory slots populated: %d/%d` ⇒ dump_stack_set_arch_desc
  (state-consumer debt, ids string retained in F16cState).
- Scan (:677-766, `# CONFIG_DMI`/
  `CONFIG_DMI_SCAN_MACHINE_NON_EFI_FALLBACK=y` both reference
  builds, configs.txt): efi_enabled(EFI_CONFIG_TABLES) is FALSE in
  the payload model (legacy boot-protocol fixture — the EFI entry
  legs are recorded debt); the fallback scans [0xF0000, 0xFFFFF]
  16-stride with a ROLLING 32-BYTE WINDOW: `memcpy_fromio` of the
  current 16 at q into buf[16..32], anchors tested at buf[0] (the
  PREVIOUS offset), slide after each check; `_SM3_` path first,
  then legacy with the first half zeroed. The cluster-doc's
  "check _SM3_ then _SM_ at each address" sketch glossed the
  window mechanics — translated literally.
- `dmi_present` (:585-643): `_SM_` + buf[5] ∈ [30,32] + checksum;
  BE16 buf+6 version with the 0x021F/0x0221→2.03, 0x0233→2.06
  fixups (pr_debug silent); EP bytes saved (dmi_init sysfs debt);
  buf+=16 `_DMI_` + checksum(15); dmi_ver (smbios else BCD d[14],
  `<<=8`); dmi_num LE16 d+12; dmi_len LE16 d+6; dmi_base LE32
  d+8; walk; SMBIOS/Legacy arms (BOTH implemented — no sentinel);
  format_ids + `%s`.
- `dmi_walk_early`/`dmi_decode_table` (:153-169/:92-149): the
  literal walker — count-stop (dmi_num≠0: the fixture's 32-bit
  EP) vs type-127-stop (num==0 only — OEM structures behind the
  marker), length<4 FW_BUG break, the string-set skip bounded by
  `dmi_len - 1`, decode gated by the same bound, and the
  dmi_len TRIM as a REAL state transition (walks #2/#3 run on
  walk #1's trimmed length).
- `dmi_decode` (:488-536): types 0/1/2/3 fully (save_ident with
  the `dm->length <= string` gate; empty strings store the shared
  dmi_empty_string — so an EMPTY board name WOULD print `"/"` in
  the ids line; the golden has none ⇒ the fixture's type-2 is
  absent/short — decoded LIVE, our ids line has no `"/"`, never
  assumed); save_release (21/23), save_uuid (mixed-endian %pUl at
  dmi_ver ≥ 0x020600, group hyphens after bytes 3/5/7/9, 37-byte
  alloc = 32 hex + 4 hyphens + NUL verified against the C alloc
  size), save_type (&0x7F). The dmi_devices legs (9/10/11/38/41):
  NO boot-stream effect — honest ABSENT, tracked debt.
- memdev (:430-486 + dmi_setup): walk #2 counts type-17 (any
  length) ⇒ exact-count arena array ⇒ walk #3 saves (len ≥ 0x13,
  handle@2, device/bank string indices @0x10/@0x11, type @0x12,
  size LE16@0xC with the 0/0xFFFF/0x8000-KB/0x7fff-ext@0x1C
  decode arms); populated ⇒ bytes≠0. The `static int nr`
  overflow ⇒ faithful `[Firmware Bug]: Too many DIMM entries`
  (KERN_WARNING via record_warn; C keeps going).
- `print_filtered`/`dmi_format_ids` (:538-583): isprint passes,
  non-printables render `\x%02x` (the cluster-doc sketch said
  "non-printable → space" — WRONG, corrected from source
  pre-coding); scnprintf bounded; `SYS " " PROD [ "/" BOARD ]
  ", BIOS " VER " " DATE` from the LIVE dmi_ident slots.
- `pr_fmt "DMI: "` prefixes EVERY message in the file (it is
  compile-time format text) — including the FW_BUG lines
  (`DMI: [Firmware Bug]: …`). Caught at first spot boot: the
  first cut decoded and rendered everything correctly but without
  the prefixes (bring-up log `dbg-trio-missing-prfmt.log`,
  f16c-spot4096-20261220T034227Z); fixed pre-landing, trio
  re-verified byte-exact.
- `dmi_alloc` = `extend_brk` (asm/dmi.h:9-12,
  arch/x86/kernel/setup.c:258-275: align bump, zeroing, BUG_ON
  overflow). Payload arena = F16cState.brk (repr(C), brk at
  offset 0 ⇒ 8-aligned base for the raw memdev-array writes; C
  relied on x86 unaligned tolerance with align-4 — Rust alignment
  necessity, no semantic change). Overflow ⇒ `brk-overflow`
  sentinel (the BUG_ON analogue).
- Fixture decode (LIVE, never literals): the legacy `_SM_` EP at
  0xF0000-window with SMBIOS 2.8 ⇒ `dmi_ver = 0x020800`;
  dmi_num/dmi_len/dmi_base from the `_DMI_` anchor (table below
  0x100000, inside the identity map); 1 type-17 entry with
  size⇒populated (1/1); type-0/type-1 strings decode the ids
  line. Type-2: the golden's no-`"/"` shape confirmed live.
- `add_device_randomness` (per walk): honest ABSENT (entropy era
  later); `dmi_init` sysfs (subsys_initcall): later era;
  `dump_stack_set_arch_desc`: state retained.

## Sentinels & arms

- Implemented arms (no sentinel): SMBIOS-present, Legacy-DMI,
  SMBIOS3 (`_SM3_`, three-field print), corrupted-table (faithful
  FW_BUG line + break), too-many-DIMM (faithful line + skip),
  version fixups.
- Fail-loud family `f16 …`: `dmi-absent` (renders C's
  `DMI: not present or invalid.` first — all four goldens carry
  the trio ⇒ fixture-shape drift), `table-unmapped` (EP span
  beyond the identity-mapped first 4 GiB), `brk-overflow` (the
  extend_brk BUG_ON analogue), `f16c-endstate`
  (available ∧ dmi_len>0 ∧ dmi_num>0).

## Verification

- Image `7b94e4f1ab48433bdfa986ec98c449dcacf134b380da87906e552f1eb2fdb9a2`
  (record `dist/f16c`).
- Spot 4096/2048: ZERO sentinels; trio byte-exact vs goldens at
  the SAME record positions (raw CRLF-anchored comparison,
  exactly-ONCE both sides); full boot to orderly shutdown.
- reg4096 compare_boot VERDICT DIFF-PASS; 4 window checkers ×
  both geometries 8/8 rc=0.
- Workspace 1028/0; payload clippy exactly the 8 baseline sites;
  fmt clean.
- Matrix **f16c1**: **pass=20 fail=0**, 8/8 boots reached-model
  (flag2048 attempts=3, flag4096 attempts=5, sanctioned pit
  flakes), 20/20 comparators DIFF-PASS — artifacts in `f16c1/`.
