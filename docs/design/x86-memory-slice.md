# M-B.5 design — x86 memory slice (Phase 3.1: boot/memory-map)

> Slice rule (PLAN.md §4 Phase 3+): design note citing baseline source paths →
> implementation → unit tests → differential tests → `status-map.json` update.
> All baseline citations below were read and line-verified against the frozen
> tree `/home/jeremy/ferrinux-ref/linux` (v7.3.9, `d88db0afbbce`) on
> 2026-12-17. Baseline = specification; this note is analysis, not code.

## 1. Scope

PLAN Phase 3 item 1: **boot/memory-map → physical memory management (buddy) →
page tables/VM**. This slice covers the *boot/memory-map* portion:

zeropage hygiene → e820 sanitize/merge → memblock-equivalent reservations →
memory accounting (the "Memory:" line inputs).

Explicitly NOT in this slice (tracked, dependency-ordered later): buddy
allocator, zones, page tables/VM proper, interrupts/timers (Phase 3.2), the
task model (Phase 3.3+).

## 2. Current payload inventory (verified state entering M-B.5)

- `rust/boot-x86_64/setup.S`: constructs the zeropage in bss (4096 bytes,
  zeroed; header.S:591-597 mirror), copies the 123-byte `struct setup_header`
  from block+0x1f1 into zeropage+0x1f1 (the boot-spec "clean boot_params
  buffer" contract — the sentinel at 0x1ef is NOT inside the copied region,
  so it stays 0 for spec-compliant loaders; QEMU verified: sentinel == 0).
  e820 consumed at the packed 20-byte uapi stride (bootparam.h:159;
  e820.c `BUILD_BUG_ON(sizeof(struct boot_e820_entry) != 20)` at :1279).
- `rust/kernel-x86-64/src/main.rs`: M-B.3 early-output protocol (banner →
  Command line → RAM map header → raw BIOS-e820 table with gap synthesis).
  **Tracked deviation #1**: sentinel *fail-loud* check instead of the
  baseline's sanitize rebuild. **Tracked deviation #2**: prints the RAW
  zeropage table — the baseline prints the *sanitized* table
  (e820.c:1272-1286 `e820__memory_setup` → `e820__print_table(who)` runs
  after `e820__update_table`). On QEMU's clean, sorted, non-overlapping map
  the two coincide — which is why M-B.3 DIFF-PASSed — but the pipeline must
  exist for correctness on dirty maps (and multi-config differential).
- Payload runs long-mode with: no IDT (exceptions triple-fault), interrupts
  disabled, 2 MiB-page tables covering 4 GiB, boot GDT from setup.S.
- Payload image uncompressed (M-B.4 deviation, explicit trigger = image
  milestone) and tiny — its section sizes necessarily differ from the
  baseline image's (relevant to §3.4).

## 3. Baseline dependency analysis

### 3.1 sanitize_boot_params (zeropage hygiene) — tracked deviation #1

Call sites (all idempotent): `arch/x86/kernel/head64.c:206`
(`x86_64_start_kernel`, before `setup_arch`), `arch/x86/boot/compressed/misc.c:422`
(decompressor context), `arch/x86/boot/compressed/pgtable_64.c:110`.
Idempotence: the sentinel field (0x1ef) is NOT in the preserve list, so the
first pass zeroes it and every later pass is a no-op.

Semantics (`arch/x86/include/asm/bootparam_utils.h:38-96`):
if `boot_params->sentinel != 0` → zero the WHOLE `struct boot_params`
(4096 bytes; arithmetic verified: eddbuf 6×36 ends 0xdd8, `_pad9[276]` →
0xeec, +276 = 0x1000), then copy the 20-field preserve list. The comment
(:41-52) is explicit that clearing only the sentinel is WRONG — the whole
structure must be rebuilt.

Preserve list (order = `to_save[]` at bootparam_utils.h:60-80; offsets from
`arch/x86/include/uapi/asm/bootparam.h:117-163` field comments; sizes from
the struct definitions — the C oracle in §5 recomputes every `sizeof`
authoritatively):

