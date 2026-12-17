# M-B.5c evidence — reservation model + memory accounting (2026-12-17)

Evidence classes: **impl** + **build** + **test** + **diff-pass** (boot
content legs, four memory configurations) + **diff-pass** (regression gate).

Milestone scope: the x86 early-boot reservation model and the
`RAMDISK:` / `Memory:` line emission (opt-in via the `ferrinux.meminfo`
cmdline flag), per design note `docs/design/x86-memory-slice.md` §3.3/§3.4/
§3.5/§4. Image: `rust/dist/ferrinux-mb1-x86_64.bin` sha256
`7837d37b9ccefef6c70f772ab8ab7f956c8d9ac712c4916cf7c3ba9278f4973b`
(record `build-record-mb5c.json`, copied here).

## What landed

- **`rust/memblock/`** (new crate, no_std, `#![forbid(unsafe_code)]`):
  `RegionList` (sorted insert + union-merge — observationally equivalent to
  the baseline's gap-insertion + contiguous-merge; union form is unique) +
  `ingest_e820_table` bridge (mirror of `e820__memblock_setup`,
  e820.c:1332-1347: RAM → memory, non-RAM → reserved, PFN_DOWN/PFN_UP
  page math). 18 host tests incl. the exact golden physpages derivation
  (524157 pages, -m 2048) and randomized membership-equivalence against a
  naive list model. Fixed caller-sized arrays, NO resize — resize/NUMA/
  movable-node/flags/`memblock_alloc` recorded out-of-slice (design §3.5).
- **`rust/e820/src/trim.rs`** + `tests/trim_tests.rs`: `range_update`
  (mirror of `__e820__range_update`, e820.c:476-541), `range_remove`
  (`e820__range_remove`, e820.c:555-608), `trim_bios_range` (setup.c:753-
  775; page-0 RAM→RESERVED + BIOS-range removal + re-sanitize). Append-
  during-iteration faithfully mirrors the C loop's re-evaluated bound
  (appended portions provably skipped on re-visit). 8 host tests incl. the
  golden page-0 scenario (low RAM [0,0x9fc00) → [0x1000,0x9fc00) + page 0
  RESERVED → 524157 pages downstream).
- **Payload integration** (`rust/kernel-x86-64/`): 8 `ferrinux_*` geometry
  symbols in link.ld (address assignments only; ABI anchors
  `.entry32@0x100000`/`.entry64@0x100200` untouched); zeropage initrd
  constants; `get_ramdisk_image`/`get_ramdisk_size` mirrors (setup.c:296-
  317, hdr|ext OR-combine); `mb5c_memory_accounting` gated block:
  early reservations (64K low setup.c:819; kernel image setup.c:805 via
  geometry symbols; initrd setup.c:349-361) → `trim_bios_range`
  (setup.c:1031, BEFORE ingestion, AFTER the e820 print — printed lines
  stay pre-trim as the baseline prints) → ingestion (setup.c:1089) →
  `RAMDISK:` line (setup.c:373-374) → `Memory:` line (mm_init.c:2550-2598,
  pre-buddy model §3.5).
- **`tools/tests/check_meminfo.py`** (new): RAMDISK/Memory: content-parity
  checker (the early-protocol comparator covers only the block before
  these lines). Hard checks [1]-[4]; reported-not-required [5].

## Verification legs

1. **Host tests 38/38** (`test-output.log`): e820 7+8, memblock 18,
   bootparam 5 (regression — the M-B.5a DIFF-PASS corpus undisturbed).
   Both C oracles re-run at close-out (after the lib.rs module
   addition): `tools/oracle/e820/run.sh` **DIFF-PASS: 842 dump lines
   identical**; `tools/oracle/bootparam/run.sh` **DIFF-PASS: 12 dump
   lines identical**.
2. **ELF geometry** (`elf-geometry.txt`): every `Memory:` section figure
   verified genuine against the release ELF — 16K kernel code
   (0x4050=16464 B), 0K rwdata (.data = 64 B < 1024), 0K rodata (.rodata
   = 960 B < 1024), 0K init (no .init section), 34K bss (35104 B);
   reserved 140K = 35 pages (15 64K-low∩trimmed-memory + 19 image +
   1 initrd) self-consistent; image reservation extent
   [0x100000, 0x113920) covers .got/.pgtable(NOBITS)/.bss.
3. **Regression gate (no flag)**: boot under the golden's EXACT conditions
   (q35/qemu64/2048M/4smp, append `console=ttyS0 panic=-1`) → RAN-TO-END
   + strict **DIFF-PASS** (`boot-compare-report.txt`: conditions, cmdline
   echo, 9/9 entries, 5/5 gaps, all 14 e820 protocol lines byte-exact).
   Gate check: zero RAMDISK/Memory: lines in the capture — the gated block
   is a true no-op without the flag. Capture:
   `tests/golden/ferrinux-mb5c-reg.log{,.meta}`.
4. **Flagged boots ×4 configurations** (design §5.3 matrix complete):
   `-m 256/512/2048/4096`, append `console=ttyS0 panic=-1 ferrinux.meminfo`
   → all RAN-TO-END; `check_meminfo.py` **DIFF-PASS ×4**
   (`meminfo-compare-m256/m512/m2048/m4096.txt`). Captures:
   `tests/golden/ferrinux-mb5c-flag{,-m256,-m512,-m4096}.log{,.meta}`;
   fresh baseline-side golden `tests/golden/reference-m256-boot.log{,.meta}`
   (the 512/2048/4096 goldens pre-date this unit from M-B.5a).

| config | RAMDISK (identical both sides) | Memory: total (identical) | e820-derived pages (both sides) | golden av+res delta |
|--------|-------------------------------|--------------------------|--------------------------------|--------------------|
| -m 256  | `[mem 0x0ffcf000-0x0ffcffff]` | 261620K                  | 65405 ✓✓                       | 3284K              |
| -m 512  | `[mem 0x1ffcf000-0x1ffcffff]` | 523764K                  | 130941 ✓✓                      | 3924K              |
| -m 2048 | `[mem 0x7ffcf000-0x7ffcffff]` | 2096628K                 | 524157 ✓✓                      | 4324K              |
| -m 4096 | `[mem 0x7ffcf000-0x7ffcffff]` | 4193780K                 | 1048445 ✓✓                     | 4452K              |

Check [4] ties each side's total to the physpages derived from THAT log's
own printed (pre-trim) BIOS-e820 map via the verified formula
Σ(PFN_DOWN(end+1) − PFN_UP(start)) over System RAM − page0 trim — on both
golden and replacement sides, all four configurations.

## Recorded divergences / caveats (design §3.4/§3.5 — reaffirmed)

- **Pre-buddy model**: `available = total − reserved` (modeled upper
  bound); golden's available+reserved ≠ total by the deltas above (buddy/
  allocative overhead not modeled). The section figures are therefore
  REPORTED, not hard-checked; the hard checks are format + total +
  replacement-side invariant available+reserved==total (holds ×4).
