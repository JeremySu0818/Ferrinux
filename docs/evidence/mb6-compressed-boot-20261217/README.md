# M-B.6c: compressed-boot image formal verification — 2026-12-17

Evidence classes: **diff-pass** (5 QEMU boots × comparator legs) +
**build** (recorded image + round-trip). The image under test is the
DEFAULT compressed layout (stub at 0x100000 + piggy payload), built by
`cargo run -p xtask -- build --record build-record-mb6c.json
--milestone M-B.6c`:

- image: `rust/dist/ferrinux-mb1-x86_64.bin`, sha256
  `e10d0a538ff0493feb2afa1e703399f5be4ee356e9c6791f52390fa296866ac0`
  (16,128 B = setup_padded 4,096 + stub image 12,032 — the stub carries
  the 5,740 B gz blob at internal offset 0x230; the decompressed
  payload 17,504 B exists only as the gzip input, never in the image)
- header fields: protocol 0x020f, setup_sects 7 (total 8), payload
  offset 0x1000, payload length 12,032, syssize 752 paras, init_size
  184,320, pref_address 0x1000000, relocatable_kernel 0
  (full list: `build-record-mb6c.json`; FIRST-GENERATOR-FIXED record —
  see "Defects found during this unit" below)
- **image-level round-trip** (build gate, `xtask-build.log`): blob
  extracted from the ASSEMBLED image at the header-declared offset
  (image+0x1230, 5,740 B gz) → gunzip → 17,504 B **byte-exact** vs
  `payload.bin`. Runs on every build; this is the chain-level proof
  that what QEMU loads is what the pipeline produced.
- build log: `xtask-build.log` (full xtask stdout: setup assemble/link,
  stub build + ABI asserts, piggy gen, compression, header patches,
  round-trip, record write).

## Verification runs

All five boots: q35/qemu64 TCG (QEMU 11.1.4), 4 smp, golden initramfs,
30 s timeout, marker `FERRINUX-MB5A: done`, isa-debug-exit 0x501 →
**VERDICT: RAN-TO-END on all five** (`run_kernel.sh` exit 99). Raw
captures + per-run meta (QEMU version, machine, cpu, mem, smp,
initramfs, append, kernel path+sha) copied to `tests/golden/`:
`ferrinux-mb6c-{comp-2048,flag-2048,flag-m256,flag-m512,flag-m4096}.log{,.meta}`.

| # | run | config | comparator | verdict |
|---|-----|--------|------------|---------|
| 1 | `ferrinux-mb6c-comp-2048` | 2048M, golden conditions (`console=ttyS0 panic=-1`) | `compare_boot.py` strict protocol (`boot-compare-report.txt`) | **DIFF-PASS** |
| 2 | `ferrinux-mb6c-flag-2048` | 2048M + `ferrinux.meminfo` | `check_meminfo.py` (`meminfo-compare-m2048.txt`) | **DIFF-PASS** |
| 3 | `ferrinux-mb6c-flag-m256` | 256M + `ferrinux.meminfo` | `check_meminfo.py` (`meminfo-compare-m256.txt`) | **DIFF-PASS** |
| 4 | `ferrinux-mb6c-flag-m512` | 512M + `ferrinux.meminfo` | `check_meminfo.py` (`meminfo-compare-m512.txt`) | **DIFF-PASS** |
| 5 | `ferrinux-mb6c-flag-m4096` | 4096M + `ferrinux.meminfo` | `check_meminfo.py` (`meminfo-compare-m4096.txt`) | **DIFF-PASS** |

### Run 1 — strict protocol compare (the compressed layout must not
change the observable boot protocol)

- [1] conditions equivalence: **PASS** all 7 meta fields (qemu/machine/
  cpu/mem/smp/initramfs/append identical to golden).
- [3]/[4] e820: 9 entries both sides; all (start, end, type) match.
- [5] gap sequences: 5 gap ranges identical.
- [6] line protocol: banner version identity 7.3.9 exact (per-build
  metadata pattern-checked/normalized by policy); Command line, RAM-map
  header, and all 14 BIOS-e820 protocol lines **byte-exact**; record
  order identical. CRLF + `[    0.000000] ` prefixes verified.

### Runs 2–5 — content parity under `ferrinux.meminfo` (gated emission)

