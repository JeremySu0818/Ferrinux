# F.16e — SMP MP-table find + reserve

Golden line: reference-m4096 **L37** (`found SMP MP-table at
[mem 0x000f66c0-0x000f66cf]`) / reference-defconfig L35 — between the
SECOND last_pfn print and RAMDISK. Spec:
`docs/design/f16-e820-to-ramdisk-cluster.md` §F.16e (fully pinned
there pre-implementation).

## Pinned producers (7.3.9, d88db0afb)

- `mpparse_find_mptable` mpparse.c:599-636, called from setup_arch
  :1076: scan sequence (0x0,0x400) || (639·0x400,0x400) ||
  (0xF0000,0x10000) — first hit short-circuits; else EBDA
  (`get_bios_ebda` = u16@0x40E << 4) scan (addr,0x400), result
  ignored.
- `smp_scan_config` :556-597: 16-byte stride; MATCH = u32-LE load
  == SMP_MAGIC_IDENT (mpspec_def.h:15 `('_'<<24)|('P'<<16)|
  ('M'<<8)|'_'` = bytes `_MP_`) && `mpf->length == 1` && 16-byte
  checksum sum == 0 && `mpf->specification ∈ {1,4}`. On match:
  smp_found_config=1 (spec c), `mpf_base`/`mpf_found` (mpparse.c:
  410-411) + `pr_info("found SMP MP-table at [mem %#010lx-%#010lx]",
  base, base + 16 − 1)` + `memblock_reserve(base, 16)` + if
  `mpf->physptr`: `memblock_reserve(physptr, get_mpc_size)` where
  get_mpc_size = `mpc->length` u16 @4 (mpspec_def.h layout; NO
  cap, :412-421).
- `struct mpf_intel` (mpspec_def.h): sig[4]@0, physptr u32@4,
  length@8, specification@9, checksum@10 — NOTE the 7.3.9 layout
  (physptr at 4) differs from the historical kernel layout; the
  earlier spec sketch ("16 × fp length") was WRONG and is
  superseded — corrected from source before coding.
- No-match: C prints NOTHING on this config family (the legacy
  disable legs are config-gated) — the model scans faithfully; the
  `mp-absent` sentinel is a fixture-shape gate protecting the
  capture, not a C arm.

## Payload placement & semantics

- Section after F.16a's era (`f16e_find_mptable` +
  `f16e_smp_scan_config` + `F16E_STATE` + `SMP_MAGIC_IDENT`); call
  in `mb5c_memory_accounting` between the paging_init override
  (max_low_pfn) and the `e820__memblock_setup` ingestion — the C
  :1076 slot (early_alloc_pgt_buf :1078 = page-table-era debt,
  reserve_brk :1083 = recorded NO-OP; both print-invisible).
- The reservations land in the REAL reserved list
  (`MB5C_RESERVED`, same object as the mb8 legs + ingestion):
  the fixture anchor 0xf66c0 and the mpc at its physptr lie inside
  the mb8 `reserve_bios_regions` cover [bios_start, 0x100000) ⇒
  `add` (merge-to-minimal-cover) is idempotent — re-VERIFIED by
  check_meminfo rc=0 on both geometries, not assumed.
- `smp_found_config` recorded as a STATE fact for the later
  mpparse/topology era. F.15b booted byte-exact with this leg
  ABSENT ⇒ the landed windows carry no false dependency.

## Verification

- Image `5055b67de9bad796…` (record `dist/f16e`,
  `build-record-f16e.json`, `image-sha.txt`).
- Spot 4096/2048: ZERO sentinels; anchor line at our L32/L30,
  byte-exact vs golden L37/L35 text (`windows/` pair files),
  exactly-ONCE both sides; reg4096 `compare_boot` DIFF-PASS
  (`chk-f16e-compare.out`).
- Four window checkers × both geometries: 8/8 rc=0 (incl.
  check_meminfo idempotency re-verification).
- Workspace **1028/0**; payload clippy exactly the 8 baseline
  sites (`clippy-f16e.txt`); fmt clean.
- Matrix **f16e1 20/20** — 8/8 reached-model FIRST-TRY (no flakes
  at all); all 20 cmp files clean (`f16e1/`).
