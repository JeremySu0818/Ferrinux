# F.16d-1 evidence — PM hibernation nosave regions + PCI gap

Design: `docs/design/f16d1-nosave-pci-gap.md`. Unit of the F.16d
split; setup.c:1257 `e820__register_nosave_regions(max_pfn)` +
setup.c:1261 `e820__setup_pci_gap()`.

## Pre-implementation derivation

- `derive-nosave-gap.py` — INDEPENDENT host model of the whole
  chain (golden BIOS-e820 → trim_bios_range → nosave loop →
  search_gap) run 2026-12-20 against all four goldens: **ALL
  MATCH** (nosave lines 2/2/2/3 + the PER-GEOMETRY gap line
  m256 `0x10000000-0xafffffff` / m512 `0x20000000-0xafffffff` /
  m2048+m4096 `0xc0000000-0xfed1bfff`). The model caught two
  first-pass author errors (wrong BIOS_BEGIN/BIOS_END constants;
  assuming a geometry-constant gap line) — see the script
  docstring.

## Verification

- fmt: `cargo fmt --check -p kernel-x86-64` CLEAN (historical gate
  scope; the printk crate carries PRE-EXISTING fmt damage from its
  original landing commits — the one-line `info->level` doc-comment
  defect fixed incidentally here; whole-crate reformat recorded as
  separate housekeeping debt).
- Payload clippy: exactly the 8 baseline warnings, sites
  103/2808/3534/3535 + 4335/4421/4528/4909 (the last four shifted
  +9 by the `record_err` helper) — new code adds ZERO warnings.
- Workspace host suite: 1028 passed / 0 failed.
- `spot4096/spot2048/spot512/spot256.log` (ferrinux.meminfo
  regime): the F.16d-1 stream BYTE-EXACT vs each geometry's golden
  (3 lines + gap at 4096; 2 lines + gap at 2048/512/256 with the
  per-geometry gap values `0xc0000000-0xfed1bfff` /
  `0xc0000000-0xfed1bfff` / `0x20000000-0xafffffff` /
  `0x10000000-0xafffffff`), positioned after `ACPI: HPET id` and
  before `clocksource: refined-jiffies`; ZERO sentinels/panics in
  all four (the first 256 attempt hit the sanctioned `tsc era
  pit-fail` flake class; retry 1 reached-model).
- `reg4096.log` + compare_boot: DIFF-PASS (e820 protocol block
  all 15 byte-exact, record order intact).
- 8 window-checker runs (`chk-f16d1{4096,2048}-*.out`): rc=0.
- Build record: `build-record-f16d1.json` (milestone F.16d-1,
  image sha in `image-sha.txt`: `258c626b727c93b0…`; dist record
  `dist/f16d1`).
- Matrix f16d1a: **pass=20 fail=0 (of 20)** — all 8 boots
  reached-model (flag256 attempts=3, flag512 attempts=2,
  sanctioned `tsc era pit-fail` retries), all 20 comparisons in
  `f16d1a/` DIFF-PASS (16 window-checker cmps + 4 compare_boot).
  Clippy evidence `clippy-f16d1.txt` (8 baseline warnings on the
  f16d1 state).