| # | field | off | len | source of len |
|---|-------|-----|-----|---------------|
| 1 | screen_info | 0x000 | 64 | 0x040 − 0x000 (apm_bios_info off) |
| 2 | apm_bios_info | 0x040 | 20 | 0x054 − 0x040 (_pad2 off) |
| 3 | tboot_addr | 0x058 | 8 | __u64 |
| 4 | ist_info | 0x060 | 16 | 4×__u32 (asm/ist.h:23) |
| 5 | hd0_info | 0x080 | 16 | __u8[16] |
| 6 | hd1_info | 0x090 | 16 | __u8[16] |
| 7 | sys_desc_table | 0x0a0 | 16 | __u16+__u8[14] |
| 8 | olpc_ofw_header | 0x0b0 | 16 | 4×__u32 packed |
| 9 | efi_info | 0x1c0 | 32 | 8×__u32 |
| 10 | alt_mem_k | 0x1e0 | 4 | __u32 |
| 11 | scratch | 0x1e4 | 4 | __u32 |
| 12 | e820_entries | 0x1e8 | 1 | __u8 |
| 13 | eddbuf_entries | 0x1e9 | 1 | __u8 |
| 14 | edd_mbr_sig_buf_entries | 0x1ea | 1 | __u8 |
| 15 | edd_mbr_sig_buffer | 0x290 | 64 | EDD_MBR_SIG_MAX=16 ×__u32 (uapi/linux/edd.h:52) |
| 16 | secure_boot | 0x1ec | 1 | __u8 |
| 17 | hdr | 0x1f1 | 123 | sizeof(struct setup_header) (setup.S:15 verified) |
| 18 | e820_table | 0x2d0 | 2560 | 128 ×20 (E820_MAX_ENTRIES_ZEROPAGE, bootparam.h:108) |
| 19 | eddbuf | 0xd00 | **492** | EDDMAXNR=6 (edd.h:39) × sizeof(struct edd_info)=**82** (edd_device_params=74 + 8 header bytes; edd.h:173-181 + edd_device_params definition) — ends **0xeec**, where `_pad9[276]` sits (0xeec..0x1000; struct total 0x1000 ✓). **CORRECTION 2026-12-17 (M-B.5b)**: the initial table said edd_info=36 / eddbuf=216 — derived by wrongly subtracting `_pad9`'s size from eddbuf's span (the regions are ADJACENT, not overlapping: eddbuf spans 0xd00..0xeec = 492). The C oracle (real `sizeof` via `BOOT_PARAM_PRESERVE`) caught it: bytes 0xdd8..0xeec diverged. |
| 20 | cc_blob_address | 0x13c | 4 | __u32 |

Consequences worth recording (mirror faithfully, do not "fix"): when the
sentinel fires, fields NOT preserved are zeroed — including `kbd_status`
(0x1eb), `acpi_rsdp_addr` (0x070), `ext_ramdisk_image/size` (0x0c0/0x0c4)
and `ext_cmd_line_ptr` (0x0c8 — outside `hdr`, which starts at 0x1f1).
A broken bootloader therefore loses initrd/cmdline-ext locations. That is
baseline behavior.

### 3.2 e820 pipeline — tracked deviation #2

Chain: `setup.c:975 e820__memory_setup()` →
`e820.c:1272-1286` (`BUILD_BUG_ON` 20-byte stride; `who =
x86_init.resources.memory_setup()` = `e820__memory_setup_default`,
`x86_init.c:71`; copies table to kexec/firmware variants; prints
`"BIOS-provided physical RAM map:\n"` then `e820__print_table(who)` —
**the printed table is the sanitized one**).

`e820__memory_setup_default` (e820.c:1234-1265):
1. `append_e820_table(boot_params.e820_table, boot_params.e820_entries)`
   (:449-473): `nr_entries == 0` → **-ENOENT**; per entry:
   `end = start + size - 1`; if `start > end && size` (64-bit overflow) →
   **-EINVAL, remaining entries ignored**; else `e820__range_add(start,
   size, type)`.
