# M-B.12e — the BSS initialization fix + the model compaction

Design `docs/design/x86-memory-slice.md` §3.11.4. Resolves the M-B.12d
footprint finding (the ~1.4 MiB allocation model moved `.bss`→`.data`
because M-B.12b's `PcpState::new()` bakes `batch=1` — a non-zero const
byte — breaking the zero-fold) and the latent `.bss`-init reliance on
the bootloader's / QEMU's zeroed RAM.

## The two fixes

### 1. The BSS initialization fix (explicit zeroing — no QEMU reliance)

The payload had NO general `.bss` zeroing loop (entry32 cleared only
`early_pgtable`); the `.bss` statics (`MB11_BUDDY_MODEL` et al.) relied
on the bootloader's / QEMU's zeroed RAM — the "latent-benign by layout
luck" note in main.rs. **The fix**: entry32 now clears `.bss` explicitly
(the baseline head_32.S:80-88 primitive — "Clear BSS first so that there
are no surprises"):

```asm
cs_reloaded:
    movl    $ferrinux_bss_start, %edi
    movl    $ferrinux_bss_end, %ecx
    subl    %edi, %ecx
    shrl    $2, %ecx          # dword count (bss_end is 16-aligned)
    xorl    %eax, %eax
    rep     stosl             # register operands (EDI/ECX/EAX) — NO stack
```

- **Placement safety**: at `cs_reloaded`, `esp = boot_stack_top` (the
  stack is EMPTY — the :118-120 pushes were popped by the :120 `lretl`),
  so zeroing the `boot_stack` region (inside `.bss`, the `.boot_bss`
  tail) is harmless; the later 64-bit jump's pushes write fresh data.
- **Addressing**: 32-bit flat (paging not yet enabled; ES = 0x18 flat
  base 0) covers `.bss` at PAYLOAD_BASE+ (< 4 GiB).
- **The disassembly** (`bss-zeroing-and-compaction.txt` §1): the
  `rep stos %eax,(%rdi)` at 0x1000036, operands `edi = ferrinux_bss_start`,
  `ecx = (ferrinux_bss_end - ferrinux_bss_start) >> 2` — the zeroing is
  compiled in, targeting the correct region.
- **The platform-independence**: `.bss` init is now protocol-guaranteed
  (the code explicitly zeroes), NOT QEMU-dependent. (The QEMU-zeroed-RAM
  reliance is RESOLVED.)

### 2. The model compaction (`.data` → `.bss`)

With `.bss` reliably zeroed, the `.bss` placement is viable for the
model — restoring the M-B.11d-d "const-zero fold" design + the compact
payload. **The fix**:
- Library (`rust/buddy/src/alloc.rs`, ADDITIVE — `new()` unchanged):
  - `PcpState::new_zero()` — the all-zero pcp (batch=0; reuses `new()`'s
    array init, zeroes the pageset fields).
  - `BuddyAllocModel::new_zero()` — the all-zero model (pcp =
    `PcpState::new_zero`); a `static` with this const initializer lands
    in `.bss` (NOLOAD, zeroed by the entry code), NOT `.data`.
  - `BuddyAllocModel::init_boot_pageset()` — the RUNTIME boot-pageset
    application (high_min=high_max=0, batch=1 — page_alloc.c:6080-6082,
    the per_cpu_pages_init :6332-6352 runtime-state precedent). MUST
    precede any pcp read (`nr_pcp_free`'s `high < batch` branch :2801-
    2802 needs batch=1 for the drain-1 bound).
- Payload (`rust/kernel-x86-64/src/main.rs`):
  - `MB11_ALLOC_MODEL` static → `new_zero()` (`.bss`).
  - `mb11_buddy_free_path` prep step 2b → `init_boot_pageset()` (before
    the mb12 exercise — the first pcp reader; the ordering guarantee).
- The oracle/mirror/host tests keep `new()` (the pageset baked in —
  unchanged; the library changes are additive).

**The pins (P15-P18, `rust/buddy/tests/buddy_alloc_tests.rs`)**:
- P15 `new_zero_pcp_all_zero`: the `.bss`-foldable property (batch=0 +
  the rest zero).
- P16 `init_boot_pageset_applies`: the runtime pageset (batch=1).
- P17 `new_zero_plus_init_equals_new`: the state-level equivalence
  (the compaction is behavior-preserving).
- P18 `compaction_drain_one_identical`: the pcp path's drain-1 bound is
  identical between `new_zero()+init` and `new()` (the payload's actual
  usage — the D21 loop shape).

## The footprint resolution (before → after)

| figure | M-B.12d (model .data) | M-B.12e (model .bss) |
|--------|----------------------|----------------------|
| `MB11_ALLOC_MODEL` placement | `d` (.data) | **`b` (.bss)** |
| `.data` section | 1456K (PROGBITS) | **64 bytes** |
| `.bss` section | 83K (NOLOAD) | **1513K (NOLOAD)** |
| `payload.bin` | 1531952 (1.5 MB) | **76160 (74 KB) — 20× reduction** |
| on-disk `image` | 35968 | 33344 |
| `gz_size` | 25573 | 22950 |
| Memory: m2048 | 1421K rwdata / 83K bss | **0K rwdata / 1505K bss** |

The Memory: figures: `available + reserved == total` HOLDS (2094960 +
1668 = 2096628 — the TOTAL = the golden); the model is covered by the
image reservation either way (`ferrinux_image_end` follows `.bss`). The
reserved 1668K (vs M-B.11d-d's 1652K) = the M-B.12d code growth (the
exercise + sentinels, 56K→71K) + alignment.

## The boot matrix ×8 (this directory — `ferrinux-mb12e2-*`)

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1 | `ferrinux-mb12e2-reg-{256,512,2048,4096}-*.log{,.meta}` | the reg captures | **RAN-TO-END ×4** |
| 2 | `reg-{256,512,2048,4096}.txt` | vs the per-config reference goldens — `compare_boot.py` strict | **DIFF-PASS ×4** |
| 3 | `ferrinux-mb12e2-flag-{256,512,2048,4096}-*.log{,.meta}` | the flag captures (the exercise path) | **RAN-TO-END ×4** |
| 4 | `mi-{256,512,2048,4096}.txt` | `check_meminfo.py` | **DIFF-PASS ×4** |
| 5 | `zm-{256,512,2048,4096}.txt` | `check_zonemap.py` | **DIFF-PASS ×4** |
| 6 | (in-capture) | **0 `FERRINUX-PANIC-MODEL` markers ×8** — the exercise (conservation + pcp structure + the drain-1 bound via the RUNTIME `init_boot_pageset` batch=1) passed ALL FOUR real geometries with the model in `.bss` | **PASS** |

The flag boots are the critical test: the model is now `.bss` (zeroed at
boot by the entry code), the pageset is applied at RUNTIME
(`init_boot_pageset`), and the exercise's drain-1 bound (which depends
on batch=1) passed ×4 — proving the runtime pageset application + the
ordering (prep before the exercise) are correct.