Each report: [1] RAMDISK content identical; [2] `Memory:` format
structure identical; [3] total identical; [4] total == e820-derived
physpages on BOTH sides (page-0 trim applied); [5] NOTE-only invariants
(recorded divergences, not hard-checked — pre-buddy model):

| config | total | pages (== e820-derived both sides) | RAMDISK range | golden av+res delta |
|--------|-------|-------------------------------------|---------------|---------------------|
| 256M   | 261620K   | 65405   | 0x0ffcf000 | 3284K |
| 512M   | 523764K   | 130941  | 0x1ffcf000 | 3924K |
| 2048M  | 2096628K  | 524157  | 0x7ffcf000 | 4324K |
| 4096M  | 4193780K  | 1048445 | 0x7ffcf000 | 4452K |

The replacement-side invariant available+reserved==total HOLDS on all
four (reserved 140K = the image span, which moved with PAYLOAD_BASE —
count unchanged, M-B.5c result preserved through the compressed layout).

## What this proves / does not prove

- Proves: the compressed image (stub + piggy + relinked payload) boots
  under the golden QEMU conditions and produces a boot-protocol-
  byte-identical capture to the reference; the stub is silent (zero
  extra lines in run 1's capture — D5 assumption confirmed); the
  decompression chain is image-level round-trip exact; the gated
  meminfo content parity survives the layout change at all four matrix
  configs; the UNCOMPRESSED regression layout still boots and stays
  protocol-identical + content-parity (addendum below).
- Does NOT prove: universal behavioral equivalence (finite tests);
  boot under non-QEMU loaders (no real BIOS/UEFI here — D1 scope);
  byte-identical images across builds (banner timestamp — normalized
  by comparison policy).

## Addendum — formal uncompressed regression capture (same day)

The M-B.6b uncompressed smoke was strict-DIFF-PASS only; this addendum
lands the formal capture (recorded optional future work at M-B.6c
close-out). Build: `cargo run -p xtask -- build --layout uncompressed
--record build-record-mb6c-uncompressed.json --milestone
M-B.6c-uncompressed-regression` — image sha256
`cf46cca31845d8e4c3572537fba9badde33e739da4adb9fd43605f2a47f02c8d`
(payload.bin direct at offset 0x1000; no stub/piggy; round-trip gate
is compressed-layout-only by design). Two boots, both RAN-TO-END:

| run | config | comparator | verdict |
|-----|--------|------------|---------|
| `ferrinux-mb6c-uncomp-reg` | 2048M, golden conditions | `compare_boot.py` strict (`uncomp-reg-compare-report.txt`) | **DIFF-PASS** (conditions 7/7 — correct `<tag>.log.meta` naming this time; e820 9/9 + gaps 5/5; all 14 protocol lines byte-exact) |
| `ferrinux-mb6c-uncomp-flag-2048` | 2048M + `ferrinux.meminfo` | `check_meminfo.py` (`uncomp-flag-meminfo-m2048.txt`) | **DIFF-PASS** (RAMDISK identical; format identical; total 2096628K == 524157 pages both sides) |

Goldens: `tests/golden/ferrinux-mb6c-uncomp-reg.log{,.meta}` +
`-uncomp-flag-2048.log{,.meta}`; record copy:
`build-record-mb6c-uncompressed.json` (this dir). Conclusion: the
M-B.6 pipeline changes (relink, header patches, layout machinery) did
not perturb the uncompressed regression layout — the layout flag
selects genuinely independent image shapes, both verified.

## Defects found during this unit (transparency)

1. **Record-JSON defect (pre-existing, found at M-B.6b)**: the
   `header_fields` record field emitted bare strings inside `{}` with
   trailing commas — ALL build records before mb6b are invalid JSON
   (frozen historical artifacts left untouched). Generator fixed
   (proper array + join); mb6b/mb6c records validate.
2. **Close-out meta-naming bug (this unit)**: qemu-logs names per-run
   meta `<tag>.log.meta`, but the golden-copy/compare chain used
   `${C%.log}.meta` → the first formal compare run recorded check [1]
   as SKIPPED (meta not supplied) and the golden copy chain aborted.
   Both re-run with the correct `"${C}.meta"` naming: `boot-compare-
   report.txt` here is the corrected complete run (check [1] PASS),
   all 5 golden pairs copied. The earlier (incomplete) run's verdicts
   were content-identical; only check [1] was missing.