2. On failure (< 0): fallback map — compare `boot_params.alt_mem_k` vs
   `boot_params.screen_info.ext_mem_k`; `who = "BIOS-88"` (ext_mem_k wins)
   else `"BIOS-e801"`; `e820_table->nr_entries = 0`;
   `e820__range_add(0, LOWMEMSIZE(), E820_TYPE_RAM)` +
   `e820__range_add(HIGH_MEMORY, mem_size << 10, E820_TYPE_RAM)` where
   LOWMEMSIZE() = 0x9f000 (asm/setup.h:107), HIGH_MEMORY = 0x100000
   (asm/e820/types.h:99), mem_size = max(alt_mem_k, ext_mem_k) (KiB).
3. `e820__update_table(e820_table)` — sanitize (return value IGNORED by
   the caller).

`__e820__range_add` (:165-183): append-only (no dedup/merge here); if
`idx >= ARRAY_SIZE(table->entries)` → `pr_err("E820 table full; ignoring
[mem %#010llx-%#010llx]\n", start, start+size-1)` and return — the entry is
silently dropped, no error propagation. Kernel table:
`struct e820_table { u32 nr_entries; struct e820_entry entries[E820_MAX_ENTRIES]; }`
(types.h:85-88); `E820_MAX_ENTRIES = E820_MAX_ENTRIES_ZEROPAGE + 3*MAX_NUMNODES`
(types.h:80) = 128 + 3×64 = **320** for this defconfig
(CONFIG_NUMA=y, CONFIG_NODES_SHIFT=6 → MAX_NUMNODES = 1<<6,
nodemask_types.h:13). The C oracle (§5) pins this under the real config.

`e820__update_table` (:344-446), the sanitize core:
- `nr_entries < 2` → return **-1** (table left untouched — a single entry
  is never merged/sorted).
- `BUG_ON(nr_entries > max_nr_entries)`.
- Per-entry overflow bail: `addr + size < addr` → return **-1**.
- Change points: for every NON-EMPTY entry (size != 0) two points:
  start (`addr = entry->addr`, `entry` ptr) and end (`addr = entry->addr +
  entry->size`, same ptr).
- `sort(change_point, chg_nr, ..., cpcompare, NULL)` — lib/sort.c
  (non-recursive O(n log n) hybrid; `cpcompare` :309-325: address
  dominates; equal addresses → the point that is an END marker
  (`cp->addr != cp->entry->addr`) sorts GREATER than a start marker; two
  markers of the same kind at the same address compare equal → order
  between them is sort-implementation-defined. The overlap resolution
  below is set-based (max over the overlap list; removal by pointer
  identity), so tie order cannot affect the result — the C oracle
  differential (§5) verifies this empirically rather than by argument.)
- Loop over sorted change points: start-marker → push entry ptr onto
  `overlap_list`; end-marker → remove that ptr (scan, swap-with-last,
  decrement). `current_type` = MAX type over `overlap_list` (comment
  :408-411: "larger value takes precedence — 1=usable, 2,3,4,4+=unusable").
- Emit rule (:418-434): if `current_type != last_type ||
  !e820_type_mergeable(current_type)`: close the previous segment
  (`size = cp->addr - last_addr`; skip if 0; bounds check
  `++new_nr_entries >= max_nr_entries` → **break, discarding remaining
  change points**); if `current_type` nonzero open a new segment at
  `cp->addr`. `e820_type_mergeable` (:329-342): PRAM (12) and
  SOFT_RESERVED (0xefffffff) are NOT mergeable; everything else is.
- Copy `new_entries` back; `nr_entries = new_nr_entries`; return 0.

Type enum (types.h:10-38): RAM=1, RESERVED=2, ACPI=3, NVS=4, UNUSABLE=5,
PMEM=7, PRAM=12, SOFT_RESERVED=0xefffffff. (Print names mirrored already
in M-B.3 from e820.c:190-203.)

### 3.3 memblock ingestion + reservations (setup_arch flow)

- `e820__memblock_setup` (e820.c:1288-1348):
  `memblock_set_current_limit(ISA_END_ADDRESS)` (0x100000, types.h:94);
  `memblock_allow_resize()`; per sanitized entry: `end != (resource_size_t)end`
  → skip (overflow guard); `SOFT_RESERVED` → `memblock_reserve`;
  `!= RAM` → continue; `RAM` → `memblock_add`.
