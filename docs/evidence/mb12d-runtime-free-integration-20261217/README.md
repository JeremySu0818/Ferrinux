# M-B.12d — the runtime-free-path payload integration + boot matrix

Design `docs/design/x86-memory-slice.md` §3.11.3 (M-B.12d). The
flag-boot allocator exercise (the M-B.12b/c runtime free entry over
the seeded model at the REAL geometries) + the boot matrix ×8.

## What landed

- `mb12_allocator_exercise` (rust/kernel-x86-64/src/main.rs): the
  deterministic Q/W sequence over the seeded allocation model
  (the M-B.11d-d D21 handoff product — mb11_buddy_free_path):
  - Q1/Q2 o0 (gfp 8 / flags 0 — the corpus-verified decode: mt 0
    UNMOVABLE / highest_zoneidx 2; the mt-0 request over the
    MOVABLE-seeded lists exercises the fallback family — the
    corpus-proven shape) → W o0 ×2 (the pcp path — commit + drain-1)
    → Q3 o2 → W o2 (the high-order pcp — the B6 resolution-3 bound)
    → Q4 o4 → W o4 (the DIRECT path — order > 3 bypasses the pcp —
    the B4 shape).
  - Every step: the conservation invariant (the D22: Σ listed +
    Σ allocated == pre_total after EVERY Q/W — the corpus-side
    backstop transplanted to the real geometries).
  - Every W: the pcp structure check (the M-B.12c drain-1 bound:
    count == 0 AND the list lens sum == 0 — the pass-through
    structural check).
  - The loop closure: Σ listed == pre_total ∧ allocated == 0 (the
    net-zero D21 runtime-owner shape).
- The runtime sentinels (fail-loud, D16 — distinctive marker + HALT):
  `panic_model_buddy_alloc_runtime_fail` (the AllocError family),
  `..._runtime_exhausted` (a Q's Ok(None) — the real geometries carry
  thousands of free pages), `..._runtime_conservation` (the D22
  invariant), `..._runtime_pcp` (the drain-1 bound). The
  `alloc_error_text` helper extraction (the alloc-seed sink sentinel
  reuses it — behavior-identical).
- SILENT on success (D17 — no direct golden print until the consumer
  units).

## The boot matrix ×8 (this directory)

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1 | `ferrinux-mb12d-reg-{256,512,2048,4096}-*.log{,.meta}` | the reg captures (no flag) | **RAN-TO-END ×4** |
| 2 | `reg-compare-{256,512,2048,4096}.txt` | vs `reference-m256/m512/defconfig(2048)/m4096-boot.log` — `compare_boot.py` strict protocol | **DIFF-PASS ×4** |
| 3 | `ferrinux-mb12d-flag-{256,512,2048,4096}-*.log{,.meta}` | the flag captures (ferrinux.meminfo — the exercise path) | **RAN-TO-END ×4** |
| 4 | `meminfo-{256,512,2048,4096}.txt` | `check_meminfo.py` per config | **DIFF-PASS ×4** (hard checks [1]-[4]; the [5] figures below) |
| 5 | `zonemap-{256,512,2048,4096}.txt` | `check_zonemap.py` per config | **DIFF-PASS ×4** (the zonelist window unchanged — the exercise is silent, D17) |
| 6 | (in-capture) | **0 `FERRINUX-PANIC-MODEL` markers in all 8 captures** — the exercise (conservation + pcp structure) passed ALL FOUR real geometries; the sentinel-halt discipline (a violation → the hlt loop → timeout verdict) — all 8 RAN-TO-END | **PASS** |

The exercise ran in the flag captures (the linear flow: mb11 seed →
mb12 exercise → the "Memory:" print, which appeared in all captures —
the flow reached past mb12; 0 markers = its checks passed). The reg
captures do NOT reach it (the flag gate — `mb5c_memory_accounting`
returns early without `ferrinux.meminfo`).

## The Memory: figures (the [5] reported-not-required class — §3.4)

```
m256:  259952K/261620K  available (71K code, 1421K rwdata, 2K rodata, 0K init, 83K bss, 1668K reserved, 0K cma)
m512:  522096K/523764K  available (...)
m2048: 2094960K/2096628K available (...)
m4096: 4192112K/4193780K available (...)
```

- The TOTAL figures = the goldens (261620/523764/2096628/4193780 —
  the e820-derived invariant, check [3]).
- The replacement-side invariant available + reserved == total HOLDS
  on all four (259952+1668=261620; 522096+1668=523764;
  2094960+1668=2096628; 4192112+1668=4193780).

## THE FOOTPRINT FINDING — the model moved .bss → .data (M-B.12b cause)

**The observation**: vs M-B.11d-d (bss 1505K / rwdata 0K), the M-B.12d
figure is **bss 83K / rwdata 1421K** — the ~1.4 MiB allocation model
(`MB11_ALLOC_MODEL`) moved from `.bss` (NOLOAD, zero-fold) to `.data`
(PROGBITS, loaded). The `nm` symbol confirms: `MB11_ALLOC_MODEL` is
`d` (.data) while `MB11_BUDDY_MODEL` (the free model) remains `b`
(.bss).