## The verification battery

- `cargo test -p buddy`: **118/118** (108 alloc-tests incl. the new
  P15-P18 + 1 alloc-dump + 1 free-dump + 8 free).
- buddy no_std build (`x86_64-unknown-none`): clean.
- buddy clippy: **0 buddy-crate warnings** (the e820 warnings are
  pre-existing / unrelated).
- Oracle: buddy-alloc DIFF-PASS **260** + buddy-free DIFF-PASS **558**
  (unchanged — the library changes are additive; the oracle uses `new()`).
- Payload: `MB11_ALLOC_MODEL` `b` (.bss); payload.bin 74K; boot matrix
  ×8 DIFF-PASS + 0 markers.
- `.bss` zeroing: disassembly-verified (`bss-zeroing-and-compaction.txt`).

## Reproduce

```sh
cd rust && cargo test -p buddy          # 118 pins (108 alloc incl P15-P18)
cd ..
bash tools/oracle/buddy-alloc/run.sh    # 260 lines
bash tools/oracle/buddy-free/run.sh     # 558 lines
cd rust && cargo run -p xtask -- build  # the verification image (payload 74K)
cd ..
nm rust/target/x86_64-unknown-none/release/ferrinux-x86-64 | grep MB11_ALLOC_MODEL  # b (.bss)
objdump -d --section=.entry32 rust/target/x86_64-unknown-none/release/ferrinux-x86-64 | grep -A6 cs_reloaded  # the zeroing
# boot matrix: reg ×4 (no flag) + flag ×4 (ferrinux.meminfo); per-config
# --memory {256,512,2048,4096}; compare_boot.py / check_meminfo.py / check_zonemap.py
```

TEST-ONLY tooling note: the oracle tools never enter the kernel build
(AGENTS.md implementation constraints); the boot matrix uses the
verification image (the xtask pipeline).