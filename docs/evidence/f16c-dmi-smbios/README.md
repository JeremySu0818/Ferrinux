# F.16c — DMI/SMBIOS trio (golden L28-30 / L27-29)

Design: `docs/design/f16c-dmi-smbios.md` (pinned producers with
corrected line numbers, walker semantics, sentinel family).
Maps unit: `f16c-dmi-smbios`.

## Artifacts

- `build-record-f16c.json` — recorded build: image `7b94e4f1…`
  (the matrix `f16c1` image; `image-sha.txt`).
- `spot4096.log` / `spot2048.log` — spot boots (meminfo regime):
  ZERO sentinels; the trio `DMI: SMBIOS 2.8 present.` /
  `DMI: QEMU Standard PC (Q35 + ICH9, 2009), BIOS Arch Linux
  1.17.0-2-2 04/01/2014` / `DMI: Memory slots populated: 1/1`
  byte-exact vs the goldens at the SAME record positions
  (`windows/` raw-byte anchor files), exactly-ONCE both sides;
  full boot to orderly shutdown. Everything decoded LIVE from the
  SMBIOS entry point + structure tables (version BCD, ids fields
  from type-0/1 strings — the absent `"/"` board segment is the
  fixture's own shape; `1/1` from the type-17 census).
- `reg4096.log` + `chk-f16c-compare.out` — compare_boot VERDICT
  DIFF-PASS.
- `chk-f16c-check_*.out` / `chk-f16c2048-check_*.out` — four
  window checkers × both geometries, 8/8 rc=0.
- `clippy-f16c.txt` — canonical payload clippy: exactly the 8
  baseline warnings.
- `configs.txt` — BOTH reference builds: `CONFIG_DMI=y`,
  `CONFIG_DMIID=y`, `CONFIG_DMI_SCAN_MACHINE_NON_EFI_FALLBACK=y`,
  `# CONFIG_DMI_SYSFS is not set`.

## Bring-up correction (pr_fmt)

- `dbg-trio-missing-prfmt.log` (f16c-spot4096-20261220T034227Z):
  the first cut decoded EVERYTHING correctly (all three values
  right, right positions) but omitted the compile-time
  `pr_fmt "DMI: "` prefix that C bakes into every dmi_scan.c
  message — including the FW_BUG arms. Fixed pre-landing (all
  seven emit sites), trio re-verified byte-exact; the landed
  boots above are from the fixed image.

## Matrix `f16c1` (image `7b94e4f1…`)

MATRIX f16c1 **pass=20 fail=0 (of 20)** — all 8 boots
reached-model (flag2048 attempts=3, flag4096 attempts=5; every
retry a sanctioned `tsc era pit-fail` flake), and all 20
comparisons in `f16c1/` are DIFF-PASS (16 window-checker cmps +
4 compare_boot legs across the four geometries).