- Reservation sequence in `setup_arch` (arch/x86/kernel/setup.c):
  - `early_reserve_initrd` (:349-361): guards `type_of_loader && ramdisk_image
    && ramdisk_size`; `memblock_reserve_kern(ramdisk_image, ramdisk_end -
    ramdisk_image)` where `ramdisk_end = ramdisk_image + ramdisk_size`
    (NOT page-aligned — comment :365 "Assume only end is not page aligned").
  - `reserve_initrd` (:363-390): same guards; prints
    `"RAMDISK: [mem %#010llx-%#010llx]\n"` with
    `(ramdisk_image, PAGE_ALIGN(ramdisk_image + ramdisk_size) - 1)`; if the
    whole pfn range is mapped → `initrd_start = ramdisk_image + PAGE_OFFSET`
    (easy case — QEMU with initrd below 4G in RAM hits this; golden line 36
    `RAMDISK: [mem 0x7ffcf000-0x7ffcffff]`); else `relocate_initrd()`
    (:319-347, "Allocated new RAMDISK"/"Move RAMDISK" prints + panic paths)
    + `memblock_phys_free`.
  - `reserve_brk` (:283-292): `memblock_reserve_kern(_brk_start.._brk_end)`.
  - Kernel-image reservations: `memblock_reserve_kern(__pa_symbol(_text),
    ...)` family around setup.c:975+ (exact call list to be pinned during
    M-B.5c implementation; our payload's image geometry maps to the
    baseline symbols via our linker script — recorded as a mapping table
    in that sub-unit's evidence).
- Zeropage fields consumed (M-B.2 verified offsets): `ext_ramdisk_image`
  0x0c0, `ext_ramdisk_size` 0x0c4, `ext_cmd_line_ptr` 0x0c8,
  `hdr.ramdisk_image`/`hdr.ramdisk_size` (OR-combined per setup.c:296-315).

### 3.4 "Memory:" accounting (mm/mm_init.c)

`mem_init_print_info` (mm_init.c:2550-2598, called from
`page_alloc_init_late` :2267):
- `physpages = get_num_physpages()` (include/linux/mm.h:4179-4187: sum of
  `node_present_pages(nid)` over online nodes — i.e., memblock-present
  pages after reservations... precisely: node present pages = what the
  node has, before buddy free accounting; `nr_free_pages()` is the buddy
  free count).
- Section sizes: `codesize = _etext - _stext`, `datasize = _edata - _sdata`,
  `rosize`, `bss_size`, init sizes (+`adj_init_size` special cases
  :2566-2581 for sections embedded in others).
- Print (:2585): `"Memory: %luK/%luK available (%luK kernel code, %luK
  rwdata, %luK rodata, %luK init, %luK bss, %luK reserved, %luK cma-reserved"`
  (+ highmem clause under CONFIG_HIGHMEM — off in defconfig) with
  `K(nr_free_pages()), K(physpages), codesize/SZ_1K, datasize/SZ_1K,
  rosize/SZ_1K, (init_data_size+init_code_size)/SZ_1K, bss_size/SZ_1K,
  K(physpages - totalram_pages() - totalcma_pages), K(totalcma_pages)`.
  `K(x) = x << (PAGE_SHIFT-10)` (mm/internal.h:747; x86_64 PAGE_SHIFT=12 →
  ×4).
- Golden line 152: `Memory: 2012580K/2096628K available (20938K kernel
  code, 2988K rwdata, 8104K rodata, 2932K init, 604K bss, 79724K reserved,
  0K cma-reserved)`. 2096628K → physpages = 524157 — derivable from the
  SAME QEMU e820 map our pipeline consumes.

**Equivalence caveat (recorded, not normalized away):** the section-size
figures describe the RUNNING kernel's image. The baseline's numbers describe
the baseline image; our payload image is structurally different (tiny,
uncompressed, different linker layout). Byte-matching those figures against
the golden is impossible and meaningless. The verifiable invariants are:
(a) line FORMAT (prefix, field order, K arithmetic, spacing);
(b) `K(physpages)` total — must equal the e820-derived page count for the
same machine config (baseline golden: 2096628K under `-m 2048`);
(c) `reserved` figure consistent with OUR reservation model
(`physpages - totalram_pages`), computed from our own geometry;
(d) `available` = K(nr_free_pages()) consistent with our free-page model
(in this slice: a modeled figure; the real buddy allocator lands later —
recorded as `unverified` until then).

## 4. Sub-unit decomposition (each = one commit, evidence classes per PROGRESS.md)

### M-B.5a — e820 processing (crate `rust/e820/`)

**Status: IMPLEMENTED + VERIFIED 2026-12-17** — host-side C-oracle
DIFF-PASS (842 dump lines, 37 scenarios, unmodified frozen e820.c
fragments + real lib/sort.c); 7/7 host tests; no_std bare-target build;
payload integration (`memory_setup_default` pipeline before the RAM-map
print, `who`-prefixed table lines) — M-B.3 strict DIFF-PASS maintained
on the QEMU capture (image `e6557b3b…d641`, RAN-TO-END). Finding
recorded: glibc-vs-kernel printf divergence on `%#x` with value zero
(kernel `number()` emits the `0x` prefix unconditionally for base 16 —
lib/vsprintf.c:466,490-495,535-543; the Rust formatter mirrors the
KERNEL, pinned by literal test; scenario corpus avoids the edge).
Evidence: `docs/evidence/mb5a-e820-20261217/` +
`tools/oracle/e820/README.md`.

- no_std lib, `#![forbid(unsafe_code)]` (precedent: decompress-gz).
- Mirror: type enum (values above), `E820Entry`/`E820Table` (zeropage 128 /
  kernel 320-under-defconfig sizing rule), `append_e820_table` semantics
  (-ENOENT/-EINVAL classes), `__e820__range_add` (+ table-full pr_err
  message text), `e820__update_table` (change points, cpcompare order,
  overlap max-type resolution, mergeable rules, bounds-break truncation),
  fallback map + `who` selection ("BIOS-e820"/"BIOS-88"/"BIOS-e801").
- Host tests: crafted maps — unsorted, overlapping (all type pairs),
  adjacent same-type (merge vs PRAM/SOFT_RESERVED no-merge), zero-size
  entries, overflow entries (start+size wraps), >max entries, empty,
  single entry (→ -1 untouched), fallback paths.
- DIFFERENTIAL (two independent oracles):
  1. **C oracle harness**: compile the frozen baseline's `e820.c` functions
     + `lib/sort.c` + minimal stubs (printk/pr_err/BUG_ON/sort plumbing) on
     the host; identical crafted inputs → compare sanitized tables entry by
     entry. This is a differential EXPERIMENT using the original as oracle
     (AGENTS.md: "The original implementation ... define the specification.
     Resolve conflicts through investigation and differential
     experiments"); the oracle is test-only tooling, never linked into the
     kernel, and its source provenance is the frozen tree.
  2. **QEMU map differential**: the real zeropage map (9 entries, M-B.2
     capture) → sanitize → gap-synthesized print == golden lines 11-24
     byte-exact.
- Payload integration: pipeline runs before the RAM-map print. On QEMU's
  clean map output must be UNCHANGED → M-B.3 strict DIFF-PASS is the
  regression gate for this integration.

### M-B.5b — sanitize_boot_params rebuild (resolves tracked deviation #1)

**Status: IMPLEMENTED + VERIFIED 2026-12-17** — crate `rust/bootparam/`
(no_std, forbid(unsafe_code)): preserve-list table (20 fields), gate at
0x1ef, in-place "zero non-preserved bytes" rebuild (exact equivalent of
the C scratch rebuild — ranges disjoint, const/runtime-audited);
payload integration replaced the M-B.2 fail-loud check (no-op on QEMU:
sentinel == 0; regression gate = M-B.3/M-B.5a/M-B.5b boots, all
DIFF-PASS). C-oracle differential (tools/oracle/bootparam/: the REAL
frozen `bootparam_utils.h` + `bootparam.h` compiled host-side, REAL
struct, `_Static_assert`-pinned sizes): **DIFF-PASS, 12 dump lines**
(6 scenarios × full 4096-byte results). **Finding caught by the
oracle**: eddbuf preserve length 216 → **492** (sizeof(edd_info)=82,
edd_device_params=74+8; the initial value came from a circular
arithmetic check — corrected with the wrong-derivation record in §3.1
row 19 + tools/oracle/bootparam/README.md). Boot-path differential
with a non-compliant loader: **unverified** (custom loader needed;
recorded). Evidence: `docs/evidence/mb5b-bootparam-20261217/`.
- Preserve-list table (§3.1) as data; full-struct zero + selective copy;
  sentinel gate. Payload integration REPLACES the fail-loud check (on QEMU
  sentinel == 0 → no observable change; the M-B.2/M-B.3 boots are the
  regression gate).
- Host tests: crafted 4096-byte buffers with sentinel set + garbage in
  every field class (preserved and non-preserved), boundary garbage around
  each preserve-list edge.
- DIFFERENTIAL: C oracle = the REAL `bootparam_utils.h` + `bootparam.h`
  compiled on host (static inline, self-contained uapi headers) → byte-compare
  full 4096-byte results.
- Boot-path differential (non-compliant loader setting the sentinel):
  **unverified** — recorded; would require a custom loader image (future
  work; noted in status-map).

### M-B.5c — reservation model + memory accounting
- Region-list model mirroring the memblock operations this flow uses
  (`memblock_add`, `memblock_reserve`, `memblock_phys_free`, allocation
  queries) over sorted ranges — a faithful subset, NOT full memblock
  (resize/NUMA/movable-node semantics recorded as out-of-slice with
  citations).
- `e820__memblock_setup` ingestion rules (§3.3); initrd reservation +
  guards + "RAMDISK:" line computation; kernel-image reservation via a
  geometry mapping table (baseline symbols → our linker layout).
- "Memory:" figure computation (§3.4 invariants a-d); emission OPT-IN via
  kernel cmdline flag (`ferrinux.meminfo`) so fixed-condition captures stay
  protocol-clean (golden comparison unaffected); differential runs pass the
  flag and check format + total parity (2096628K under -m 2048) + reserved
  consistency.
- NUMA reduction: q35/-smp 4 presents ONE node; single-node equivalence
  recorded; multi-node unverified (no qemu topology knob in the fixed
  harness; `--extra-qemu` variations documented when used).

### M-B.5d — IDT/GDT bridge (decision record, implementation deferred)
The memory slice needs no interrupts: the payload runs with interrupts
disabled and no IDT (exceptions triple-fault — acceptable for slice scope,
recorded). Baseline IDT facts pinned for the unit that needs them
(Phase 3.2 interrupts/timers): `head_64.S:74`
`__pi_startup_64_setup_gdt_idt`, `:376 early_setup_idt`,
`:488-505 early_idt_handler_array` + `:508-542 early_idt_handler_common`;
`arch/x86/kernel/idt.c` (`idt_table` :176, early setup :215-240). Decision:
IDT lands with the first exception-safe unit, not before — building it now
would be unverifiable dead weight. Tracked in status-map, not silent.

## 5. Verification strategy (slice-level)

1. **C oracle harness** (`tools/oracle/` or per-sub-unit test dir): host
   build of frozen-baseline C fragments with stubs; deterministic inputs;
   raw outputs kept as evidence. Oracle source = frozen tree only; no C
   ever enters the kernel build.
2. **Rust host tests**: crafted-input matrices per sub-unit (edge cases
   enumerated in §4).
3. **QEMU differentials**: golden-line comparisons (fixed conditions) +
   memory-map variation runs (`-m 256/512/2048/4096` via `--extra-qemu`;
   variation runs are differential-only, conditions recorded per run —
   the golden remains the -m 2048 capture).
4. Evidence classes recorded per sub-unit in PROGRESS.md; `unverified`
   never counted as done; every mismatch gets a reproducible case + raw
   logs (PLAN §5).

## 6. Deviation ledger after M-B.5 (expected end state)

- RESOLVED by this slice: #1 sentinel fail-loud → sanitize rebuild (M-B.5b);
  #2 raw e820 print → sanitized pipeline (M-B.5a).
- REMAINING (explicit, with triggers): decompression + reloc application
  (image milestone, M-B.4 decision); uncompressed payload (same); IDT
  absence (M-B.5d/Phase 3.2); buddy/zones/page-tables absence (Phase 3.1+
  subsequent units); NUMA single-node reduction; section-size figures
  image-specific (§3.4 caveat); boot-path sentinel differential unverified
  (custom loader needed).