- **Section figures are image-specific** (payload vs baseline vmlinux):
  golden 20938K code/2988K rwdata/... vs ours 16K/0K/... — differ by
  design (§3.4 caveat).
- **reserved undercounts** vs golden: no buddy overhead; brk/setup_data/
  bios/snb reservations NOT modeled (recorded).
- **initrd easy-case only**: no `relocate_initrd` branch (pfn_range_is_mapped
  model recorded, §3.5); `phys_initrd_*` fallback never set in this slice.
- **cmdline flag detection** = substring scan (baseline parses word-by-word;
  recorded simplification, distinctive flag).
- **Timestamps**: every payload record is ts `0.000000` (no timekeeping in
  the slice); golden RAMDISK ts 0.0182-0.0190 / Memory ts 0.599-0.678 —
  content parity is the check, timestamp divergence documented.
- **Trim primitives have no C-oracle leg yet**: `range_update`/`range_remove`/
  `trim_bios_range` are verified by unit tests + the boot-derived golden
  checks above (page-0 scenario + 4-config physpages formula). Extending
  `tools/oracle/e820/` with the real frozen trim fragments is recorded
  future work (the M-B.5a oracle covers append/sanitize only).
- **Emission position**: the baseline prints RAMDISK/Memory: mid-boot
  (after RAMDISK extraction, after mem_init); ours emits both at the end of
  the slice's protocol block. Order between the two lines matches; position
  within the full baseline boot differs (slice has no later subsystems).

## Tool-side incidents (transparency, not kernel defects)

- `check_meminfo.py` first draft compared the re-emitted format template
  against the raw line INCLUDING the trailing CR (protocol lines are
  CRLF-terminated) → false [2] FAIL ×3; fixed by rstrip CR in `find_line`
  (the [1] RAMDISK check had passed only because both sides carried the
  CR). Tool bug, fixed before any verdict was recorded.
- Binary-name spelling: the release ELF is `ferrinux-x86-64` (hyphens);
  typed `ferrinux-x86_64` lookups failed (the M-B.4 recorded hazard class —
  typed spelling vs on-disk spelling). Resolved by byte-level `ls`+`od`;
  no functional impact (builds/xtask always used real paths).

## Not claimed (unverified)

Buddy allocator figures; NUMA multi-node (single node only); initrd
relocate branch; non-QEMU loaders; memory configurations beyond the four
above; the C-oracle leg for trim primitives (future work, above).