**The root cause** (NOT an M-B.12d regression — M-B.12b's): M-B.12b
added the `pcp: PcpState` field to `BuddyAllocModel`. `PcpState::new()`
sets `batch: BOOT_PAGESET_BATCH` (= 1 — NON-ZERO). A `static` whose
const initializer contains ANY non-zero byte is placed in `.data`
(PROGBITS — the initial data is loaded), NOT `.bss` (NOBITS —
zero-filled). The single non-zero `batch=1` byte pushes the ENTIRE
~1.4 MiB model into `.data`. Pre-M-B.12b the model had no pcp field →
the const initializer was all-zero → `.bss` (the M-B.11d-d recorded
"const-zero fold"). M-B.12b/c never booted with the "Memory:" line
(M-B.12b's smoke was reg-only; M-B.12c is library/oracle-only), so
the shift surfaced only at M-B.12d (the first flag boot).

**The correctness impact: NONE** (the `.data` placement is actually
MORE robust for the pcp init): the `.data` section is LOADED from
payload.bin with its initial values — `pcp.batch=1` is correctly
present at runtime (the exercise's drain-1 bound depends on it; it
passed). The `.bss` placement would have relied on the bootloader /
QEMU zeroing (the payload has NO general `.bss` zeroing loop — entry32
clears only `early_pgtable`; the `.bss` statics rely on QEMU's
zeroed-RAM — the "latent-benign by layout luck" note in main.rs). The
`.data` placement loads `batch=1` explicitly — no zeroing reliance for
the pcp.

**The footprint impact** (benign, recorded):
- `payload.bin`: ~110K → 1531952 (1.5 MB) — the `.data` section
  (1456K, ~99.9% zeros — the model's lists/counters are zero; only
  `pcp.batch=1` + a few small fields are non-zero) is now PROGBITS
  (dumped by objcopy).
- The on-disk image stays SMALL: `gz_size` 25573 (25 KB — the zeros
  compress to near-nothing), `image` 35968 (35 KB). The boot
  decompresses 35 KB → 1.5 MB (RAN-TO-END ×8 proves it).
- `reserved` 1652K → 1668K (+16K — the code growth 56K→71K +
  alignment; the model is covered by the image reservation either way
  — `ferrinux_image_end` follows `.bss`, link.ld).
- `code` 56K → 71K (+15K — the exercise functions + the 4 sentinels).

**The compaction option** (a FOLLOW-UP candidate — NOT this unit):
restore the `.bss` discipline via a library `new_zero()` (all-zero
const — `.bss`) + a runtime `init_boot_pageset()` (the payload's mb11
prep calls it before the mb12 exercise reads the pcp) — OR add
explicit `.bss` zeroing to the entry code (the baseline C kernel's
head_64.S precedent) so `.bss` is protocol-reliably zeroed (not
QEMU-dependent) and the model can move to `.bss`. BOTH trade the
current robustness (the `.data` loads `batch=1` explicitly) for the
footprint (payload 1.5 MB → ~110K); the `.bss`-zeroing variant needs
the entry-code change (ABI-sensitive, landed). The trade-off is a
separate engineering decision — recorded, not actioned here (M-B.12d
scope = the integration + the matrix, both complete and passing).

## Reproduce

```sh
cd rust && cargo test -p buddy          # 114 pins
cd ..
bash tools/oracle/buddy-alloc/run.sh    # the alloc differential (260 lines)
bash tools/oracle/buddy-free/run.sh     # the free differential (558 lines)
cd rust && cargo run -p xtask -- build  # the verification image
cd ..
# reg ×4 (the strict protocol gate — the exercise is flag-gated):
tools/qemu/run_kernel.sh --kernel rust/dist/ferrinux-mb1-x86_64.bin \
  --tag ferrinux-mb12d-reg-2048 --memory 2048 --timeout 300 \
  --append "console=ttyS0 panic=-1" --marker "FERRINUX-MB5A: done"
# flag ×4 (the exercise path): add ferrinux.meminfo to --append
# per-config: --memory {256,512,4096}
python3 tools/tests/compare_boot.py --golden tests/golden/reference-<cfg>-boot.log \
  --replacement <reg-capture>.log --golden-meta ... --replacement-meta ...
python3 tools/tests/check_meminfo.py --golden tests/golden/reference-<cfg>-boot.log \
  --replacement <flag-capture>.log
python3 tools/tests/check_zonemap.py  --golden tests/golden/reference-<cfg>-boot.log \
  --replacement <flag-capture>.log
```

TEST-ONLY tooling note: the oracle tools never enter the kernel build
(AGENTS.md implementation constraints); the boot matrix uses the
verification image (the xtask pipeline — the same as M-B.11b/c/d).