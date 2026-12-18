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

- `rust/arch/x86/boot/setup.S`: constructs the zeropage in bss (4096 bytes,
  zeroed; header.S:591-597 mirror), copies the 123-byte `struct setup_header`
  from block+0x1f1 into zeropage+0x1f1 (the boot-spec "clean boot_params
  buffer" contract — the sentinel at 0x1ef is NOT inside the copied region,
  so it stays 0 for spec-compliant loaders; QEMU verified: sentinel == 0).
  e820 consumed at the packed 20-byte uapi stride (bootparam.h:159;
  e820.c `BUILD_BUG_ON(sizeof(struct boot_e820_entry) != 20)` at :1279).
- `rust/arch/x86/kernel/kernel-x86-64/src/main.rs`: M-B.3 early-output protocol (banner →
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
    ramdisk_image)` where `ramdisk_end = PAGE_ALIGN(ramdisk_image +
    ramdisk_size)` — **CORRECTION 2026-12-17 (M-B.5c)**: the initial note said
    `ramdisk_end = ramdisk_image + ramdisk_size` (NOT page-aligned); the
    frozen code (setup.c:357) applies `PAGE_ALIGN`. The comment "Assume only
    end is not page aligned" explains WHY: the START is page-aligned, the raw
    END may not be, so PAGE_ALIGN rounds the end up. (`reserve_initrd`
    :363-390 uses the same PAGE_ALIGN for its printed end.)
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

### 3.5 M-B.5c resolved analysis (2026-12-17) — reservation model + Memory:

All line numbers re-verified against the frozen tree this session.

**Page-0 reconciliation — RESOLVED.** The node-start pfn = 1 (0x1000) in the
golden `Initmem setup node 0 [mem 0x1000-0x7ffdefff]` is produced by
`trim_bios_range()` (setup.c:753) via `e820__range_update(0, PAGE_SIZE,
E820_TYPE_RAM, E820_TYPE_RESERVED)` (:764), which flips the first page's e820
type BEFORE `e820__memblock_setup()` ingests the table. It is NOT
`memblock_reserve(0, SZ_64K)` (:819): that is a separate BIOS-corruption /
L1TF reservation (affects the *reserved* figure, not the total/node-start),
and it runs in `early_reserve_memory()` (:972) BEFORE memblock.memory is
populated — `__memblock_reserve` (memblock.c:1007-1016) only appends to
`memblock.reserved` and never splits `memblock.memory`.

**setup_arch ordering (verified).** `early_reserve_memory` :972 (→
`memblock_reserve(0,SZ_64K)` :819, `early_reserve_initrd` :821,
`reserve_bios_regions`, `trim_snb_memory`) → `e820_add_kernel_range` :1030 →
`trim_bios_range` :1031 → `reserve_brk` :1085 → `e820__memblock_setup` :1089
→ `reserve_initrd` :1185 → `initmem_init` :1203. So the initrd is reserved
(:821) before RAM ingestion (:1089); reserved and memory are separate lists,
so the initrd's pages remain in memblock.memory AND in memblock.reserved.

**physpages derivation — VERIFIED exact.** With the page-0 trim, memory
regions = [(0x1000, 0x9fc00), (0x100000, 0x7ffdf000)]; Σ(PFN_DOWN(end) −
PFN_UP(start)) = 158 + 523999 = **524157** = 2096628K/4 = golden total. Node
range [pfn 1, pfn 0x7ffdf) matches the Initmem line. Region B as an e820
entry is (addr=0x100000, size=**0x7FEDF000**) — its END is
0x100000 + 0x7FEDF000 = **0x7ffdf000** (PFN 524255), confirmed by the
Initmem end 0x7ffdefff. The size (0x7FEDF000) and the end (0x7ffdf000)
differ by region B's 0x100000 base — an earlier analysis pass conflated the
two; neither is a typo (the payload reads the real map at runtime, so no
hardcoded address is involved).

**RAMDISK line.** `get_ramdisk_image/size` (setup.c:296-317) OR-combine
`hdr.ramdisk_*` with `ext_ramdisk_* << 32`, falling back to `phys_initrd_*`
when 0. `ramdisk_end = PAGE_ALIGN(image + size)`; line = `[mem image,
ramdisk_end - 1]` (`%#010llx`). Golden: image 0x7ffcf000, size 1697 →
ramdisk_end 0x7ffd0000 → `[mem 0x7ffcf000-0x7ffcffff]` = golden line 36. ✓

**pfn_range_is_mapped — slice model (recorded).** init.c:517-527 checks the
`pfn_mapped[]` array, populated by the page-table mapping code our minimal
payload does not run. The slice models "mapped" = the initrd pfn range lies
within a memblock.memory RAM region — faithful to the baseline's effective
behavior for an in-RAM initrd (QEMU easy case: no relocate). The real
`pfn_mapped[]` mechanism is page-table territory (later phase). Recorded as a
MODEL, not the baseline mechanism.

**Zone-unavailable + Initmem lines — DEFERRED (zone/memmap unit).** "On node
0, zone DMA: N pages in unavailable ranges" is emitted by
`init_unavailable_range` (mm_init.c:820-836) during memmap_init (struct-page
init of memblock.memory holes) — a distinct accounting from the physpages
total. DMA 97 = the [0x9fc00, 0x100000) gap (pfn [159, 256)); the node hole
count 524254 − 524157 = 97 is consistent. The 1-page and 33-page ranges are
per-section memmap ranges (they sum to 131 ≠ 97, so they are not a clean hole
partition — to be resolved in the zone unit). The `Initmem setup node` line
(mm_init.c:1671, get_pfn_range_for_nid) is likewise free_area_init_node
territory. Both deferred to the zone/memmap unit (Phase 3.1+); M-B.5c emits
RAMDISK + Memory: only. Decision recorded, not silent. (RESOLVED by
analysis in §3.8/M-B.9a: the 1-page range = pfn 0 inside the DMA zone
(span [1, 0x1000)); the 33-page range = the trailing section-aligned hole
[mem_end, round_up(mem_end, 0x8000)) counted via for_each_valid_pfn —
SECTION-granular validity, not a clean hole partition of the gap; the
"they sum to 131 ≠ 97" observation is explained: 1 + 97 + 33 are three
DISTINCT holes attributed by the region walk, and the 33 counts only the
present-section part in m4096.)

**"Memory:" pre-buddy model (§3.4 invariants a-d).** total = physpages (real,
verifiable). reserved = pages in (memblock.reserved ∩ memblock.memory) — our
reservation model; it excludes buddy overhead (mem_map etc.) so it
UNDERCOUNTS vs the golden 79724K (recorded). available = total − reserved —
a modeled UPPER BOUND (real nr_free_pages is lower: boot allocations + buddy
overhead); recorded `unverified` until buddy lands. Image sizes = our
payload's actual section sizes (image-specific; differ from golden per §3.4
caveat). cma = 0. HARD checks: line format + total parity (2096628K @ -m 2048)
+ reserved self-consistency. available/reserved are NOT golden-matched
(impossible pre-buddy; recorded honestly).

**memblock region-list subset (memblock.c:610-714).** `memblock_add_range`:
the new range is split around existing regions (overlaps never modify
existing regions), the gap portions are inserted, then `memblock_merge_regions`
makes the list minimal. `memory` and `reserved` are SEPARATE lists —
`memblock_reserve` never splits `memory`. Out-of-slice (recorded with
citations): array resize/doubling, NUMA node assignment, movable-node, and
region flags (MEMBLOCK_RSRV_KERN etc.) — flags do not affect the slice's page
counts (the covered-size invariant holds regardless of merge grouping).

### 3.6 M-B.7 resolved analysis (2026-12-17) — initrd relocate branch

The `reserve_initrd` HARD path (initrd not in mapped RAM) is the remaining
unmodeled initrd behavior (§6 ledger: "initrd relocate branch not modeled").
All line numbers re-verified against the frozen tree this session.

**Baseline call graph (setup.c + mm/memblock.c + arch/x86/mm/init.c).**

```
reserve_initrd (setup.c:363-390)
├─ get_ramdisk_image/size (setup.c:296-317)   [OR-combine + phys_initrd fallback]
├─ guard: !type_of_loader || !image || !size → return (setup.c:370-372)
├─ initrd_start = 0
├─ printk KERN_INFO "RAMDISK: [mem %#010llx-%#010llx]\n" (image,
│        PAGE_ALIGN(image+size)-1)  (setup.c:376-377)
├─ pfn_range_is_mapped(PFN_DOWN(image), PFN_DOWN(end))  (setup.c:379-380;
│        init.c:517-527: containment in ONE pfn_mapped[] entry —
│        start >= entry.start && end <= entry.end; entries are EXCLUSIVE-end
│        pfn ranges, init.c:504-515 add_pfn_range_mapped(start>>12, ret>>12))
│   └─ true → EASY: initrd_start = image + PAGE_OFFSET; initrd_end =
│            initrd_start + size; return (setup.c:381-385)
├─ relocate_initrd (setup.c:319-347)
│   ├─ area_size = PAGE_ALIGN(ramdisk_size)
│   ├─ relocated = memblock_phys_alloc_range(area_size, PAGE_SIZE, 0,
│   │              PFN_PHYS(max_pfn_mapped))   (setup.c:328-329)
│   │   └─ memblock_alloc_range_nid(size, align, 0, end, NUMA_NO_NODE,
│   │        false)  (memblock.c:1624-1634)
│   │       ├─ flags = choose_memblock_flags() → MEMBLOCK_NONE (no KHO,
│   │       │        no mirroring on QEMU: memblock.c:180-187)
│   │       ├─ align != 0 (PAGE_SIZE) — the !align→SMP_CACHE_BYTES branch
│   │       │        (memblock.c:1578-1582) is not taken
│   │       ├─ found = memblock_find_in_range_node(size, align, 0, end,
│   │       │        NUMA_NO_NODE, MEMBLOCK_NONE)  (memblock.c:308-328)
│   │       │   ├─ end is a concrete value (NOT the ACCESSIBLE sentinel) →
│   │       │   │        memblock.current_limit does NOT pump end (314-316)
│   │       │   ├─ start = max(0, PAGE_SIZE) = PAGE_SIZE; end = max(start,end)
│   │       │   │        (memblock.c:319-320)
│   │       │   └─ memblock_bottom_up() == FALSE → TOP-DOWN:
│   │       │        memblock.bottom_up = false is the ONLY writer in the
│   │       │        kernel proper (memblock.c:138 initializer; the only
│   │       │        memblock_set_bottom_up callers are the KUnit tests in
│   │       │        tools/testing/memblock/) →
│   │       │        __memblock_find_range_top_down (memblock.c:269-291):
│   │       │        for_each_free_mem_range_reverse (memory minus reserved,
│   │       │        DESCENDING — __next_mem_range_rev memblock.c:1365+;
│   │       │        __next_mem_range ascending twin at :1274-1345):
│   │       │        clamp this_start/this_end to [start,end];
│   │       │        if (this_end < size) continue;
│   │       │        cand = round_down(this_end - size, align);
│   │       │        if (cand >= this_start) return cand
│   │       ├─ found && !__memblock_reserve(found, size, NUMA_NO_NODE,
│   │       │        MEMBLOCK_RSRV_KERN) → done; __memblock_reserve =
│   │       │        memblock_add_range(&memblock.reserved, ...)
│   │       │        (memblock.c:1007-1016) — the region-list add already
│   │       │        mirrored by rust/mm/memblock RegionList::add
│   │       ├─ NUMA fallback skipped: numa_valid_node(NUMA_NO_NODE) == false
│   │       │        (memblock.c:1590-1596)
│   │       ├─ MIRROR retry skipped: flags == MEMBLOCK_NONE (1598-1603)
│   │       ├─ memblock_prep_allocation (1508-1532): kmemleak (no-op slice)
│   │       │        + accept_memory — NO-OP without SEV/TDX
│   │       │        (include/linux/mm.h:5452-5458 stub; x86 SEV hook;
│   │       │        QEMU qemu64 harness → no-op; trigger = SEV unit)
│   │       └─ return found;  alloc failure → 0
│   ├─ if (!relocated) panic("Cannot find place for new RAMDISK of size
│   │        %lld\n", ramdisk_size)  (setup.c:330-332)
│   ├─ initrd_start = relocated + PAGE_OFFSET; initrd_end = initrd_start +
│   │        ramdisk_size  (setup.c:334-335)  [virtual-addrs: L4 PAGE_OFFSET
│   │        = 0xffff888000000000; NOT printed in this slice — physical addrs
│   │        are the observable; recorded]
│   ├─ printk KERN_INFO "Allocated new RAMDISK: [mem %#010llx-%#010llx]\n"
│   │        (relocated, relocated + ramdisk_size - 1)  (setup.c:336-337)
│   ├─ copy_from_early_mem((void *)initrd_start, ramdisk_image, ramdisk_size)
│   │        (setup.c:339; mm/early_ioremap.c:263-283 — chunked early_memremap
│   │        + memcpy + early_memunmap; -ENOMEM → panic("Copy RAMDISK failed
│   │        \n") setup.c:340-341)  [SLICE MODEL: success — the slice does not
│   │        manage memory CONTENTS; the observable prints depend only on the
│   │        decision points; failure paths recorded below]
│   └─ printk KERN_INFO "Move RAMDISK from [mem %#010llx-%#010llx] to [mem
│            %#010llx-%#010llx]\n" (old image, old image+size-1, relocated,
│            relocated+size-1)  (setup.c:343-346)
└─ memblock_phys_free(ramdisk_image, ramdisk_end - ramdisk_image)
         (setup.c:389; memblock.c:988-1005 — early boot (!slab_is_available):
         memblock_remove_range(&memblock.reserved, base, size) = isolate
         (split at boundaries, memblock.c:812-870) + remove contained
         regions (:872-885) — mirrored by rust/mm/memblock RegionList::remove)
```

**Ordering facts.** `init_mem_mapping()` (setup.c:1138, comment :1068 "need
this before calling reserve_initrd") runs BEFORE `reserve_initrd` (:1185), so
`max_pfn_mapped`/`pfn_mapped[]` are populated at the branch decision.
`early_reserve_initrd` (:821, inside `early_reserve_memory` :972) runs BEFORE
`e820__memblock_setup` (:1089) — the old initrd extent is reserved before RAM
ingestion; reserved and memory are separate lists, so the initrd pages are in
BOTH lists until `memblock_phys_free` removes the old reservation
(§3.5 setup_arch ordering, verified).

**max_pfn_mapped semantics — CODE AUTHORITATIVE, comment stale.**
setup.c:64-65 comments call max_pfn_mapped "highest directly mapped pfn > 4
GB", but the only generic writer, `add_pfn_range_mapped` (init.c:510), takes
`max(max_pfn_mapped, end_pfn)` over EVERY mapped range (RAM + KERN_RESERVED,
init.c:552 + :560 comment). On the fixed harness (no RAM > 4G at -m ≤ 2048;
the >4G RAM at -m 4096 is mapped too) the value is the end-pfn of the highest
mapped region. The alloc upper bound `PFN_PHYS(max_pfn_mapped)` is therefore
the top of the highest RAM region (exclusive end).

**Slice model decisions (recorded, with triggers).**

1. **mapped predicate** (refines the §3.5 model): initrd `[PFN_DOWN(image),
   PFN_DOWN(ramdisk_end))` is "mapped" ⟺ ∃ ONE region R of `memblock.memory`
   with `PFN_DOWN(image) >= PFN_DOWN(R.base) && PFN_DOWN(ramdisk_end) <=
   PFN_DOWN(R.end())` — the exclusive-end containment convention of the
   baseline's `pfn_range_is_mapped` (init.c:522-523) over RAM ranges (the
   direct map covers RAM+KERN_RESERVED; the fixed harness's e820 has no
   KERN_RESERVED entries — verified against the golden maps). Golden check:
   image pfn 0x7ffcf, end pfn 0x7ffd0 vs region B [0x100000, 0x7ffdf000):
   0x7ffcf >= 0x100 ✓, 0x7ffd0 <= 0x7ffdf ✓ → EASY (matches the golden: no
   relocate lines). `pfn_down(R.base)` vs `pfn_up(R.base)` is
   indistinguishable for page-aligned e820-derived regions; the page-table
   unit replaces the model with the real `pfn_mapped[]` (trigger recorded).
2. **alloc upper bound**: `PFN_PHYS(max_pfn_mapped)` modeled as the exclusive
   end of the highest `memblock.memory` region (= top of the highest RAM, per
   the code-authoritative semantics above). Trigger: page-table unit.
3. **allocation policy**: TOP-DOWN free-range search (memblock.bottom_up
   false — the kernel-proper fact above); free ranges = memory minus
   reserved (the `__next_mem_range`[_rev] lockstep semantics, memblock.c:
   1274-1345/1365+); per-range clamp + `round_down(this_end - size, align)`
   candidate + `cand >= this_start` acceptance; `start = max(start,
   PAGE_SIZE)`, `end = max(start, end)` (memblock.c:319-320). On success the
   found range is RESERVED (memblock.c:1587 → :1007-1016). No NUMA fallback,
   no MIRROR retry, no kmemleak, accept_memory no-op (all recorded above).
4. **copy_from_early_mem**: modeled SUCCESS (the slice does not manage
   memory contents; the prints depend only on the decisions). The real
   mechanism (early_ioremap slot chunking, mm/early_ioremap.c:263-283) and
   its -ENOMEM panic land with the memory-content unit (trigger recorded).
5. **panic paths** (alloc failure setup.c:330-332; copy failure :340-341):
   the slice has NO panic/console infrastructure (M-B.5d decision: IDT/
   exception-safe units later). MODEL: fail-loud halt with a distinctive
   marker carrying the panic's format string + arguments (the M-B.2
   sentinel-fail-loud precedent, retired-when-real-mechanism-lands pattern).
   DEVIATION (trigger: panic/console unit): the baseline's panic() output
   ("Kernel panic - not syncing: ..." via the console path) is NOT modeled;
   the decision point (which branch + the arguments) IS modeled and is what
   the oracle leg verifies. The copy-failure panic is unreachable in the
   model (copy = success by decision 4).
6. **emission**: the two relocate prints follow the slice's established
   record() protocol-emitter model (M-B.5c precedent: the baseline emits
   them as timestamped KERN_INFO printks — golden line 36 shows
   `[    0.018601] RAMDISK: ...` — the slice has no timekeeping/console-init;
   content comparison is the verification level, check_meminfo pattern).
7. **reachability**: QEMU's fixed harness ALWAYS places the initrd inside
   RAM (top-of-RAM placement: 0x0ffcf000 @ -m 256, 0x7ffcf000 @ -m 2048 —
   golden observations), so the hard path is BOOT-UNREACHABLE here.
   Verification split: (a) C-oracle leg = the differential evidence for the
   hard path (frozen setup.c + memblock.c + init.c fragments vs the Rust
   model, scenario corpus incl. failure decision points); (b) boot level =
   regression gate ONLY (easy path unchanged: strict protocol compare +
   flagged content parity must not move). Hard-path boot: unverified
   (custom loader required — same class as the M-B.5b non-compliant-loader
   differential).

**Sub-unit plan.** M-B.7a: this analysis + rust/mm/memblock allocation
primitives (free-range iteration, top-down find, alloc_range, phys_free via
the existing `remove`) + host tests. M-B.7b: payload hard-path integration +
boot regression gates. M-B.7c: C-oracle leg + evidence + docs + ledger.

### 3.7 M-B.8 resolved analysis (2026-12-17) — the four remaining setup.c reservation flows

Closes the §6 ledger item "brk/setup_data/bios/snb reservations not modeled".
All line numbers verified against the frozen tree this session.

**Call ordering (setup_arch skeleton, verified).** `setup_arch` (:884) →
`early_reserve_memory` (:972, body :797-827): kernel image
`memblock_reserve_kern(_text, __end_of_kernel_reserve - _text)` (:805 —
MODELED by M-B.5c via the link.ld symbols) → `memblock_reserve(0, SZ_64K)`
(:819 — modeled) → `early_reserve_initrd` (:821 — modeled) →
`memblock_x86_reserve_range_setup_data` (:823) → `reserve_bios_regions`
(:825) → `trim_snb_memory` (:826) — all four UNMODELED until M-B.8 →
`e820__memory_setup` (:974+) → `e820_add_kernel_range` (:1030) →
`trim_bios_range` (:1031 — modeled, M-B.5c addendum) → `early_alloc_pgt_buf`
(:1078 → init.c:187-197, extend_brk of INIT_PGT_BUF_SIZE) → `reserve_brk`
(:1085, comment: "Need to conclude brk, before e820__memblock_setup() ...
could overlap with brk area") → `e820__memblock_setup` (:1089 — modeled) →
`reserve_initrd` (:1185 — modeled M-B.5c/M-B.7) → `initmem_init` (:1203).

**Flow 1 — `memblock_x86_reserve_range_setup_data` (setup.c:569-607, call
:823).** Walks the `boot_params.hdr.setup_data` linked list; per entry
`memblock_reserve_kern(pa_data, sizeof(*data) + data->len)` (:587);
SETUP_INDIRECT entries additionally reserve the indirect target
(branch :589-602; target :600-601); `early_memremap` failure → pr_warn
+ RETURN (not continue — :579-582/:593-596, mirrored faithfully). Zeropage offset: hdr.setup_data =
0x1f1 + 0x5f = **0x250** (u64, packed-unaligned; bootparam.h:73; hdr size
123 verified by the 0x7b struct total). QEMU reachability: EXPECTED 0
(QEMU's load path does not add setup_data entries — kexec/xen/jailhouse
feature) → loop no-op. **Probe verifies** (decision pending capture).

**Flow 2 — `reserve_bios_regions` (ebda.c:56-98, call :825).** Gate:
`x86_platform.legacy.reserve_bios_regions` — platform-quirks.c:14-19 sets
it 1 only for `X86_SUBARCH_PC`; the default is 0 (:14) and the subarch
switch (:16-20) sets 1 for X86_SUBARCH_PC. `X86_SUBARCH_PC = 0`
(bootparam.h:205); QEMU does not set hdr.hardware_subarch (zeroed
boot_params) → EXPECTED 0 = X86_SUBARCH_PC → **gate OPEN on QEMU**
(probe verifies; zeropage offset 0x1f1 + 0x4b = **0x23C**, u32).
Body: `bios_start = *(u16 *)0x413 << 10` (BIOS_RAM_SIZE_KB_PTR define
ebda.c:51; the conventional-memory-size word, read+shift :74-75);
clamp: `< BIOS_START_MIN (0x20000, ebda.c:53) || > BIOS_START_MAX
(0x9f000, :54) → 0x9f000` (:82-83);
`ebda_start = get_bios_ebda()` (ebda.c:86; bios_ebda.h:10-19:
`*(u16 *)0x40E << 4`, 0 = none); if `ebda_start >= 0x20000 && ebda_start < bios_start` →
`bios_start = ebda_start` (:93-94); then `memblock_reserve(bios_start,
0x100000 - bios_start)` (:97). **Boot-visible if active**: the reservation
spans the sub-1MB area; overlap with memory region A [0x1000, 0x9fc00)
(the e820 RAM entry ends 0x9fc00) = [bios_start, 0x9fc00) when
bios_start < 0x9fc00 → reserved∩memory grows by that many pages. With the
expected clamp (0x413 = 640 → 0xA0000 > 0x9f000 → 0x9f000) and a sane EBDA
below 0x9f000, the reservation start may be pulled down to the EBDA page.
Exact values → probe.

**Flow 3 — `trim_snb_memory` (setup.c:719-751, call :826).** Gate:
`snb_gfx_workaround_needed()` (:683-713): `early_pci_allowed()`
(pci/early.c:54-58: `(pci_probe & (CONF1|NOEARLY)) == CONF1`; pci_probe
default = BIOS|CONF1|CONF2|MMCONF, common.c:24-25, and the harness cmdline
adds no pci= options → EXPECTED true) then PCI config read of bus 0 dev 2
func 0 vendor (must be 0x8086) + device id against the SNB list
{0x0102,0x0112,0x0122,0x0106,0x0116,0x0126,0x010a} (:688-696; the
reads :702-710). QEMU q35:
no Sandy Bridge IGD on the bus (config reads of absent devices return
0xFFFF ≠ 0x8086) → EXPECTED false → early return, no reservations
(probe verifies with a real 0xCF8/0xCFC read). The bad_pages[] list
(:721-727; loop :746-750) + the KERN_DEBUG/KERN_WARNING prints (:733,
:748-749) are reached only when the gate is open.

**Flow 4 — `reserve_brk` (setup.c:283-292, call :1085).** Mechanism:
`_brk_start = _brk_end = __brk_base` (setup.c:78-79; vmlinux.lds.S:381-387
.brk = 64K slop + `*(.bss..brk)`); `extend_brk` (:258-275) allocates
upward with `BUG_ON((char *)(_brk_end + size) > __brk_limit)` (:267);
`reserve_brk` reserves `[_brk_start, _brk_end)` via `memblock_reserve_kern`
when non-empty, then locks the brk (`_brk_start = 0`, :291). The static
`RESERVE_BRK` entries (setup.h:121-123 C / :149-157 asm; users:
dmi_alloc 64K setup.c:74, early_pgt_alloc init.c:186) are LINKER CAPACITY declarations
only — no code references the `__brk_*` symbols by name (verified by grep);
head64.c:181-182 zeroes the whole .brk at entry. Runtime extend_brk
callers before :1085: `early_alloc_pgt_buf` (init.c:187-197, called
setup.c:1078 — the early page-table buffer, INIT_PGT_BUF_SIZE =
16 pages with CONFIG_RANDOMIZE_MEMORY=y, init.c:177-185) and the
`alloc_low_pages` brk fallback (init.c:148, page-table domain).
**Slice decision (recorded)**: our payload runs NO brk mechanism in the
slice's flow — the stub's page tables are an image-layout decision
(M-B.6 design D4/D10, stub 6-page identity map), not extend_brk
allocations; the baseline's brk reservation therefore has NO counterpart
in our reserved list, and `reserve_brk` models as a NO-OP
(`_brk_end == _brk_start`). Trigger to revisit: the page-table unit —
when it lands, its reservation semantics (baseline: brk-reserved pgt buf;
ours: stub image layout) must be reconciled explicitly. The baseline's
brk CONTENTS are image-specific (vmlinux layout) — §3.4 class.

**Probe (M-B.8 analysis instrument).** Payload diagnostic gated by a
distinct `ferrinux.probe` cmdline flag (zero effect when absent — the
meminfo/strict regression gates unchanged): prints (i) hdr.setup_data
(zp+0x250 u64) + hdr.hardware_subarch (zp+0x23C u32); (ii) the raw
0x40E/0x413 words (absolute physical — page 0 IS mapped: the stub's
identity map covers [0, 4GiB), M-B.6 D4/D10) + the ebda.c arithmetic
result (bios_start, reserve extent); (iii) the PCI 0:2.0 vendor/device
via 0xCF8/0xCFC. Values recorded in this note's decision block below;
the probe stays in-tree (gated) as a reusable diagnostic (future
custom-loader work uses the same instrument).

**Probe results (2026-12-17, capture `ferrinux-mb8-probe-20261217T045910Z`,
RAN-TO-END).** Instrument: `mb8_probe` (payload, gated by `ferrinux.probe`;
stays in-tree as a reusable diagnostic). Raw values:

```
FERRINUX-PROBE: setup_data=0x00000000 subarch=0
FERRINUX-PROBE: bios_kb=639 ebda_seg=0x9fc0
FERRINUX-PROBE: bios_start=0x0009f000 reserve=[0x0009f000-0xfffff] len_pages=97
FERRINUX-PROBE: pci 0:2.0 vendor=0x8086 device=0x10d3
```

QEMU monitor `info pci` (one-off topology query, same conditions minus
isa-debug-exit): 0:0.0 host bridge 8086:29c0 (Q35 MCH); 0:1.0 VGA
1234:1111 (bochs); **0:2.0 Ethernet 8086:10d3 (the default NIC — e1000
family)**; 0:1f.0 ISA 8086:2918 (ICH9); 0:1f.2 SATA 8086:2922; 0:1f.3
SMBus 8086:2930. No PCIe root ports on bus 0.

Derived facts + decisions:

1. **Flow 1 (setup_data): head = 0 → no-op on QEMU** (as expected; QEMU's
   load path adds no setup_data entries). The walk is LOADER-dependent
   (real code for other loaders) → **decision D1: implement the full walk
   faithfully in the payload** (setup.c:569-607 semantics: per-entry
   `memblock_reserve_kern(pa_data, 16 + data->len)`; SETUP_INDIRECT
   (0x80000000, arch/x86/include/uapi/asm/setup_data.h:22) reserves the
   indirect target when `indirect->type != SETUP_INDIRECT`; failure →
   pr_warn + RETURN (:579-582/:593-596) — the payload's direct
   identity-map reads are infallible, so the early_memremap-failure branch is UNMODELABLE
   (recorded; trigger: the early_ioremap/memory-content unit — same
   class as M-B.7 decision 4). The baseline walk has NO cycle protection
   (loader-trusted) — mirrored faithfully, recorded. Oracle corpus
   covers the list semantics (empty/single/chain/INDIRECT).
2. **Flow 2 (bios): gate OPEN (subarch 0 = X86_SUBARCH_PC,
   bootparam.h:205; quirks set at head64.c:300 — before setup_arch) →
   ACTIVE.** Arithmetic trace (ebda.c:70-92): bios_kb 639 →
   639<<10 = 0x9FC00 > BIOS_START_MAX 0x9f000 → **clamp 0x9F000**;
   ebda = 0x9FC0<<4 = 0x9FC00; pull-down condition `ebda < bios_start`
   FALSE (0x9FC00 > 0x9F000) → no pull-down. Reserve
   **[0x9F000, 0x100000) = 97 pages**. (639-vs-640 is immaterial: both
   clamp to 0x9F000 — 640<<10 = 0xA0000 > 0x9F000.) `set_legacy_features`
   hook: NULL on QEMU native (recorded). memblock_reserve return
   UNCHECKED in the baseline (:97) → payload discards (mirrors).
   **Decision D2: implement verbatim** (gate + reads + arithmetic +
   reserve).
   - **Cross-validation (recorded, zone unit resolves the mechanism)**:
     the reservation span [0x9F000, 0x100000) = pfn [159, 256) = 97
     pages = the golden's "On node 0, zone DMA: 97 pages in unavailable
     ranges" (§3.5). Structural: e820 RAM ends 0x9fc00 (page 159 partial
     → memory page coverage ends pfn 158) while the BIOS reservation
     starts at pfn 159. The 1-page/33-page ranges remain unresolved
     (zone/memmap unit). [RESOLVED in §3.8: pfn 0 = the DMA-zone head
     hole; 33 = the trailing present-section hole.]
   - **Boot visibility: NONE for the Memory: figures** — the reserved∩
     memory page count is unchanged: intersection [0x9F000, 0x9fc00) is
     the partial page 159 (`pfn_down(0x9fc00) = 159 = pfn_up(0x9F000)`
     → 0 pages; `intersect_page_count` semantics verified). The model
     value is reserved-LIST fidelity: future allocations (e.g. the
     top-down free-range walk for initrd relocate) must keep
     [0x9F000, 0x9fc00) out of region A's free part. Regression gate:
     figures MUST NOT move.
3. **Flow 3 (snb): gate FALSE on QEMU** — 0:2.0 exists (default NIC)
   with vendor 0x8086 (matches) but device **0x10d3 ∉ snb_ids
   {0x0102,0x0112,0x0122,0x0106,0x0116,0x0126,0x010a}** →
   `snb_gfx_workaround_needed` returns false (setup.c:712) →
   trim_snb_memory early-returns (:730-731), no reservations.
   `early_pci_allowed` true by default (pci_probe = BIOS|CONF1|CONF2|
   MMCONF, common.c:24-25; the harness cmdline adds no pci= options —
   the pci= parsing domain is recorded, console/pci unit trigger).
   **Decision D3: implement the gate faithfully** (PCI config read via
   0xCF8/0xCFC — the direct.c mechanism; the SNB id list) + the
   bad_pages[] reservation loop for gate-open hardware (5 × PAGE_SIZE
   reservations, warn+continue control flow, :740-746). The two print
   paths (KERN_DEBUG entry :733, KERN_WARNING failure :748-749) are
   RECORDED deviations (no printk infrastructure in the slice — console
   unit trigger; the prints do not affect control flow, the
   reservations are the observable).
4. **Flow 4 (brk): NO-OP — decision D4 recorded** (analysis above: no
   brk mechanism in the slice's flow; the stub page tables are an
   image-layout decision M-B.6 D4/D10; the baseline's brk contents are
   image-specific §3.4; trigger: the page-table unit reconciles
   reservation semantics explicitly).
5. **Implementation positions** (payload reserved-construction, after
   the early_reserve_initrd reservation = the baseline's :821→:823→:825→
   :826 order; within-phase ordering is unobservable — separate-list
   set union, the existing 64K/image order precedent). flags differ
   (setup_data/brk use memblock_reserve_kern = MEMBLOCK_RSRV_KERN;
   bios/snb use plain memblock_reserve) — observationally inert for the
   slice's page counts (§3.5 recorded; the RegionList subset carries no
   flags).

**Implementation plan (after the probe confirms the gating facts).**
Model the four flows in the payload's reservation path at their exact
call-order positions (image/64K/initrd already there; setup_data → bios →
snb after early_reserve_initrd; brk = recorded no-op). Expected
boot-visible effect: the bios overlap pages in the gated `Memory:`
reserved figure (if flow 2 is active — probe decides); flows 1/3/4
expected no-ops (probe verifies). Oracle leg: C-oracle for the four
frozen bodies (ebda.c:56-98 + bios_ebda.h:10-19 inline; setup.c:569-607,
:719-751, :283-292) over a corpus spanning the probe-confirmed QEMU
values + synthetic variations (EBDA sane/bogus/zero, setup_data list
walk, SNB gate open). Boot level: reg + flag-2048 DIFF-PASS (reserved
figure may move by the overlap pages — recorded; format/total/RAMDISK
must not move).

### 3.8 M-B.9 resolved analysis (2026-12-17) — zone/memmap emission unit (Phase 3.1 remainder)

Closes the §6 ledger item "zone-unavailable/Initmem emission not modeled" (the
1/97/33-page ranges unresolved in §3.5). All line numbers verified against the
frozen tree this session (d88db0afb). Scope = the mm_init.c zone cluster + the
e820 `last_pfn` prints + the NUMA fake-node fallback prints (D7). The zonelists
cluster is deferred (D8).

**Frozen call chain (verified).** setup_arch: `e820_add_kernel_range`
(setup.c:1030) → `trim_bios_range` (:1031 — MODELED M-B.5c: first page
RAM→RESERVED :764, `e820__range_remove(BIOS_BEGIN=0xa0000, BIOS_END=0x100000,
RAM)` :771, `e820__update_table` :773; constants uapi/asm/e820.h:73-74) →
`max_pfn = e820__end_of_ram_pfn()` (:1046; re-fetch after MTRR trim
:1050-1051) → `max_low_pfn` (:1069-1072: x86_64 — `max_pfn > 1<<(32-PAGE_SHIFT)`
→ `e820__end_of_low_ram_pfn()`, else `max_pfn`) → `reserve_initrd` (:1185 —
"RAMDISK:" line, MODELED M-B.5c) → `initmem_init` (:1203 → init_64.c:828-831 →
`x86_numa_init`, numa.c:232-247) → `paging_init` (init.c:799-803: X86_64
`if (max_pfn > max_low_pfn) max_low_pfn = max_pfn`). start_kernel:
`mm_core_init_early` (init/main.c:1023 → mm_init.c:2625-2636) →
`free_area_init` (:1761-1850) → per-node `free_area_init_node` (:1656-1688;
`get_pfn_range_for_nid` :1638-1654; "Initmem" print :1671-1673, memoryless
variant :1677; `calculate_node_totalpages` :1675 → :1277-1318) → `sparse_init`
(sparse.c:320) → `memmap_init` (:940-977) → `memmap_init_zone_range` (:915-937)
→ `init_unavailable_range` (:820-836).

**Emission sites + formats (frozen).**

- `last_pfn = %#lx max_arch_pfn = %#lx\n` — e820.c:891-892, printed PER CALL
  of `e820__end_ram_pfn` (:860-894); wrappers :896-904 (`end_of_ram` = limit
  MAX_ARCH_PFN, `end_of_low_ram` = limit 1<<20). Walk: RAM/ACPI entries only
  (:871-873); `start_pfn = addr >> 12`, `end_pfn = (addr+size) >> 12` (:875-876);
  `start >= limit` → skip (:878-879); `end > limit` → `last = limit` + **break**
  (:880-883); else max-update (:884-885); clamp to MAX_ARCH_PFN (:888-889).
  MAX_ARCH_PFN (x86_64) = MAXMEM>>PAGE_SHIFT (e820.c:854); MAXMEM =
  1<<MAX_PHYSMEM_BITS (pgtable_64_types.h:96); MAX_PHYSMEM_BITS =
  pgtable_l5_enabled() ? 52 : 46 (sparsemem.h:30) → 0x400000000 on qemu64 TCG
  (no LA57 — hardware-derived, D10; golden-confirmed ×4 configs).
- `Zone ranges:\n` :1793; `  %-8s ` :1797 (zone_names[] = {"DMA", "DMA32",
  "Normal", "Movable"} — page_alloc.c:246-260 with the HIGHMEM/DEVICE entries
  excluded by config); `empty\n` :1800 / `[mem %#018Lx-%#018Lx]\n` :1802-1806
  (lowest<<12, highest<<12 - 1). Loop :1795-1808 skips ZONE_MOVABLE.
- `Movable zone start for each node\n` :1810 (+ per-node `  Node %d: %#018Lx\n`
  :1813 ONLY when zone_movable_pfn[i] ≠ 0).
- `Early memory node ranges\n` :1818; `  node %3d: [mem %#018Lx-%#018Lx]\n`
  :1820-1822 — RAW for_each_mem_pfn_range walk (no reserved subtraction).
- `Initmem setup node %d [mem %#018Lx-%#018Lx]\n` :1671-1673 (start<<12,
  end<<12 - 1; the `end ? ... : 0` ternary :1673).
- `On node %d, zone %s: %lld pages in unavailable ranges\n` :834-835 — ONLY
  when pgcnt ≠ 0 (:833).
- NUMA fallback: `No NUMA configuration found\n` (arch/x86/mm/numa.c:214-215)
  + `Faking a node at [mem %#018Lx-%#018Lx]\n` (:216-217: args 0,
  PFN_PHYS(max_pfn) - 1) — dummy_numa_init (:212-223).

**Computation model.**

1. **max_pfn/max_low_pfn.** The walk above runs on the TRIMMED table (payload
   MB5A_KERNEL_TABLE post-trim_bios_range = the baseline's :1046 state — the
   payload's e820_add_kernel_range runs in the M-B.5a pipeline, matching
   :1030 < :1031). `mtrr_trim_uncached_memory` (setup.c:1049-1051): recorded
   NO-OP (QEMU/TCG — golden shows a single print for the ≤4G configs). Net on
   x86_64: max_low_pfn = max_pfn (init.c:799-803 override; m4096: 0x7ffdf →
   0x180000). Print count: 1 for max_pfn ≤ 1<<20, 2 above (the :1070 second
   call) — m4096 golden :33/:36 confirms.
2. **Zone limits** (`arch_zone_limits_init`, init.c:999-1011): DMA =
   min(MAX_DMA_PFN = 0x1000, dma.h:74), DMA32 = min(MAX_DMA32_PFN = 0x100000,
   dma.h:77), NORMAL = max_low_pfn — all vs max_low_pfn. (HIGHMEM/DEVICE
   entries config-excluded.)
3. **free_area_init span loop** (:1768-1787): `start_pfn =
   PHYS_PFN(memblock_start_of_DRAM())` (:1770; memblock.c:1966-1969 =
   regions[0].base — post-trim 0x1000 → pfn 1); ASCENDING (`arch_has_descending_
   max_zone_pfns` = IS_ENABLED(CONFIG_ARC) && ... = false, :1723-1726);
   ZONE_MOVABLE skipped (:1778-1779); per zone: `end = max(max_zone_pfn[zone],
   start_pfn)` (:1783); `arch_zone_lowest_possible_pfn[zone] = start_pfn`,
   `arch_zone_highest_possible_pfn[zone] = end` (:1784-1785); `start_pfn = end`
   (:1787).
4. **Node range + zone spans.** `get_pfn_range_for_nid` (:1638-1654: min/max
   over for_each_mem_pfn_range(i, nid); start = 0 if none — the -1UL
   sentinel :1645/:1652-1653). `calculate_node_totalpages` (:1277-1318): per
   zone `spanned = zone_spanned_pages_in_node` (:1207-1234: clamp node range
   to [zone_low, zone_high]; `adjust_zone_range_for_zone_movable` :1132-1155
   NO-OP — zone_movable_pfn[] = 0 because `find_zone_movable_pfns_for_nodes`
   :371 without kernelcore/movablecore/movable_node hits
   `if (!required_kernelcore || ...) goto out` :483-484); `absent =
   zone_absent_pages_in_node` (:1191-1201 → `__absent_pages_in_range` :1161-1175:
   span − Σ|region ∩ span| per nid); `present = spanned − absent`;
   `zone_start_pfn = 0` when spanned = 0 (:1303-1305); `populated_zone` =
   present ≠ 0 (mmzone.h:1711-1714).
5. **memmap walk** (:940-977): `hole_pfn = 0` persists across the WHOLE walk;
   per region (PFN_UP/PFN_DOWN of the RAW memory regions —
   `__next_mem_pfn_range` memblock.c:1446-1473) × populated zone (:949-951):
   clamp to the zone span (:923-924); `start >= end` → return (:926-927) — but
   `zone_id = j` is set regardless (:957-958, caller loop); else
   `init_unavailable_range(hole, start, zone_id, nid)` when `hole < start`
   (:933-935); `hole = end` (:937). Trailing (:968-976): `end = round_up(last
   end, PAGES_PER_SECTION = 0x8000)` (mmzone.h:1962 + sparsemem.h:28
   SECTION_SIZE_BITS = 27); `hole < end` → `init_unavailable_range(hole, end,
   zone_id, nid)` (:975-976). `memmap_init_range` (:929-931) = struct-page
   writes — recorded unmodeled (D9).
6. **Section validity** (the init_unavailable_range counter, :827-833):
   `for_each_valid_pfn` (mmzone.h:2340-2343; `first_valid_pfn` :2295-2317;
   `next_valid_pfn` :2319-2337) counts ONLY pfns whose SPARSEMEM section is
   present AND valid. Present ⟺ intersects memblock.memory (`memblocks_present`,
   sparse.c:199-215: for_each_mem_pfn_range → memory_present). After
   `sparse_init`, EVERY present section has a mem_map and is SECTION_IS_EARLY
   (`sparse_init_nid` :282-318 → `sparse_init_early_section` :249-256 with
   SECTION_IS_EARLY) → `early_section` (:2137-2140) short-circuits the
   subsection check in first_valid_pfn (:2304) → **effective model: pfn valid
   ⟺ its section (pfn >> 15) intersects memblock.memory**;
   `__highest_present_section_nr` caps the ascending section walk (:2300).
   VMEMMAP=y does not gate the count (the early short-circuit precedes any
   PAGE_SUBSECTION_MASK logic) — recorded.
7. **Region nid.** `memblock_add` passes MAX_NUMNODES (memblock.c:758); the
   NUMA flow reassigns: initmem_init → x86_numa_init (numa.c:232-247):
   ACPI_NUMA=y attempt fails (q35 has no SRAT) → AMD_NUMA=y attempt fails
   (non-AMD) → of_numa_init skipped (ACPI enabled) → `dummy_numa_init`
   (:212-223: prints + node_set(0) + memblk [0, PFN_PHYS(max_pfn))) →
   `numa_register_meminfo` assigns nid 0 per memblk (numa_memblks.c:405-409;
   also :353-358) — comment numa.c:138-139: "get_pfn_range_for_nid() depends
   on memblock_set_node() having already happened". Golden "node   0:" lines ×4
   configs confirm. The !NUMA shortcut (init_64.c:822-826) is NOT our config —
   recorded. `numa_register_nodes` (numa.c:126-152) then validates coverage
   (:130 — passes, memory has nid 0; golden shows no "no nodes coverage"
   pr_err) and allocates NODE_DATA (:141-146 — print unmodeled, D7).

**KEY INSIGHT (the m4096 trap, resolved).** `init_unavailable_range` counts via
`for_each_valid_pfn` — SECTION-granular validity, NOT raw range length. The
m4096 hole [0x7ffdf, 0x100000) counts only the section-15 part [0x7ffdf,
0x80000) = 33 pages; sections 16-31 (the 2G-4G PCI gap — no memblock.memory)
are absent → skipped by the section walk. Hole ATTRIBUTION follows the region
walk: the same [0x7ffdf, 0x80000) trailing hole attributes to **DMA32** in
m2048/m256/m512 (the trailing print, zone_id = DMA32 from the last region's
last populated zone) but to **Normal** in m4096 (region 3's NORMAL pass sees
hole < start; the trailing round_up(0x180000, 0x8000) = 0x180000 → nothing).
An earlier reading (raw range length) predicted 524321 for m4096 — the golden
(33) falsified it; the section model reconciles ALL FOUR configs exactly.

**Per-config hand derivations (all cross-checked against the goldens).**

- **m256**: last_pfn 0xffdf (1 print; golden :32). max_low = 0xffdf. Zones:
  DMA [1, 0x1000) / DMA32 [0x1000, 0xffdf) / Normal empty. Ranges:
  [0x1000-0x9efff] + [0x100000-0xffdefff]. Initmem [0x1000-0xffdefff].
  Walk: DMA 1 (pfn 0 — section 0 present) + DMA 97 ([0x9f, 0x100) hole,
  section 0) + DMA32 33 (trailing [0xffdf, 0x10000), section 1). Faking
  [0x0-0xffdefff] (golden :55).
- **m512**: last_pfn 0x1ffdf (:32). Same pattern; DMA32 [0x100000-0x1ffdefff];
  trailing [0x1ffdf, 0x20000) = 33 (section 3). Faking [0x0-0x1ffdefff] (:55).
- **m2048**: last_pfn 0x7ffdf. DMA32 [0x100000-0x7ffdefff]; Initmem
  [0x1000-0x7ffdefff]; DMA 1 + DMA 97 + DMA32 33 (trailing [0x7ffdf, 0x80000),
  section 15). Golden :81-92. Faking [0x0-0x7ffdefff] (:55).
- **m4096**: TWO prints — 0x180000 (limit MAX_ARCH_PFN; golden :33) then
  0x7ffdf (limit 1<<20, setup.c:1070; :36); max_low 0x7ffdf → overridden to
  0x180000 (init.c:801). Zones: DMA [1, 0x1000) / DMA32 [0x1000, 0x100000) /
  Normal [0x100000, 0x180000) (golden :86-87). THREE node ranges (+ [0x100000000-
  0x17fffffff], golden :90-92). Initmem [0x1000-0x17fffffff] (:93). Walk:
  DMA 1 (region 1) + DMA 97 (region 2's DMA pass) + Normal 33 (region 3's
  NORMAL pass: hole [0x7ffdf, 0x100000) → only section 15 counts; :96).
  Trailing: round_up(0x180000, 0x8000) = 0x180000 → none. Faking
  [0x0-0x17fffffff] (:57).

**Decisions.**

- **D6 — gating + positions.** All new emission gated by `ferrinux.meminfo`
  (the existing RAMDISK/Memory: gate). Payload order = baseline timestamp
  order (golden-verified): last_pfn prints AFTER trim_bios_range, BEFORE
  RAMDISK (setup.c :1031→:1046→:1069→:1185; golden 0.0037/0.0061 < 0.0189);
  NUMA fake-node lines AFTER RAMDISK (initmem_init :1203 > reserve_initrd
  :1185; golden 0.0245 > 0.0189); zone cluster between RAMDISK and Memory:
  (mm_core_init_early runs in start_kernel, after setup_arch; golden 0.037 <
  0.626). New ConsoleOut formatters needed: `%#018Lx` ("0x" + 16 zero-padded
  hex digits), `%#lx` ("0x" + minimal digits), `%3d`, `%-8s`, `%d`, `%lld`.
- **D7 — NUMA fallback prints INCLUDED** (deterministic: "Faking" derives
  from max_pfn, already modeled; the q35/no-SRAT → dummy path is golden-
  confirmed ×4 configs — the same hardware-derived-fact class as M-B.8 D2's
  subarch gate). `NODE_DATA(0) allocated` (mm/numa.c:25-26 via
  numa_register_nodes arch/x86/mm/numa.c:145 ← initmem_init) recorded
  UNMODELED — the pgdat memblock allocation ADDRESS is allocation-state-
  specific (§3.4 image-specific class; trigger: the memmap/alloc unit). The
  rest of the window (ACPI table reservations, PM-Timer/LAPIC/IOAPIC, CPU
  topo, PM nosave, PCI-gap, clocksource lines — golden :50-80) = other-
  subsystem triggers, recorded.
- **D8 — zonelists cluster DEFERRED**: `Fallback order for Node %d: `
  (page_alloc.c:6020), `Built %u zonelists, mobility grouping %s.  Total
  pages: %ld` (:6201), `Policy zone: %s` (:6206) — `build_all_zonelists_init`
  (:6145-6149) runs later in start_kernel (golden :99-101; m4096 "Policy
  zone: Normal" :106 vs m2048 "Policy zone: DMA32" :101 — recorded for that
  unit). Trigger: the zonelist unit (Phase 3.2).
- **D9 — recorded unmodeled**: struct-page writes (`__init_single_page` +
  `__SetPageReserved` :828-829 — memmap unit; no print); `pr_debug "On node %d
  totalpages: %lu"` (:1317 — KERN_DEBUG, invisible in golden);
  `hugetlb_cma_reserve`/`hugetlb_bootmem_alloc` (mm_init.c:2631-2632 — no
  slice-config prints); `kho_memory_init_early` (:2627); the memoryless-node
  branch (:1677 — unreachable in corpus; STILL modeled faithfully as a
  branch); per-node Movable lines (zone_movable_pfn[] = 0 in corpus — the
  kernelcore/movablecore boot-param domain recorded, out of corpus);
  `mminit_verify_pageflags_layout`/`setup_nr_node_ids`/`set_pageblock_order`
  (:1825-1827 — no prints); `free_area_init_core` (:1535-1559 — no prints).
- **D10 — MAX_ARCH_PFN = 0x400000000** as a hardware-derived constant
  (non-L5 qemu64; MAX_PHYSMEM_BITS = 46; golden-confirmed ×4). The L5 path
  (52 bits) recorded unreachable in the harness.

**Sub-unit plan.** M-B.9a = this design note. M-B.9b = payload implementation
(e820 end_ram_pfn walk + zone model + section-validity counter + NUMA lines;
boot verification across the 4 configs + reg-unchanged; a comparison-tool leg
for the zone cluster). M-B.9c = C-oracle differential (frozen fragments:
arch_zone_limits_init init.c:999-1011, get_pfn_range_for_nid :1638-1654,
zone_spanned/absent_pages_in_node :1191-1234, __absent_pages_in_range
:1161-1175, memmap_init + memmap_init_zone_range + init_unavailable_range
:821-977, __next_mem_pfn_range memblock.c:1446-1473, e820__end_ram_pfn
e820.c:860-894, first/next_valid_pfn mmzone.h:2295-2343; harness copies of
the free_area_init loop :1761-1850 + zone struct + zone_names + the section
walk; corpus = the 4 configs + edges: >4G layouts, multi-region, section-
boundary holes, the m4096 attribution trap).

### 3.9 M-B.10 resolved analysis (2026-12-17) — zonelist emission unit (Phase 3.2 first unit)

**Trigger.** D8 (§3.8) deferred the zonelists cluster to "the zonelist
unit (Phase 3.2)". Phase 3.1 closed at M-B.9c. PLAN §4 dependency item 2
(interrupts/timers) needs the M-B.5d IDT bridge, which itself waits for
"the first exception-safe unit" (M-B.5d decision) — the zonelist unit is
the dependency-ready next one: it builds directly on the M-B.9 zone
model, and its golden lines are identified and hand-derivable.

**Golden window** (all four configs; CRLF-terminated, `[timestamp] `
prefixed — the M-B.3 console protocol):

| config | lines | Fallback | Built ... Total pages | Policy zone |
|--------|-------|----------|----------------------|-------------|
| m2048  | :99-102  | `Fallback order for Node 0: 0 ` | 524157  | DMA32 |
| m256   | :99-102  | (same)   | 65405   | DMA32 |
| m512   | :99-102  | (same)   | 130941  | DMA32 |
| m4096  | :104-107 | (same)   | 1048445 | Normal |

Line 4 of the window = `mem auto-init: stack:all(zero), heap alloc:off,
heap free:off` (report_meminit — adjacent emission, same mm_core_init
window; golden-confirmed ×4). The Fallback line's trailing space is real
(pr_cont("%d ") then pr_cont("\n") — byte-verified `0 ^M$` ×4). "Built"
has TWO spaces after "grouping %s." (:6201 format).

**Frozen call chain** (all citations line-verified against the frozen
tree v7.3.9 / `d88db0afbbce` on 2026-12-17):

1. init/main.c:1062 `mm_core_init()` → mm/mm_init.c:2641-2680:
   arch_mm_preinit, init_zero_page_pfn, BUILD_BUG_ON(MAX_ZONELISTS > 2),
   **build_all_zonelists(NULL) :2648**, page_alloc_init_cpuhp,
   alloc_tag_sec_init, page_ext_init_flatmem,
   mem_debugging_and_hardening_init, kfence_alloc_pool_and_metadata,
   **report_meminit() :2658**, kmsan_init_shadow, stack_depot_early_init,
   kho_memory_init, memblock_free_all :2668, mem_init, kmem_cache_init
   (SLUB print). Position anchors: mm_core_init_early (main.c:1023 →
   mm_init.c:2625-2637: free_area_init + sparse_init + memmap_init = the
   M-B.9 zone cluster) runs EARLIER; vfs_caches_init_early (main.c:1059:
   Dentry/Inode-cache prints, golden :97-98) is between; the four window
   prints are adjacent in the golden (Policy zone :101 → mem auto-init
   :102 — the intermediate inits emit nothing in the slice config);
   Memory: comes from page_alloc_init_late → mem_init_print_info
   (mm_init.c:2239-2267, :2267) — golden :152 (0.626s).
2. `build_all_zonelists` (page_alloc.c:6177-6208): system_state ==
   SYSTEM_BOOTING (enum kernel.h:180-181; static-init 0 — init/main.c:134;
   first assignment SYSTEM_SCHEDULING at :735 inside kernel_init, much
   later) → `build_all_zonelists_init` (:6144-6169):
   - `__build_all_zonelists(NULL)` (:6085-6141): write_seqlock_irqsave +
     printk_deferred_enter (no prints); memset node_load (CONFIG_NUMA);
     self == NULL → for_each_node(nid) → build_zonelists(NODE_DATA(nid))
     — ONE node: dummy NUMA (M-B.9 D7 flow: dummy_numa_init
     arch/x86/mm/numa.c:212-221 → numa_register_nodes :126-153 →
     alloc_node_data + node_set_online(0)). HAVE_MEMORYLESS_NODES not set
     in the reference config → the set_cpu_numa_mem loop (:6127-6136)
     compiles out.
   - `build_zonelists` (CONFIG_NUMA variant :5992-6024; the !NUMA twin
     :6048 is dead): local_node = pgdat->node_id = 0.
     `find_next_best_node(0, &used_mask)` (:5904-5948): FIRST-IF path
     (:5917-5921) — node 0 unset in the mask + N_MEMORY → returns 0
     immediately; the distance/penalty loop never runs (so
     PENALTY_FOR_NODE_WITH_CPUS = 1, topology.h:75-77, and node_load are
     irrelevant). node == prev_node → node_distance equality → NO
     node_load increment (:6008-6010). node_order[0] = 0, nr_nodes = 1.
     Second call: node 0 in mask → for_each_node_state finds nothing →
     NUMA_NO_NODE (-1) → while-loop ends. **node_order = [0] for ANY
     single-node config** (memory-size invariant).
   - `build_zonelists_in_node_order` (:5957-5973) →
     `build_zonerefs_node(NODE_DATA(0), zonerefs)` (:5839-5855): do-while
     zone_type-- from MAX_NR_ZONES-1 = 3 down to 0 (DMA processed at 0,
     then while(0) exits); populated zones → zoneref (DESCENDING order)
     + `check_highest_zone(zone_type)` (:5850 → mempolicy.h:153-158:
     `k > policy_zone && k != ZONE_MOVABLE` → policy_zone = k). Sentinel
     zoneref zone = NULL, zone_idx = 0 (:5971-5972).
   - `build_thisnode_zonelists` (:5980-5989): ZONELIST_NOFALLBACK = the
     same node's zones — state only, no print.
   - **print 1** (:6020-6023): pr_info("Fallback order for Node %d: ", 0)
     + pr_cont("%d ", node_order[0]) + pr_cont("\n") →
     `Fallback order for Node 0: 0 ` + CRLF — identical ×4.
   - per_cpu_pages_init boot_pageset loop (:6157-6158) state-only;
     `mminit_verify_zonelist` (:6167 → mm_init.c:75-108):
     mminit_loglevel = 0 (zero-init __meminitdata, mm_init.c:72) <
     MMINIT_VERIFY = 1 (enum mminit_level mm_init.h:75-79) → early
     return, SILENT (golden: 0 "mminit::" occurrences);
     cpuset_init_current_mems_allowed state-only.
3. `vm_total_pages = nr_free_zone_pages(gfp_zone(GFP_HIGHUSER_MOVABLE))`
   (:6188):
   - `gfp_zone` (gfp.h:134-142) table lookup over the zone-bits of
     GFP_HIGHUSER_MOVABLE (= GFP_USER|__GFP_HIGHMEM|__GFP_MOVABLE →
     ___GFP_HIGHMEM|___GFP_MOVABLE = 0xa): GFP_ZONE_TABLE entry 0xa =
     **ZONE_MOVABLE** (gfp.h:106-116 — "Movable is valid only if HIGHMEM
     is set too"; allowed: not in GFP_ZONE_BAD). offset = 3 ≥ every zone
     idx (MAX_NR_ZONES = 4) → the iteration covers ALL populated zones.
   - zonelist = node_zonelist(numa_node_id(), GFP_KERNEL):
     CONFIG_USE_PERCPU_NUMA_NODE_ID=y → raw_cpu_read(numa_node)
     (topology.h:83-87); boot-cpu numa_node = early_cpu_to_node(0) = 0
     (cpu/common.c:2483 set_numa_node; q35 no SRAT → early default 0) →
     node 0 ZONELIST_FALLBACK.
   - `for_each_zone_zonelist(zone, z, zlist, 3, NULL)` (mmzone.h:1897-
     1902; first_zones_zonelist :1877-1883 → __next_zones_zonelist
     mmzone.c:58-74: nodes == NULL → skip zonerefs with zone_idx > 3;
     the sentinel idx 0 stops iteration) → visits every populated zone of
     node 0 in zonelist (descending) order.
   - Per zone (:5806-5812): size = zone_managed_pages(zone); high =
     high_wmark_pages(zone) = _watermark[WMARK_HIGH]; if size > high:
     sum += size - high.
   - **managed = present**: zone_init_internals (mm_init.c:1345-1353)
     sets managed_pages = remaining_pages, called at :1551 with
     zone->present_pages (free_area_init_core);
     CONFIG_DEFERRED_STRUCT_PAGE_INIT not set; NOTHING changes managed
     between free_area_init (mm_core_init_early) and build_all_zonelists
     (memblock_free_all runs LATER, mm_init.c:2668).
   - **high = 0**: pgdat zeroed twice — alloc_node_data's explicit
     memset(NODE_DATA(nid), 0, sizeof(pg_data_t)) (mm/numa.c:31) +
     memblock_alloc_try_nid zeroing contract (memblock.c:1846 comment);
     __setup_per_zone_wmarks (page_alloc.c:6711-6772) is the ONLY writer
     of _watermark[] and runs via init_per_zone_wmark_min =
     **postcore_initcall** (:6838-6855) — AFTER mm_core_init. (The
     min_free_kbytes/watermark_scale_factor arithmetic is 0 × anything.)
   - ⇒ **vm_total_pages = Σ present_pages(populated zones)** — sourced
     from the M-B.9c corpus Z records: m256 3998+61407 = 65405 ✓;
     m512 3998+126943 = 130941 ✓; m2048 3998+520159 = 524157 ✓;
     m4096 3998+520159+524288 = 1048445 ✓ — ALL FOUR golden values
     reproduce exactly (the §3.8 spanned/absent/present model is the
     single source).
4. Mobility gate (:6196-6199): `vm_total_pages < pageblock_nr_pages *
   MIGRATE_TYPES` = (1 << 9) * 4 = **2048**: pageblock_order =
   MIN_T(unsigned int, HUGETLB_PAGE_ORDER, PAGE_BLOCK_MAX_ORDER)
   (pageblock-flags.h:60 — CONFIG_HUGETLB_PAGE=y,
   HUGETLB_PAGE_SIZE_VARIABLE not set; HUGETLB_PAGE_ORDER =
   HPAGE_SHIFT - PAGE_SHIFT = 21 - 12 = 9, page_types.h:20-23;
   PAGE_BLOCK_MAX_ORDER = CONFIG_PAGE_BLOCK_MAX_ORDER = 10, mmzone.h:42-
   45); MIGRATE_TYPES = 4 (mmzone.h:118-143: UNMOVABLE/MOVABLE/
   RECLAIMABLE/HIGHATOMIC = PCPTYPES = 3; CONFIG_CMA not set → no
   MIGRATE_CMA; CONFIG_MEMORY_ISOLATION not set → no MIGRATE_ISOLATE).
   All four configs ≥ 65405 ≥ 2048 → page_group_by_mobility_disabled = 0.
   - **print 2** (:6201-6203): "Built %u zonelists, mobility grouping
     %s.  Total pages: %ld\n" — nr_online_nodes = 1 (node_set_online →
     nr_online_nodes = num_node_state(N_ONLINE), nodemask.h:449-453;
     variable decl :100-107 under CONFIG_NUMA + MAX_NUMNODES > 1);
     str_off_on(0) = str_on_off(!(0)) = "on" (string_choices.h:57-60).
5. **print 3** (:6205-6206, #ifdef CONFIG_NUMA = y): "Policy zone: %s\n"
   zone_names[policy_zone]: policy_zone init 0 (mempolicy.c:134);
   check_highest_zone via build_zonerefs_node — m256/m512/m2048
   populated {DMA(0), DMA32(1)} → policy_zone = 1 = **DMA32**; m4096
   populated {DMA, DMA32, Normal(2)} → 2 = **Normal**. zone_names =
   page_alloc.c:246-260 (config-excluded entries dropped — the M-B.9
   corpus ZONE_NAMES).
6. `report_meminit` (mm_init.c:2658 → :2532-2548) — **print 4**:
   stack = "all(zero)" (CONFIG_INIT_STACK_ALL_ZERO=y, :2538-2539);
   heap alloc = want_init_on_alloc(GFP_KERNEL): static key init_on_alloc
   = MAYBE(CONFIG_INIT_ON_ALLOC_DEFAULT_ON) not set → false → "off"
   (mm.h:5011-5016); heap free = want_init_on_free(): MAYBE(CONFIG_INIT_
   ON_FREE_DEFAULT_ON) not set → "off" (mm.h:5020-5024). The init_on_alloc=
   /init_on_free= boot-param domain is absent from the append strings
   (recorded). The second pr_info (:2547 "clearing system memory may
   take some time...") is gated want_init_on_free() = false → NOT
   emitted.

**Decisions.**

- **D11 — scope**: the FOUR window prints (zonelists trio + mem
  auto-init). Everything else in mm_core_init recorded unmodeled with
  triggers: page_alloc_init_cpuhp/alloc_tag_sec_init/page_ext_init_flatmem/
  mem_debugging_and_hardening_init/kfence_alloc_pool_and_metadata (emit
  NOTHING between Policy zone and mem auto-init in the golden — adjacent
  lines :101→:102 — but may under other configs); SLUB (kmem_cache_init
  — slab unit); memblock_free_all/mem_init (buddy unit); rcu/preempt/scheduler
  lines (their units). The Movable-zone populated domain (kernelcore/
  movablecore boot params — §3.8 D9) stays recorded; see D14 for the
  synthetic oracle-level coverage of the check_highest_zone guard.
- **D12 — gating**: the same `ferrinux.meminfo` gate as D6 (payload-side
  slice-scope choice — the baseline prints these unconditionally). reg
  mode = protocol subset unchanged (zero-emission gate intact); flag mode
  = checker comparison.
- **D13 — positions**: AFTER the zone cluster, BEFORE Memory: (golden
  order: zone cluster < zonelists trio < mem auto-init < Memory:; the
  in-between baseline prints setup_percpu/percpu/Kernel command line/
  printk log buffer/Dentry/Inode-cache = other subsystems, not emitted by
  the payload — relative order of emitted lines preserved). Within the
  window: Fallback → Built → Policy zone → mem auto-init (golden ×4).
- **D14 — oracle plan (M-B.10c)**: frozen fragments build_zonerefs_node
  + check_highest_zone (harness copy of the inline), find_next_best_node
  + build_zonelists (CONFIG_NUMA variant), build_zonelists_in_node_order,
  build_thisnode_zonelists, nr_free_zone_pages (harness copy — the
  zonelist iterator is header-only), build_all_zonelists (:6177-6208
  harness copy), report_meminit strings (config constants); the gfp table
  as a frozen-text harness copy (gfp.h:106-116) + a generator-time
  assertion that entry 0xa == ZONE_MOVABLE. Corpus: reuse the zone-memmap
  scenarios S1-S4 (the four golden configs — the present-page sources are
  the SAME Z records) + S7 (above-4G: DMA/DMA32 empty → Normal-only sum)
  + NEW edges: (a) tiny memory → vm_total < 2048 → "mobility grouping
  off" (the :6196-6199 true branch); (b) boundary vm_total == 2048 →
  strict `<` → "on"; (c) synthetic Movable-populated zone → the
  check_highest_zone k != ZONE_MOVABLE guard + zoneref inclusion.
  IMPLEMENTED (M-B.10c): (a) = S11 edge-tiny-mem-mobility-off, (b) =
  S12 edge-boundary-2048 (both pure kernel-domain scenarios); (c) =
  the G records — check_highest_zone invoked DIRECTLY on each
  scenario's final policy_zone (dump "G <k> <policy_after>" ×3 per
  scenario). DEVIATIONS from the plan, recorded: (1) check_highest_
  zone was planned as a harness copy — it was extracted as a FROZEN
  fragment instead (mempolicy.h:153-158 — stricter than planned);
  (2) the synthetic Movable-populated SCENARIO was rejected —
  injecting Movable presence into the shared flow would corrupt the
  zone-memmap dump half (the memmap walk's zone_id persistence + the
  trailing attribution would change — D9 kernelcore domain); the
  guard is exercised at fragment level instead, with per-scenario
  policy differentiation (G 3 1 ×7 / G 3 2 ×3 / G 3 0 ×2 across the
  12). Multi-node/SRAT layouts recorded out-of-corpus (M-B.9c
  precedent).
- **D15 — recorded unmodeled**: the NODE_DATA(0) allocated print
  (§3.8 D7 — allocation-address class, trigger: memmap/alloc unit);
  node_load/node_distance state (no print); zoneref CONTENT beyond the
  populated count ("Built %u" counts NODES, not zonerefs);
  per_cpu_pages_init/mminit_verify_zonelist/cpuset state; the report_meminit
  second pr_info (gated off); boot-param domains (init_on_alloc=,
  init_on_free=, min_free_kbytes=, watermark_scale_factor=, mminit=);
  the memory-hotplug rebuild path (build_all_zonelists else-branch
  :6183-6185 — SYSTEM_BOOTING-false domain); MAX_ZONELISTS > 2 BUILD_BUG_ON
  (state).

**Sub-unit plan.** M-B.10a = this design note. M-B.10b = payload
implementation (mb10_* emission unit: the window trio + mem auto-init;
comparison-tool leg — extend check_zonemap.py with a zonelist pattern
group or add check_zonelist.py, decided at implementation; boot matrix
reg ×4 zero-emission + flag ×4 checker DIFF-PASS + strict protocol
subset). M-B.10c = C-oracle differential (D14 corpus).

### 3.10 M-B.11 resolved analysis (2026-12-17) — buddy allocator unit (Phase 3.2)

**Trigger.** PLAN §4 item 1 remainder: boot/memory-map (Phase 3.1,
closed at M-B.9c) → **buddy** → page tables/VM. Working skeleton:
`docs/design/buddy-skeleton-notes.md` (the free path was mapped there;
this note supersedes it and corrects one claim — D18).

**Verifiability (D17).** The buddy unit has NO direct golden print:
memblock_free_all + the allocator machinery emit nothing until a
consumer unit (the SLUB print — kmem_cache_init, golden :079371+ — is
the first buddy-observable line; it belongs to the slab unit). The
M-B.9/M-B.10 emission pattern does NOT apply. Differential evidence
class = C-oracle (free-list state + allocation sequences over scenario
corpora — the M-B.9c/M-B.10c pattern) + the consumer units' boot
DIFF-PASSes later. Recorded honestly per AGENTS.md (finite differential
evidence; no completion claim from build/boot alone).

**Frozen chain — boot free path** (all cites line-verified against the
frozen tree 2026-12-17; chain = mm_core_init mm_init.c:2668 →):

1. `memblock_free_all` (memblock.c:2492-2503):
   - `free_unused_memmap()` (memblock.c:2280-2323) — **NO-OP**: the
     early return `if (!IS_ENABLED(CONFIG_HAVE_ARCH_PFN_VALID) ||
     IS_ENABLED(CONFIG_SPARSEMEM_VMEMMAP)) return;` — SPARSEMEM_VMEMMAP
     = y (the generator IS_ENABLED-assertion pattern covers extraction).
   - `reset_all_zones_managed_pages()` (memblock.c:2477-2489 →
     reset_node_managed_pages :2469-2475): managed_pages = 0 per online
     pgdat zone, ONCE (reset_managed_pages_done latch). TIMING FACT:
     runs AFTER build_all_zonelists (mm_init.c:2648 < :2668) — the
     §3.9 step-3 model (managed = present at window time) stands; the
     restore happens per freed range (step 5, "memblock adjusts
     totalram_pages() manually").
   - `memblock_clear_kho_scratch_only()` — KHO (§3.8 D9 recorded).
   - `pages = free_low_memory_core_early()` (memblock.c:2446-2465):
     memblock_clear_hotplug(0, -1) + memmap_init_reserved_pages() +
     `for_each_free_mem_range(i, NUMA_NO_NODE, MEMBLOCK_NONE, &start,
     &end, NULL)` → `count += __free_memory_core(start, end)` — the
     walk covers the NON-RESERVED memblock.memory ranges (the payload's
     RegionList memory model minus the reserved list — M-B.7/M-B.8
     established both sides).
   - `totalram_pages_add(pages)`.
2. `__free_memory_core` (memblock.c:2355-2370): start_pfn = PFN_UP,
   end_pfn = PFN_DOWN; `if (!IS_ENABLED(CONFIG_HIGHMEM) && end_pfn >
   max_low_pfn) end_pfn = max_low_pfn;` — HIGHMEM unset → the clamp is
   LIVE; start >= end → 0; `__free_pages_memory(start_pfn, end_pfn)`;
   return end_pfn - start_pfn.
3. `__free_pages_memory` (memblock.c:2329-2350) — the chunk
   decomposition: while start < end: `order = min_t(int, MAX_PAGE_ORDER,
   __ffs(start))` (start == 0 → MAX_PAGE_ORDER — the frozen __ffs(0)
   comment); shrink while `start + (1UL << order) > end`;
   `memblock_free_pages(start, order)`; start += 1 << order.
   MAX_PAGE_ORDER = 10 (mmzone.h:31 — ARCH_FORCE_MAX_ORDER unset) →
   chunks ≤ 1024 pages, largest-aligned.
4. `memblock_free_pages` (mm_init.c:2409-2425): DEFERRED_STRUCT_PAGE_INIT
   branch dead (unset); `kmsan_memblock_free_pages` — KMSAN unset → the
   stub returns true (verify the stub shape at M-B.11b);
   `__free_pages_core(page, order, MEMINIT_EARLY)`.
5. `__free_pages_core` (meminit_context overload — page_alloc.c:1617-
   1665): nr_pages = 1 << order; MEMINIT_HOTPLUG branch dead
   (MEMORY_HOTPLUG unset); EARLY branch: per page `__ClearPageReserved`
   + `set_page_count(p, 0)`; then `atomic_long_add(nr_pages, &page_zone
   (page)->managed_pages)` (the managed RESTORE); `clear_page_tag_ref`
   (MEMCG unset stub); `page_contains_unaccepted` (UNACCEPTED_MEMORY
   unset → false — verify at M-B.11b); finally `__free_pages_ok(page,
   order, FPI_TO_TAIL)` (:1665 — "Bypass PCP and place fresh pages
   right to the tail").
6. `__free_pages_ok` (page_alloc.c:1608-1616): `if
   (__free_pages_prepare(page, order, fpi_flags)) free_one_page(...)`.
7. `__free_pages_prepare` (page_alloc.c:1331-1476): the bad-page/range
   checks — for BOOT-fresh pages every bad-state branch is cold
   (PageTail/HWPoison/compound/mlocked — no such pages exist pre-
   consumer; `is_check_pages_enabled()` static key OFF — no check_pages
   = param, §3.8 D9 family; memcg_kmem_online false). Boots pass →
   true. (The full check machinery is recorded — consumer-era pages
   may trip it later; trigger: the slab unit.)
8. `free_one_page` (page_alloc.c:1569-1605): the FPI_NOLOCK trylock
   branch — boot frees carry FPI_TO_TAIL (not NOLOCK) → the lock
   branch; the trylock_free_pages llist drain (boot: empty);
   `split_large_buddy(zone, page, pfn, order, fpi_flags)` (:1601).
9. `split_large_buddy` (page_alloc.c:1537-1556): VM_WARN alignment +
   !PageBuddy (caller discipline); **`if (order > pageblock_order)
   order = pageblock_order;`** — chunks split into pageblock-sized (9)
   pieces; do { mt = get_pfnblock_migratetype(page, pfn);
   `__free_one_page(page, pfn, zone, order, mt, fpi)`; pfn += 1 <<
   order; until end }.
10. `__free_one_page` (page_alloc.c:953-1035) — THE insert+coalesce
    core: `account_freepages(zone, 1 << order, migratetype)` (vmstat);
    while (order < MAX_PAGE_ORDER): `compaction_capture(capc, ...)` —
    COMPACTION=y BUT the capture requires an active capture control
    (task_capc(zone) — kcompactd; boot: inactive → false; verify at
    M-B.11b); `find_buddy_page_pfn` (page_alloc.h:201-215:
    __find_buddy_pfn = pfn ^ (1 << order); page_is_buddy validates
    buddy flag + order + zone); no buddy → done_merging; order >= 9
    merge guard (migratetype_is_mergeable — CMA/HIGHATOMIC families;
    [M-B.11b REFINEMENT: boot pageblocks in memory∩zone are MOVABLE —
    the memmap walk (init_pageblock_migratetype, mm_core_init_early,
    mobility flag 0) sets them; M == M → mergeable path];
    `page_is_guard` —
    DEBUG_PAGEALLOC unset → false; `__del_page_from_free_list`
    (:857-876: page_reported false — PAGE_REPORTING unset; list_del +
    __ClearPageBuddy + private 0 + nr_free--); `change_pageblock_range`
    only when buddy_mt != migratetype ([M-B.11b REFINEMENT: never
    fires at boot — NOT "all UNMOVABLE" (the memory∩zone pageblocks
    are MOVABLE, above); the never-fires mechanism is the buddy-pair
    argument: a freed o9-aligned piece's pageblock is always MOVABLE
    and a PageBuddy o9 buddy's pageblock start is MOVABLE too → the
    mismatch never arises — tools/oracle/buddy-free/README.md]);
    `combined_pfn = buddy_pfn & pfn` (the classic merge);
    order++. done_merging: `set_buddy_order(page, order)`; to_tail:
    FPI_TO_TAIL → **true** (shuffle off — mm/shuffle.h:50-53 is_shuffle_
    order false / shuffle_pick_tail false); `__add_to_free_list`
    (:807-826: list_add_tail + nr_free++ + NR_FREE_PAGES_BLOCKS when
    order >= 9 && !isolate); `page_reporting_notify_free` stub.
11. Initial state: `zone_init_free_lists` (mm_init.c: lists INIT +
    nr_free = 0; UNACCEPTED_MEMORY unset → no unaccepted list) via
    `init_currently_empty_zone` (mm_init.c:1373-1392 ← free_area_init_
    core :1557 — the spanned != 0 branch); `zone->initialized = 1`.
    Pageblock flags: SPARSEMEM → per-section (setup_usemap stub,
    mm_init.c:1428-1430); INITIAL migratetype = MIGRATE_UNMOVABLE
    (zeroed flags). [M-B.11b REFINEMENT: "nothing sets mt pre-consumer"
    is WRONG — the memmap walk (memmap_init_range →
    init_pageblock_migratetype, mm_init.c:847-913 / page_alloc.c:548-
    572; mm_core_init_early — init/main.c:1023 < the :1062 zonelist
    window) writes MIGRATE_MOVABLE at the pageblock-aligned pfns of
    the zone∩memory ranges (the mobility flag is 0 during the walk —
    init_pageblock_migratetype keeps MIGRATE_MOVABLE); build_all_
    zonelists (:1062) then sets the flag per the vm_total gate. The
    CMA/movablezone/HIGHATOMIC claims stand (those are the only OTHER
    mt writers).]

**Frozen chain — allocation path** (core mapped; slowpath subsystems
recorded — D20):

- Entry: `__alloc_pages_noprof` (:5556-5565) →
  `__alloc_frozen_pages_noprof` (:5466-5554): WARN_ON flag check;
  `alloc_order_allowed` (:5413 — skeleton); ALLOC_NOLOCK handling
  (boot callers: no); gfp_allowed_mask; current_gfp_context;
  `prepare_alloc_pages` (ac: preferred_zoneref/highest_zoneidx/nodemask
  /migratetype); first-pass `alloc_flags_nofragment`;
  `alloc_flags_nonblocking & ALLOC_HIGHATOMIC`;
  `get_page_from_freelist` (fast path); check_retry_zonelist (concurrent
  rebuild cookie — single-threaded boot: false); slowpath dispatch;
  memcg kmem charge (MEMCG off). `__gfp_pfmemalloc_flags` (:4628-4644):
  boot gfp → 0 (no PF_MEMALLOC/__GFP_MEMALLOC; oom_reserves_allowed —
  no OOM victim at boot).
- `get_page_from_freelist` (:3829-4012): zonelist walk
  (for_next_zone_zonelist_nodemask — ac->highest_zoneidx + nodemask);
  cpusets_enabled() — static key cpusets_enabled_key DISABLED at boot
  (cpuset.h:41-44; cgroup init later) → the cpuset branch skips;
  spread_dirty_pages (ac flag — verify at M-B.11b); no_fallback/defrag
  branch; `skip_kswapd_nodes = nr_online_nodes > 1` — **false** (single
  node, §3.9); cond_accept_memory (:302 fwd / :8074 def — the
  unaccepted list is EMPTY at boot → no-op); ZONE_BELOW_HIGH flag +
  `zone_watermark_fast` (:3712-3754: order-0 fast path usable_free >
  mark + lowmem_reserve; then `__zone_watermark_ok` :3705-3710 over
  NR_FREE_PAGES; the boost-ignore branch needs watermark_boost != 0 —
  boot: 0); `mark = wmark_pages(zone, alloc_flags & ALLOC_WMARK_MASK)`
  (:3940); `ALLOC_NO_WATERMARKS` boot branch (:3961-3962 — set by
  __gfp_pfmemalloc_flags / the slowpath retry :4161 — boot GFP_KERNEL:
  not set); node_reclaim (CONFIG_NUMA — node_reclaim_enabled — verify
  at M-B.11b); try_this_zone → `rmqueue` → `prep_new_page`.
- **Watermarks at boot = 0** (the §3.9 step-3 timing fact again):
  `_watermark[]` zero (init_per_zone_wmark_min postcore — page_alloc.c:
  6838-6855) AND `lowmem_reserve[]` zero (setup_per_zone_lowmem_reserve
  — same postcore path :6843-6849) → mark 0 + reserve 0 → every
  watermark check passes for any non-negative free count.
- `rmqueue` (:3441-3469): `pcp_allowed_order(order)` (:679-684: order
  <= PAGE_ALLOC_COSTLY_ORDER = 3, mmzone.h:63; THP branch dead) →
  `rmqueue_pcplist`; else/pcp-miss → `rmqueue_buddy`; ALLOC_KSWAPD
  boost check (ZONE_BOOSTED_WATERMARK — boot: never set).
- **pcp at boot = batch-1 pass-through** (D19): `per_cpu_pages_init`
  (:6332-6354): high_min = high_max = BOOT_PAGESET_HIGH = 0, batch =
  BOOT_PAGESET_BATCH = 1 (:6080-6081); `nr_pcp_alloc` (:3301-3345):
  high = clamp(0, 0, 0) = 0 < base_batch (1) → **return 1** ("boot
  pagesets should never store free pages"); `__rmqueue_pcplist`
  (:3355-3395): empty list → rmqueue_bulk (1 page) → pop head;
  check_new_pages loop (fresh pages pass); `order_to_pindex` (:655-665:
  THP dead → MIGRATE_PCPTYPES * order + mt = 3*order + mt); NR_PCP_
  LISTS = 12 (NR_LOWORDER_PCP_LISTS = 3 * 4; NR_PCP_THP = 0);
  `rmqueue_bulk` (:2562-2597): zone->lock; count × __rmqueue;
  list_add_tail (pcp order — the physical-order comment).
- `rmqueue_buddy` (:3248-3299): ALLOC_NOLOCK trylock (boot: no);
  ALLOC_HIGHATOMIC branch (boot gfp: no — __GFP_HIGHATOMIC unused);
  `__rmqueue`; failure + (ALLOC_OOM || fully-atomic) → HIGHATOMIC
  retry (boot GFP_KERNEL: ALLOC_OOM? — __gfp_pfmemalloc_flags → 0;
  ALLOC_MASK_ATOMIC — no); check_new_pages; reserve_highatomic_pageblock
  (HIGHATOMIC+WMARK_MIN — no).
- `__rmqueue` (:2493-2555): CMA branch dead (CMA unset); the mode
  switch: RMQUEUE_NORMAL → `__rmqueue_smallest` (:1921-1942:
  smallest-fit from `order` up to NR_PAGE_ORDERS-1 = 10 over the
  preferred mt list; `page_del_and_expand` on hit) → RMQUEUE_CMA
  (ALLOC_CMA gfp-dependent — verify at M-B.11b) → RMQUEUE_CLAIM
  (`__rmqueue_claim` :2400-2452: ALLOC_NOFRAGMENT + order < 9 →
  min_order = 9; scan MAX_PAGE_ORDER..min_order descending;
  find_suitable_fallback(claimable); `try_to_claim_block` :2323-2400 —
  the >= 9 full-claim path + the half-free heuristic continuation) →
  RMQUEUE_STEAL (:2455-2485: ascending scan; find_suitable_fallback
  (non-claimable); del+expand at fallback_mt) — unless ALLOC_NOFRAGMENT.
- `find_suitable_fallback` (:2293-2314): claimable && !should_try_claim_
  block → FALLBACK_NOCLAIM; area->nr_free == 0 → FALLBACK_EMPTY; loop
  i in 0..MIGRATE_PCPTYPES-2 over `fallbacks[mt][i]` (table :1953-1957:
  UNMOVABLE→{RECLAIMABLE, MOVABLE}; MOVABLE→{RECLAIMABLE, UNMOVABLE};
  RECLAIMABLE→{UNMOVABLE, MOVABLE}) → FALLBACK_FOUND/EMPTY.
- `should_try_claim_block` (:2244-2287): order >= 9 → true; order >=
  pageblock_order/2 (= 4) → true; start_mt RECLAIMABLE/UNMOVABLE →
  true; `page_group_by_mobility_disabled` → true (boot: 0 — §3.9 "on");
  else false (MOVABLE order < 4 — the steal-only path).
- `expand` (:1734-1759): while high > low: high--; size >>= 1;
  set_page_guard (DEBUG_PAGEALLOC unset → false → no guard skip);
  `__add_to_free_list(&page[size], zone, high, mt, false)` (HEAD
  insert) + set_buddy_order; `page_del_and_expand` (:1762-1770).
- Slowpath (`__alloc_pages_slowpath` :4811+): reclaim/OOM/compaction/
  cpuset-fallback subsystems — RECORDED out-of-slice (D20; the slice
  payload has no LRU/reclaim/OOM machinery; trigger: the first unit
  that needs them).

**Config facts** (reference defconfig .config, verified 2026-12-17):
COMPACTION=y (capture inactive at boot — verify); MEMCG unset; CGROUPS
=y + CPUSETS=y + CPUSETS_V1 unset (cpusets key disabled at boot);
MEMORY_HOTPLUG unset; PAGE_REPORTING unset; DEBUG_PAGEALLOC unset;
SHUFFLE_PAGE_ALLOCATOR unset; CMA unset; THP unset; SLUB=y; NUMA_
BALANCING unset; MEMORY_ISOLATION unset; UNACCEPTED_MEMORY unset
(verify at M-B.11b); MAX_PAGE_ORDER = 10 (mmzone.h:31); NR_PAGE_ORDERS
= 11 (mmzone.h:39); PAGE_ALLOC_COSTLY_ORDER = 3; pageblock_order = 9
(§3.9); pageblock_nr_pages = 512 (§3.9). M-B.11b verify-list: kmsan
stub shape; compaction_capture/task_capc boot semantics; cond_accept_
memory empty-list path; node_reclaim_enabled; alloc_order_allowed;
gfp_allowed_mask/current_gfp_context; spread_dirty_pages; ALLOC_CMA
gfp sources; try_to_claim_block continuation + prep_move_freepages_
block; alloc_pages_exact; __zone_watermark_ok/unusable_free internals.

**Decisions.**

- **D16 — payload model scope (M-B.11b)**: the boot free-path bridge
  (the RegionList-minus-reserved walk → chunk decomposition → page
  state + freelist + coalesce) + the allocation core (rmqueue/
  watermarks/fallbacks/expand) for oracle differential. ~~OPEN DESIGN
  POINT~~ **RESOLVED at M-B.11b (2026-12-17)**: NEITHER the per-pfn
  packed table NOR the interval model — **per-(zone, order, mt) block
  COUNTS + conservation invariants (fail-loud) + the per-range
  TRANSIENT POSITIONAL INDEX** (RANGE_INDEX_CAP 2048; per-range peak =
  range_pages/1024 + O(1) — the merge pattern: each o10 chunk
  contributes ONE permanent o10 block, the intermediate o9 piece is
  transient; m4096 below-4G free range ~3 GB → ~769 entries, margin
  2.7×). The full block lists live oracle-side (the per-page frozen
  structures) + mirror-side via the `ListSink` event trait (payload:
  NoopSink — counts + conservation only; mirror test: the Vec-tracking
  sink — the dump's list order). Single transcription of the merge
  core. The cross-range buddy soundness PROVEN (the per-range index is
  sufficient): a buddy pair straddling a free-range boundary can never
  match a previous-range head — the head-block-containment argument
  (the head's block ⊆ the previous range → the buddy ≤ E_prev → the
  pfn = buddy ^ 2^o ≤ E_prev < S_cur — contradiction); recorded in
  tools/oracle/buddy-free/README.md. The original constraint stands
  (the oracle leg may use per-page state freely; the payload runs in
  slice RAM — the static model ~37 KB .bss).
- **D17 — verifiability**: no direct golden print (above); oracle-level
  differential + consumer-unit boot DIFF-PASSes.
- **D18 — the Dentry/Inode-cache prints belong to the FUTURE vfs-caches
  slice unit and are MEMBLOCK-based**: `alloc_large_system_hash`
  (mm_init.c:2307-2405) HASH_EARLY branch (:2372-2377) →
  `memblock_alloc(size, SMP_CACHE_BYTES)` (HASH_ZERO → zeroing variant;
  else memblock_alloc_raw) — NOT buddy (this CORRECTS the skeleton
  note's "first boot observable consumer via alloc_pages_exact" claim —
  the alloc_pages_exact branch serves non-EARLY hashes only). dcache_
  init_early (fs/dcache.c:3494-3516 — `if (hashdist) return;` +
  alloc_large_system_hash("Dentry cache", ..., HASH_EARLY | HASH_ZERO))
  + inode_init_early (fs/inode.c:2663-2671 — same flags). Golden
  position (:63086/:63349) is BETWEEN the zone cluster and the zonelist
  window — the future unit must position them accordingly (the M-B.10
  D13 window shifts: Dentry/Inode-cache BEFORE Fallback order).
  `nr_kernel_pages`/`nr_all_pages` inputs + the scale/limit arithmetic
  (:2324-2358) + "linear" print shape recorded for that unit.
- **D19 — pcp at boot = batch-1 pass-through** (BOOT_PAGESET facts
  above): the payload models the boot pageset as a pass-through
  (recorded; true per-cpu pagesets come with the SMP/slab units).
- **D20 — recorded unmodeled**: the slowpath reclaim/OOM/compaction/
  cpuset subsystems (triggers recorded); node_reclaim; memcg kmem;
  KMSAN; page reporting; DEBUG_PAGEALLOC guards; hwpoison; shuffle;
  CMA; THP; memory hotplug; UNACCEPTED_MEMORY; the zonelist_iter
  retry cookie (single-threaded boot); alloc_order_allowed/gfp_allowed_
  mask/current_gfp_context (verify-list); the __free_pages_prepare
  bad-page machinery for consumer-era pages (boot-fresh pages pass);
  reserve_highatomic_pageblock/HIGHATOMIC paths (boot gfp never sets
  them); watermark_boost (0 at boot; try_to_claim_block's boost path).

**M-B.11c design refinement (2026-12-17) — the allocation core.** The
M-B.11a analysis mapped the allocation path at the function level; the
implementation-level decisions follow (read against the frozen tree:
__rmqueue_smallest page_alloc.c:1921-1944; expand :1734-1760;
page_del_and_expand :1762-1771; get_page_from_free_area :886-891
(list_first_entry_or_null — the HEAD, removal via __del_page_from_free_
list in page_del_and_expand); the fallbacks table :1953-1957;
should_try_claim_block :2244-2284; find_suitable_fallback :2292-2315;
try_to_claim_block :2324-2389; __rmqueue_claim :2399-2448;
__rmqueue_steal :2454-2479; __rmqueue :2492-2555; rmqueue_bulk
:2562-2593; rmqueue_buddy :3248-3301; nr_pcp_alloc :3303-3315;
rmqueue :3442-3469; get_page_from_freelist :3829-4015;
__alloc_frozen_pages_noprof :5466-5553; prep_move_freepages_block
:2007-2055; __move_freepages_block :1974-2005).

- **D21 — the allocation representation (the D16 free-path counts do
  NOT carry allocation)**: the boot free path's D16 representation
  (per-(zone, order, mt) COUNTS + the per-range transient index) is
  sufficient for the FREE path (the payload's slice-RAM model) but NOT
  for allocation — __rmqueue_smallest removes a SPECIFIC head block
  (get_page_from_free_area = list_first_entry) and expand() splits it
  into the lower-order lists, so the allocation model needs the actual
  BLOCK LIST per (zone, order, mt), not just counts. DECISION: the
  M-B.11c allocation model uses the per-(zone, order, mt) Vec<u64>
  block lists (the M-B.11b mirror's ListLog representation — LIST
  ORDER head-first; the boot free path inserts TAIL so list order =
  chronological; expand adds the upper half to the HEAD
  (__add_to_free_list tail=false → list_add :1754) and the claim's
  __move_freepages_block re-adds via move_to_free_list). This is
  HOST-SIDE (the oracle leg uses per-page state freely — the D16
  constraint; the Rust mirror uses the block lists). The PAYLOAD does
  NOT run allocation in M-B.11c (no boot-time allocator consumer in the
  slice — the consumer units are M-B.11d: slab/vfs-caches); the payload
  RAM constraint does not bind until then. The free-path model
  (counts, NoopSink) is UNCHANGED in M-B.11c; M-B.11d reconciles the
  two representations when the payload consumes the allocator (the
  block-list cost at m4096: ~Σ managed/1024 blocks worst case — the
  interval/free-block model of the original D16 OPEN POINT becomes live
  there; recorded, not decided now).
- **D22 — the oracle corpus (synthetic allocation sequences)**: the
  M-B.11c C-oracle leg runs SYNTHETIC allocation sequences against a
  free-list state, dumping the allocation outcomes + the resulting
  free state. Two corpus families:
    1. **layout-backed**: a B-scenario-style memory layout → the boot
       free path (M-B.11b's frozen chain) produces the free lists → a
       deterministic allocation sequence (orders + migratetypes +
       alloc_flags) runs against them. This exercises the REAL boot
       free-list shapes (the o10 blocks @pageblock-aligned pfns, the
       MOVABLE pageblocks, the hole/tail boundaries).
    2. **synthetic-list**: a hand-built per-(zone, order, mt) list
       state (no free path) → allocation sequences targeting the
       claim/steal/expand/fallback branches directly (the fragmentation
       patterns the boot free path does not produce — e.g. a half-free
       pageblock for the partial-claim threshold, mixed-mt lists for
       the fallbacks table).
  The dump records per allocation: the request (order, gfp→migratetype,
  alloc_flags) → the result (the allocated pfn, or NULL/fail) + the
  zone + the post-alloc free-list state (counts per (zone, order, mt)
  + the moved/claimed blocks for the claim/steal observability). The
  conservation invariant extends: Σ listed pages + Σ allocated pages
  == the pre-alloc total (fail-loud).
- **The boot-time reduction (the watermark/pcp/zonelist facts)**:
  - **watermarks = 0 at boot** (init_per_zone_wmark_min is a
    postcore_initcall — runs AFTER mm_core_init; pgdat double-zeroed —
    the §3.9 step-3 / §3.10 fact): high_wmark_pages/low_wmark/min_wmark
    = 0 → zone_watermark_fast always passes (free >= mark) → the
    get_page_from_freelist zonelist walk reduces to: the FIRST zone (in
    zonelist order) whose rmqueue returns non-NULL. node_reclaim
    disabled; ALLOC_NO_WATERMARKS/ALLOC_HIGHATOMIC/ALLOC_OOM cold.
  - **pcp = batch-1 pass-through** (D19): nr_pcp_alloc — the boot
    pageset has high=0 < base_batch → `if (high < base_batch) return 1`
    (:3313-3315) → rmqueue_pcplist takes 1 page per call (the pass-
    through); the per-cpu pagesets come with the SMP/slab units.
  - **single node**: skip_kswapd_nodes = (nr_online_nodes > 1) = false;
    the no_fallback remote-node retry (nr_online_nodes > 1) never
    fires; the zonelist = node 0's (the M-B.10 zonelist order —
    preferred_zoneref + highest_zoneidx from the gfp).
  - **migratetype from gfp** (gfp_migratetype — the alloc_context
    prepare): the corpus drives gfp synthetically; the boot consumers
    (M-B.11d) use their real gfp.
  - **__rmqueue dispatch at boot** (rmqm = RMQUEUE_NORMAL, no
    ALLOC_NOFRAGMENT/ALLOC_CMA): NORMAL → __rmqueue_smallest(mt) →
    fallthrough CLAIM → __rmqueue_claim → fallthrough STEAL →
    __rmqueue_steal. The mode sticky-state (rmqm) matters only for
    rmqueue_bulk (the batch refill — boot: the pcp pass-through calls
    __rmqueue once per page; rmqm stays NORMAL).
- **The claim/steal/expand fidelity points** (the intricate parts):
  - **expand** (high→low split): the upper half page[size] goes to the
    HEAD of free_list[high] (list_add — :1754, NOT the free path's
    tail); set_buddy_order; the loop adds low→high-1 halves. The
    returned page is the LOW half (the allocation).
  - **try_to_claim_block** full-claim (current_order >= pageblock_order
    9): del + change_pageblock_range(start_type) + expand + return.
    Partial-claim (< 9): prep_move_freepages_block (the zone-straddle
    guard :2024-2027 — a pageblock straddling a zone boundary → NULL);
    alike_pages (MOVABLE start: movable_pages; U/R start onto a MOVABLE
    block: pageblock_nr - (free+movable); else 0); the threshold
    `free_pages + alike_pages >= 1 << (pageblock_order-1)` (= 256) OR
    mobility_disabled → __move_freepages_block(start_type) +
    set_pageblock_migratetype(start_type) + __rmqueue_smallest(order,
    start_type). The free_pages/movable_pages count (prep_move :2031-
    2052) walks the pageblock's PageBuddy pages (buddy_order) + the
    PageLRU/page_has_movable_ops pages — the ORACLE has per-page state
    (PageBuddy/PageLRU); the Rust mirror needs the page-state model for
    this count (the D21 block lists carry the free pages; the LRU/
    movable-ops pages are the ALLOCATED pages — the mirror tracks them
    as "not free" within the pageblock). RECORDED: the partial-claim
    threshold is the hardest fidelity point — the oracle cross-check is
    the authority (the M-B.9c/B4-B8 precedent).
  - **__rmqueue_claim** scans current_order = MAX_PAGE_ORDER(10) DOWN
    to min_order (the LARGEST available fallback block — "approximates
    the pageblock with the most free pages"); find_suitable_fallback
    (claimable=true) per order; the fallbacks table (UNMOVABLE→{R,M},
    MOVABLE→{R,U}, RECLAIMABLE→{U,M}).
  - **__rmqueue_steal** scans current_order = order UP (the SMALLEST
    fallback block); find_suitable_fallback (claimable=false → skips
    the should_try_claim_block gate); get + page_del_and_expand.

**Sub-unit plan.** M-B.11a = this design note. M-B.11b = boot free
path: payload (the bridge + page state + freelist/coalesce — D16
representation decision) + C-oracle leg (frozen fragments:
__free_pages_memory/__free_memory_core/memblock_free_pages/
__free_pages_core-early/__free_pages_ok/free_one_page/
split_large_buddy/__free_one_page/find_buddy_page_pfn/__add_to_free_
list/__del_page_from_free_list/zone_init_free_lists over a layout
corpus → free-list-state dump differential). **M-B.11b DONE
(2026-12-17)** — rust/mm/page_alloc + tools/oracle/buddy-free (54 frozen
fragments, 8-scenario corpus, DIFF-PASS 558 dump lines) + payload
integration (mb11_buddy_free_path; silent on success D17; fail-loud
conservation sentinel) + boot matrix 8/8 (the model conservation
passes on all four real geometries); the bring-up defect (the merge
loop's missing per-mt count decrement) caught by the differential +
fixed; the BOOT STACK FINDING (the 4 KiB deviation + chronic
over-commit → fixed to the baseline 16 KiB) recorded in PROGRESS.md +
the evidence README. M-B.11c = allocation
core: payload (rmqueue/pcp-pass-through/rmqueue_buddy/__rmqueue +
smallest/claim/steal/expand/fallbacks/watermarks-at-boot) + C-oracle
leg (synthetic allocation sequences → allocation-outcome dumps).
M-B.11d = consumer-integration prep (scope per §3.10 outcome; the
slab/vfs-caches units consume the allocator).

**M-B.11d design refinement (2026-12-17) — consumer-integration
preparation (M-B.11d-a).** The scope resolution + the page-state
design + the block-list OPEN POINT analysis + the decomposition:

1. **Scope**: M-B.11d delivers the consumer-integration PREP LAYER —
   the page-state table (the partial-claim movable count's fidelity
   corpus) + the representation/reconciliation analysis + the
   integration path. The slab/vfs-caches consumer units (the ACTUAL
   consumption — `__alloc_pages` fastpath :5490-5535 →
   get_page_from_freelist; the runtime free path `__free_pages` →
   `__free_pages_ok` → `free_one_page` coalescing) are LATER units
   that plug into this layer; M-B.11d does NOT run real consumers in
   the payload (D21 — no boot-time allocator consumer in the slice).
2. **Page state (the source facts)**: prep_move's movable count =
   `PageLRU(page) || page_has_movable_ops(page)` (:2048).
   `page_has_movable_ops` = `PageMovableOps && (PageOffline ||
   PageZsmalloc)` (page-flags.h:1122-1126) — in the reference config
   ZSMALLOC unset + MEMORY_HOTPLUG unset (PageOffline false) + the
   SetPageMovableOps setters are zsmalloc (zpdesc.h:157) / balloon
   (balloon.c:33) only → **page_has_movable_ops is ALWAYS FALSE in
   the slice**. The only nonzero-movable path: **PageLRU** (PG_lru —
   page-flags.h:552; set via `folio_add_lru` → `lru_add` —
   mm/folio.c:494-517 — the page-cache path, filemap.c:987). At boot
   no LRU pages exist (the consumers have not run) → movable_pages=0
   is CORRECT at boot (the M-B.11c-c corpus discipline holds for the
   boot state); the consumer era (page-cache pages PageLRU) is where
   the count goes nonzero — the partial-claim threshold's hardest
   fidelity point (:1529-1531).
3. **Page-state table design**: a per-PAGEBLOCK LRU counter (not
   per-pfn — the prep_move walk counts the LRU pages within ONE
   pageblock). `pageblock_lru: [u16; PAGEBLOCK_MAP_CAP]` + count —
   the pageblock_mt map pattern (free.rs:92 CAP 4096; the m4096 max
   pageblock index 2560 < 4096; u16: ≤ 512 LRU pages per pageblock =
   pageblock_nr). The API: mark/unmark the LRU state per pfn (the
   consumer-driven transitions; the invariant: an LRU page is NOT
   free — never on a block list). prep_move's movable count reads the
   counter (replacing the 0 assumption). The oracle corpus lifts the
   discipline: an `X <pfn>` record marks the page LRU-allocated (not
   listed); the partial-claim scenarios with a nonzero movable count
   run (the M-B.11d-c differential).
4. **The block-list OPEN POINT (D16 — analysis, decision deferred)**:
   the allocation model's per-(zone, order, mt) block lists use a
   FIXED ALLOC_LIST_CAP=64 (the no_std + forbid(unsafe_code) library —
   D21 assumed `Vec<u64>` but Vec needs the alloc crate). The real
   geometries' boot free state overflows it: the o10 list ~768 entries
   at m4096 (the 3GB below-4G range / 4MB per o10 — coalescing cannot
   pass MAX_PAGE_ORDER), ~512 at m2048 — both > 64. The capacity
   question is unavoidable for the payload INTEGRATION path (seeding
   the allocation model from the boot free state at real geometries).
   Options: (a) raise CAP (o10 needs ≥ 1024; the .bss/RAM cost =
   1408·CAP bytes — CAP 1024 ≈ 1.4 MB — changes the Memory: reserved
   figure, the image-specific observable class §3.4); (b) heap-backed
   (Vec — needs a heap; the slice payload has none yet — a later
   unit); (c) the interval/free-block model (compact — bounded by
   fragmentation, not page count; but the buddy LIST-ORDER semantics —
   the head selection + the expand HEAD insertion — complicate the
   interval representation). **DECISION: deferred to the
   payload-integration sub-unit (M-B.11d-d)** — the library model keeps
   the fixed CAP for the oracle/corpus (small); the payload-side
   representation is decided WITH the integration path (the payload
   RAM/observable analysis). RECORDED — the D16 OPEN POINT status
   (D21: "recorded, not decided now").
   **RESOLVED (M-B.11d-d, 2026-12-17): option (a) — uniform CAP
   64 → 1024, as a CONST GENERIC (`BuddyAllocModel<CAP>`)**. The
   derivation: (1) the binding constraint is the o10 list (coalescing
   cannot pass MAX_PAGE_ORDER): the m4096 boot free state's DMA32 o10
   list ~768 entries (the below-4G free range ~3 GB / 4 MiB per o10 —
   the M-B.11b range-index evidence); m2048 ~512; m512 ~124; m256
   ~60; the theoretical maximum for ANY 4 GiB geometry (single zone,
   single contiguous range) = 4 GiB / 4 MiB = 1024 — CAP 1024 is the
   principled bound for the planned boot-matrix scope (the boot matrix
   IS the empirical capacity test — the overflow fail-louds). (2) The
   alternatives rejected on the record: heap-backed Vec (the slice
   payload has no heap — a later unit); the interval/free-block model
   (the buddy LIST-ORDER semantics — the head selection + the expand
   HEAD insertion + the pfn-ordered tail appends are OBSERVABLE — the
   interval representation risks semantic drift for a memory figure
   that is the §3.4 image-specific class, reported-not-required); the
   arena re-representation (faithful but a large transcription +
   re-verification effort for the same class — recorded as the future
   option if the .bss budget tightens with the real consumers). (3)
   The cost: lists = MAX_NR_ZONES(4) × NR_PAGE_ORDERS(11) ×
   MIGRATE_TYPES(4) × CAP × 8 B = 1408·CAP bytes — CAP 1024 ≈ 1.375
   MiB of .bss (the const-zero statics — the M-B.11b precedent); the
   Memory: section figures move (the §3.4 image-specific class: the
   reg comparison covers the early protocol block ONLY — the Memory:
   line is the flag-boot opt-in (compare_boot.py / check_meminfo.py);
   the hard checks [1]-[4] + the replacement-side available+reserved
   == total identity hold). (4) The CONST GENERIC mechanics (the
   implementation refinement discovered during the raise): the 1.4 MB
   CAP-1024 model overflows the 2 MiB libtest thread stack — the CAP
   is a type parameter: the payload instantiates
   `BuddyAllocModel<ALLOC_LIST_CAP>` (1024); the host tests + the
   oracle mirror instantiate 64 (the M-B.11c footprint — capacity is
   behavior-neutral below the bound; the 17-scenario DIFF-PASS
   re-verifies byte-identical; the boot matrix is the empirical
   CAP-1024 test).
5. **D21 reconciliation**: the free-path model (M-B.11b — counts +
   ListSink) is the BOOT-TIME PRODUCER; the allocation model (M-B.11c
   — block lists) is the RUNTIME OWNER. The handoff: the ListSink
   events seed the allocation model's lists (the layout-back corpus
   family + the mirror already do this — the oracle DIFF-PASS covers
   it). Post-boot the two models do NOT share state (the allocation
   model owns the lists; allocations remove blocks, the runtime free
   path — a later unit — adds them back via the coalescing chain).
6. **Decomposition**: M-B.11d-a (this design note) / M-B.11d-b (the
   page-state table — library + unit pins) / M-B.11d-c (the oracle
   corpus lifting the discipline — the X records + the nonzero-movable
   partial-claim scenarios + the harness PageLRU state + the mirror —
   differential) / M-B.11d-d (the block-list representation decision +
   the payload integration path — the D16 OPEN POINT resolution with
   the payload RAM/observable analysis).

### 3.11 M-B.12a design analysis (2026-12-17) — the runtime free path
(the consumer-era foundation)

**Status: ANALYSIS COMPLETE (2026-12-17)** — the scope + the chain
recon + the reduction surface + the open-items resolutions (point 7) +
the decomposition; the implementation units start from here (per the
unit pattern).

1. **Scope resolution**: M-B.12 = the RUNTIME FREE PATH unit — the
   buddy model's free side (the runtime story's completion: the seeded
   allocation model (D21 runtime owner) must take pages BACK — every
   consumer unit depends on it: slab page release, page-cache
   eviction, ...). The first real consumer (the slab era — SLUB=y in
   the reference config) is the NEXT unit after M-B.12 (M-B.13+; SLUB
   is huge and needs its own decomposition — NOT in M-B.12's scope).
   M-B.12's verification is oracle-differential (synthetic free
   sequences) + the payload flag-boot allocator exercise (the design
   decision TBD in d).

2. **The baseline chain (frozen cites — the recon)**:
   - The alloc-side refcount: `__alloc_pages_noprof` :5556-5566 —
     `set_page_refcounted(page)` on success (the free side's
     `put_page_testzero` meets it).
   - The free chain: `__free_pages` :5655 → `___free_pages`
     (put_page_testzero → `__free_frozen_pages`; the PageHead/
     compound-tail loop — DEAD in the slice: no compound pages, THP
     unset) → `__free_frozen_pages` :2976-3022:
     - the `pcp_allowed_order` gate: order > 3 → `__free_pages_ok`
       (direct buddy); order ≤ 3 → the PCP free path.
     - the mt from `get_pfnblock_migratetype` + the clamp: mt >=
       MIGRATE_PCPTYPES (the 4th = MIGRATE_ISOLATE, mmzone.h:141 —
       DEAD in the slice: no offlining/hotplug) → MOVABLE; the
       isolate → direct free_one_page — dead.
     - the FPI_NOLOCK llist path — dead (the slice is
       single-threaded; FPI_NONE is the common path; the trylock
       always succeeds).
     - `pcp_spin_trylock` (succeeds — single-threaded) →
       `free_frozen_page_commit` (the pcp commit: alloc_factor >>= 1;
       PGFREE vmstat; `list_add(&page->pcp_list, &pcp->lists[pindex])`;
       `pcp->count += 1 << order`; the batch/high thresholds + the
       free_high costly-order tracking → `free_pcppages_bulk` :1486
       drain (called at :2927; the alloc-side refill drains at
       :2626/:2650/:2671 — the SAME pageset, shared alloc/free
       sides).
   - `__free_pages_ok` :1607-1614 → `__free_pages_prepare`
     :1331-1474 → `free_one_page` :1569-1605.
   - `free_one_page`: FPI_NONE → spin_lock (single-threaded —
       succeeds); the `trylock_free_pages` deferred llist — never
       populated in the slice (the FPI_NOLOCK failure path only —
       DEAD, the D20 deferred_pages family); `split_large_buddy` →
       the `__free_one_page` merge core — **SHARED with the boot path
       (M-B.11b modeled it)**; the vmstat PGFREE counts (the model
       has no vmstat — recorded, the mirror/harness precedent).

3. **The prepare slice reduction (the D9 family — the config pins
   verified against the reference .config)**: MEMCG/MEMORY_FAILURE/
   KASAN/PAGE_OWNER/PAGE_TABLE_CHECK/DEBUG_VM unset + INIT_ON_FREE/
   PAGE_PFN_ALLOC absent → the memcg_kmem/mlocked-unlock/hwpoison/
   kasan/poison/page_table_check/reset_page_owner/pgalloc_tag/
   debug_check_no_locks branches are ALL dead. The ALIVE surface:
   - `page_has_type(page)` → `page->page_type = UINT_MAX` (the type
     reset — the model's pfn-list state has no per-pfn page_type;
     recorded: the reset is implicit in the list membership).
   - `is_check_pages_enabled()` static key OFF → `free_page_is_bad`
     DEAD (the D9 precedent — the boot-fresh pages passed
     page_expected_state; the runtime corpus state is hand-derived).
   - **`page->flags.f &= ~PAGE_FLAGS_CHECK_AT_PREP`** — the flag
     clear AT FREE (the mask covers PG_lru — the baseline's free
     path CLEARS the LRU flag itself; the model's `unmark_page_lru`
     (M-B.11d-b) is the write-side analogue — the wiring: the modeled
     prepare performs the clear for the freed pfns; the consumer-era
     isolation (clearing LRU before free) is the corpus discipline).
   - `page->private = 0` (the buddy-order field reset — implicit).
   - The VM_BUG_ON_PAGE family (PageTail/compound-order) — the
     harness no-op precedent (recorded deviation); the corpus
     discipline never violates them.

4. **The new model surfaces (the runtime era)**:
   - **Refcount (single-drop)**: alloc → refcount 1
     (set_page_refcounted); a free record → put_page_testzero → 0 →
     the free path. The multi-ref consumers (compound tails, page
     cache refs) — RECORDED out-of-slice (no such consumer in the
     slice; the corpus is the refcount driver).
   - **The persistent pcp pageset (the D19 deferral materializes)**:
     `order_to_pindex` (page_alloc.c:655) + `pcp->lists[NR_PCP_LISTS]`
     + count/batch/high + `free_pcppages_bulk` drain + the free_high
     costly-order tracking. The kernel's pageset is SHARED between
     the alloc and free sides — the D19 boot model (the transient
     [u64;1] batch-1 pass-through) extends on the free side; the
     design decision (unified pageset model vs free-side-only) is
     open item (2) below.
   - **The D21 integration**: the freed blocks return into the SEEDED
     lists via the merge core — the cross-boot/runtime coalescing
     (a runtime-freed block merges with boot-era blocks — the model's
     lists are the shared state ✓; the pageblock mt map + the LRU
     counters ride along).

5. **The verification design (proposal)**:
   - The oracle differential: a synthetic FREE-sequence corpus (the
     grammar's new record — the letter TBD, open item (1)) + the
     frozen fragments (`__free_frozen_pages` /
     `free_frozen_page_commit` / `free_pcppages_bulk` / the prepare
     alive-surface / `free_one_page` / `split_large_buddy` +
     `__free_one_page` reuse) + the harness pcp state + the mirror +
     the byte-diff (the M-B.11b/c pattern).
   - The payload: the flag-boot allocator EXERCISE (an alloc Q
     sequence + a free W sequence over the seeded model + the
     conservation sentinel — the D17 silent-on-success pattern
     extended) — the design decision for d.

6. **The decomposition proposal (TBD — refined before the
   implementation)**: M-B.12a (this analysis) / M-B.12b (the library:
   the pcp free side + the single-drop free entry + the prepare
   reduction transcription) / M-B.12c (the oracle corpus + fragments
   + mirror — the differential) / M-B.12d (the payload integration —
   the flag-boot exercise + the boot matrix).

7. **The open items — RESOLVED (the refinement recon, 2026-12-17)**:
   (1) **The grammar**: `W <pfn> <order>` (the free record — W is
       unused in both the input set (S/R/B/L/I/X/Q) and the dump set
       (A/Z/F/Q/R/T); the order explicit — the baseline frees at the
       given order (`__free_pages(page, order)` :5655 — the
       freeing-more-than-allocated leak note is corpus discipline);
       non-compound only (the compound-tail loop dead — point 2).
       The final letter lands with the d-c grammar.
   (2) **The pageset — the D19 pass-through GENERALIZES to the free
       side**: the boot pageset (high_min = high_max = 0 / batch = 1 —
       the harness BOOT_PAGESET :6080-6082 + per_cpu_pages_init
       :6332-6352) makes `nr_pcp_high` return 0 (the clamp to [0,0] +
       the `!high` early return) → the commit's drain gate
       `count < high` never holds → `nr_pcp_free` takes its "PCP
       disabled or boot pageset" branch (`high < batch` → return
       **1**) → every commit drains EXACTLY 1 page immediately
       (`free_pcppages_bulk(zone, 1, ...)`) → the pcp list never
       holds more than the just-committed page → **net-zero per
       record, exactly the D19 alloc-side pattern**. The unified-
       vs-free-side-only tension DISSOLVES: the model transcribes
       the commit/drain structure faithfully (the oracle runs the
       frozen fragments) with the pass-through reduction recorded;
       the persistent pageset state matters only if a future unit
       makes pageset tuning observable (sysctl/pcp_batch_init
       scaling — the TRIGGER recorded; the slice has no procfs/
       sysctl).
   (3) **The free_high/PCPF tracking — state-only in the slice**:
       the costly-order free_high path adjusts `to_free`
       (`min(pcp->count, batch << PCP_BATCH_SCALE_MAX)`), but the
       pass-through bounds `pcp->count` to 1 at the commit →
       `to_free <= 1` regardless of the flags → the net effect per
       record is IDENTICAL (1 page to buddy). The flags/free_count
       state is transcribed structurally (the oracle authority); no
       observable landing in the slice.
   (4) **The page_type reset — observationally a no-op in the pfn-
       list model**: the baseline resets `page->page_type = UINT_MAX`
       at prepare (the allocated page's type — not buddy); the
       model's LIST MEMBERSHIP is the PageBuddy state (the prep_move
       walk reads membership); the reset on an allocated page changes
       nothing the model observes. RECORDED implicit (the merge
       core's set_buddy_order at insert is the membership side).
   (5) **The M-B.13+ sequencing — noted for the roadmap**: the slab
       era (SLUB=y — kmem_cache_init_late :1133 / vfs_caches_init
       :1185 are the first real consumers in the boot order) needs
       its own decomposition (caches/kmalloc/per-cpu...); NOT
       M-B.12's scope. The M-B.12 runtime free path is its
       dependency-ready foundation.

#### 3.11.1 M-B.12b LANDED (2026-12-17) — the library runtime free entry

The implementation decisions (the unit pattern: hand-derivations
FIRST, pins after):

1. **The W entry** — `BuddyAllocModel::free_page(pfn, order,
   lru_marked)` (rust/mm/page_alloc/src/alloc.rs): the chain transcription
   `___free_pages` :5610 (the single drop — the W record IS the
   put_page_testzero; the fail-loud check = the pfn-in-free-block
   scan — `FreeOnFreePage`, the new AllocError variant) →
   `__free_frozen_pages` :2976 (the zone_of + the pcp_allowed_order
   gate) → EITHER the pcp path (prepare → mt read →
   `free_frozen_page_commit` :2871 → `free_pcppages_bulk` :1486 →
   `__free_one_page` per drained page — the mt RE-READ at drain
   time :1521) OR the direct path (prepare →
   `split_large_buddy` :1537 → the merge core). The merge core =
   `free_one_page` (the model convention: the `__` prefix dropped —
   the rmqueue_smallest precedent; free.rs's free_one_page is the
   same frozen function's free-model representation).
2. **The buddy lookup = the list scan** (`find_listed`): the kernel's
   find_buddy_page_pfn (page_alloc.h:201-214) validates the buddy
   PAGE (PageBuddy + order + zone) via page arithmetic; the model's
   analogue = the scan over (zone, order, ALL mt) — membership IS
   PageBuddy; the scan at `order` IS the buddy_order check; the
   per-zone scan IS the zone check. The FOUND list's mt = the
   buddy's ACTUAL list (the insertion-time mt — the
   __del_page_from_free_list list_del target; the kernel's removal
   is position-agnostic via the page's own buddy_list linkage).
3. **The to_tail decision (the M-B.12b OBSERVABLE surface)**: the
   boot path passed FPI_TO_TAIL (:1665 — the free model's push_tail
   was exact THERE); the runtime path (FPI_NONE) consults
   `buddy_merge_likely` (:902-917 — the next-higher-order buddy free
   → TAIL insert; else HEAD) — the HEAD-vs-TAIL insertion is
   observable list order (the rmqueue_smallest head selection reads
   it). The pins P3/P4 pin both branches (the pre-seeded distinct
   block makes the position observable).
4. **The pcp state** — `PcpState` (the per_cpu_pages mirror —
   mmzone.h:846-863; the harness_pcp_init copy): the boot pageset
   (high_min=high_max=0 / batch=1) + the structural fields
   (count/flags/free_count/alloc_factor/lists/lens). **PCP_LIST_CAP
   = 1** — the tightest faithful bound: the commit adds exactly one
   entry + the drain-1 removes it in the SAME record → no list ever
   holds more; the overflow fail-loud = the structural-invariant
   violation (the D16 philosophy); the pageset-tuning trigger
   recorded. The type conventions: the frozen int count → the model
   i64 in the drain LOCAL (the NEGATIVE intermediate `count -=
   nr_pages` — :1524 — is real); usize elsewhere (the slice's values
   ≥ 0); free_count the frozen short → usize (the threshold 32
   bounds it); expire (NUMA) unmodeled (single-node fake-NUMA).
5. **The LRU wiring** — the `lru_marked` parameter: the baseline's
   prepare clears PAGE_FLAGS_CHECK_AT_PREP (⊇ PG_lru — :1432)
   UNCONDITIONALLY (the harness's real per-pfn flag); the model's
   counter-only table (M-B.11d-b) cannot self-condition per-pfn →
   the CALLER drives the unmark (the corpus driver tracks the
   per-pfn mark state; the payload exercise passes false). The
   fail-loud backstops: LruNotMarked (the caller claims a mark the
   counter lacks) + the FreeOnFreePage check precedes (the page
   cannot enter the buddy while marked). The other flags
   (PG_dirty/...): no consumer sets them in the slice — recorded
   unmodeled.
6. **The derivation lesson (the pins caught it)**: the first-pass
   P7/P13 hand-derivations had an XOR arithmetic slip (1024 ^ 512 =
   1536, NOT 512 — the buddy of a 1024-aligned pfn at order 9 is
   the UPPER half's partner); the pin failures caught it; the model
   was correct (the panic-instrumentation trace confirmed
   buddy_pfn=1536); the pins were re-derived (P7: W(1024,10) —
   pieces [1024,1536)+[1536,2048) — piece 2's buddy = 1024 = piece
   1 → the cross-piece merge; P13: W(1536,10) — the 512-aligned-but-
   not-1024-aligned pfn puts piece 1's buddy (1024) OUTSIDE the
   freed range → the cross-mt merge + change_pageblock_range
   observable). The hand-derive-first + pin pattern earned its
   keep (the model side was never wrong).
7. **The verification state**: cargo test -p buddy 114/114 (99 +
   the 15 M-B.12b pins P1-P14); the no_std build + clippy buddy
   warning-free; the buddy-alloc DIFF-PASS 176 + buddy-free
   DIFF-PASS 558 (unchanged — the library unit touches no oracle
   surface yet); the payload build clean (the FreeOnFreePage match
   arm — the sentinel model); the boot regression smoke (reg 2048)
   strict DIFF-PASS (the model grew ~248 B .bss — the pcp field;
   the boot code path unchanged — the W entry is not boot-called;
   the full boot matrix is M-B.12d's).

#### 3.11.2 M-B.12c design — the W-record oracle corpus (THE AUTHORITY differential)

**Status: LANDED 2026-12-17** — 23 scenarios (17 M-B.11d-c + 6
W-record B1-B6); buddy-alloc DIFF-PASS 260 dump lines identical +
buddy-free DIFF-PASS 558 (unchanged); cargo test -p buddy 114/114
(mirror sanity pins B1-B6 added). Decomposition d-c-1/d-c-2/d-c-3
COMPLETE. Implementation records + the two first-pass slips below
(§3.11.2 addendum).

The runtime free path's differential verification (the M-B.11c-c
pattern: hand-derivations FIRST, the oracle authority, the mirror
byte-identical). The design decisions:

1. **The grammar**: `W <pfn> <order>` — the runtime free record (W
   unused in the input set S/R/B/L/I/X/Q AND the dump set A/Z/F/Q/R/T
   — M-B.12a resolution 1). The order explicit (the baseline frees at
   the given order — __free_pages :5655; the freeing-more-than-
   allocated leak note :5644-5647 is corpus discipline; non-compound
   only). **Stream order**: the W records interleave with the Q
   records (the unified record stream — the Q loop becomes a record
   loop; the Q-only scenarios' dump output is byte-identical — the
   176-line evidence maintained). The new dump record `P <count>
   <lens_sum> <free_count> <flags> <alloc_factor>` (decimal) after
   EVERY W — the pcp pass-through structural check (count == 0 +
   lens_sum == 0 — the drain-1 bound) + the state-only fields
   (free_count/flags/alloc_factor — the evolution pinned for
   structural fidelity — M-B.12b resolution 3).

2. **The refcount design (THE linchpin)**:
   - The harness's Q-success: `set_page_refcounted(page)` — the
     harness line mirroring the frozen __alloc_pages_noprof
     :5563-5564 (`if (page) set_page_refcounted(page)` — the harness
     bypasses __alloc_pages_noprof; the fragment set_page_refcounted
     (mm/internal.h:691-696 — set_page_count(page, 1) + the
     VM_BUG_ON family no-op precedent) imported).
   - The harness's W application: the frozen `___free_pages` fragment
     (page_alloc.c:5610-5636) — `put_page_testzero` (mm.h:1848-1852 —
     the VM_BUG_ON(count==0) no-op precedent; page_ref_dec_and_test —
     the harness PLAIN-COUNT model: count--; return count == 0 — the
     atomic/tracepoint machinery recorded (the single-threaded
     plain-op precedent — the zone->flags bitops pattern)) →
     `__free_frozen_pages` (the full chain verbatim).
   - The refcount state trajectory: init_page_count = 1 (the frozen
     __init_single_page — harness-existing); the boot free path sets
     freed pages to 0 (the frozen __free_pages_core EARLY :1642-1645
     — set_page_count(p, 0) — verbatim in the harness); Q-success → 1
     (set_page_refcounted); W → 0 (put). The synthetic-family list
     pages: init 1 (corpus fiat — the free-page count inconsistency
     RECORDED — unobservable: only put_page_testzero reads count).
   - The conservation backstop: Σ listed + Σ allocated == pre_total
     after EVERY W (allocated -= 2^order — the unconditional
     decrement; a put-false dirty-corpus case breaks the conservation
     → loud abort — the backstop). The W loud checks (harness): the
     pfn within the modeled space + NOT Reserved + NOT PageBuddy (the
     double-free discipline — the model's FreeOnFreePage analogue).

3. **The fragment list (the generator extension)**:
   - page_alloc.c: `___free_pages` :5610, `__free_frozen_pages`
     :2976, `free_frozen_page_commit` :2871, `free_pcppages_bulk`
     :1486, `nr_pcp_high` :2816, `nr_pcp_free` :2791,
     `pindex_to_order` :667.
   - mm.h: `put_page_testzero` :1848. mmzone.h: `is_migrate_isolate`.
     mm/internal.h: `set_page_refcounted` :691.
   - Harness models (recorded): `PageHead` (always false — no
     compound pages in the slice — THP unset), page_ref_dec_and_test
     (the plain count), pgalloc_tag_get/pgalloc_tag_sub_pages stubs
     (the PAGE_ALLOC_TRACKING family — the prepare-copy precedent),
     the tracepoint stubs.
   - The pcp state: harness_boot_pageset (D19 — harness_pcp_init:
     high_min=high_max=0 / batch=1) — the free side shares it (the
     kernel's shared pageset — the commit/drain fragments run against
     the SAME pageset the alloc side's D19 pass-through uses).

4. **The X-attachment semantics (unchanged)**: the X run attaches to
   the NEXT Q (the existing M-B.11d-c stream order); W records do NOT
   receive X attachment. The W5 (LRU) scenario flow: Q1 (allocates P
   — the known head) → X <P> (attaches to Q2 — applied immediately
   before it — P allocated: not PageBuddy ✓) → Q2 (the attach
   target) → W <P> (the mark set at prepare time — the harness
   clears PG_lru; the model's lru_marked=true → unmark). The
   "Q1, X <P>, W <P>" flow (X trailing) is CAUGHT (the trailing X
   applies after W → the X check "not PageBuddy" fatal — the freed
   page). Recorded.

5. **The mirror (buddy_alloc_oracle_dump.rs)**: the unified record
   stream (Record::Q | Record::W); the marked-set tracking (the X
   runs insert; W consumes — `lru_marked = marked.remove(&pfn)` —
   the model's unmark fail-loud backstops a divergence); the P dump
   (from model.pcp()); the W conservation (allocated -= 2^order); the
   Q-only scenarios byte-identical (the restructure is
   output-neutral).

6. **The scenario families (the hand-derivations — FIRST)**:
   - W1: layout-back D21 loop (R layout → Q o0 → W → Q re-alloc →
     W — the runtime-owner loop over the boot-free state).
   - W2: synthetic merge (I records → Q adjacent → W — the buddy
     merge + the list-order observables).
   - W3: buddy_merge_likely head vs tail (the two branches — the F
     record's list order).
   - W4: the direct path (Q order 4 → W order 4 — split_large_buddy
     + the merge).
   - W5: the LRU mark → Q → W (the prepare-clear + the model-unmark
     balance — the point-4 flow).
   - W6: the high-order pcp (Q order 2/3 → W — the free_high state +
     the drain-1 bound — the resolution-3 observable).

7. **The decomposition**: d-c-1 (this design record) / d-c-2 (the
   generator + harness + scenarios + the oracle self-verification —
   the conservation + the loud checks) / d-c-3 (the mirror + the
   differential + the evidence + the close).

##### 3.11.2 addendum — the LANDED records (implementation + lessons)

1. **The citation corrections** (the frozen-line audit against the
   tree — the design's first-pass cites were off by a few lines in
   the free_pcppages_bulk internals): the drain's `list_last_entry`
   :1521 (not :1519) / `list_del` :1526 (not :1523) / the mt RE-READ
   :1523 (get_pfnblock_migratetype) / `count -= nr_pages; pcp->count
   -= nr_pages` :1527-1528 / `__free_one_page` :1530 (not :1527 —
   DIRECT call; order ≤ 3 < pageblock_order anyway) / the tracepoint
   :1531 / the round-robin scan :1509-1513 / the inner do-while
   :1517-1532. The commit body: the free_count accumulation
   :2909-2910 (not :2911-2912) / the FPI_NOLOCK early return
   :2912-2918 / the drain gate :2920-2922 / the drain loop
   :2924-2951. (The lesson: the design-record cites were transcribed
   from the M-B.12a analysis pass — the implementation pass re-verified
   each against the frozen tree; the corrected cites are in
   alloc.rs/generate_oracle.py/design/README consistently.)

2. **The first-pass slip 1 — the W-pfn parse convention**: the
   harness's first-pass W parse used `sscanf %lx` — reading "16" as
   0x16=22 instead of decimal 16. The corpus convention (the I/X
   records) is base 0 (decimal default, 0x prefix hex). Caught by the
   first differential run (the oracle echoed `W 16` for pfn 22 — the
   diff showed the W echo + the downstream F records diverging);
   corrected to `strtoul` base 0 (tokenized). The mirror's parse_num
   was already base 0 (the corpus side was right; the harness side
   was wrong — the differential's cross-check earned its keep).

3. **The first-pass discovery 2 — the free_count `>>= 1` IS
   observable**: the M-B.12b/c first pass recorded the alloc-side
   `rmqueue_pcplist`'s `free_count >>= 1` (:3418) as "vmstat-ish, not
   modeled" (the reduction). The P record's free_count field made the
   two-writer census actionable: the grep found BOTH writers (the
   free-side commit += :2909-2910 + the alloc-side >>= 1 :3418) —
   the halving IS observable between two Ws in the D21 loop (B1:
   free_count 1 after both Ws — W1 += 1 → 1; Q2 >>= 1 → 0; W2 += 1
   → 1). The reduction was LIFTED: the model now models the `>>= 1`
   in rmqueue_pcplist (alloc.rs); B1 pins it.

4. **The mirror's W-side setup** (the harness-parity reproduction —
   the memmap walk product): the pageblock mt map seed (the
   M-B.11b memmap_mt_walk :610-650 reproduction — per memory range ×
   populated zone, the clamped [lo, hi), the pageblock-aligned pfns →
   MIGRATE_MOVABLE — the walk writes MOVABLE throughout its domain;
   both families — the harness's memmap_init runs it in run_layout
   step 3) + the mobility gate (the build_all_zonelists product —
   vm_total < PAGEBLOCK_NR_PAGES * MIGRATE_TYPES → the flag — run_layout
   step 4; the 4MB corpus layouts trip it, the 8MB+ layouts enable).
   The W path READS the map (get_pfnblock_migratetype — the merge
   guard + the insert) → both seeds are required for the mirror's
   free_page to agree with the harness's frozen chain.

5. **The verification state**: cargo test -p buddy 114/114 (the
   mirror's sanity pins B1-B6 — the hand derivations pinned: B1 the
   D21 loop + free_count trajectory, B2/B3 the merge-likely
   TRUE/FALSE list-order pair, B4 the direct path's all-zero P, B5
   the X→Q→W flow, B6 the resolution-3 drain-1 bound + the
   free_count 4→8); the buddy-alloc DIFF-PASS 260 (23 scenarios) +
   buddy-free DIFF-PASS 558; the Q-only scenarios' dump output
   byte-identical (the unified-record restructure is output-neutral —
   the 176-line predecessor evidence maintained within the 260).

#### 3.11.3 M-B.12d — the payload integration (the flag-boot exercise + the boot matrix)

**Status: LANDED 2026-12-17** — the boot matrix ×8 DIFF-PASS
(reg ×4 strict protocol + flag ×4 meminfo/zonemap; 0
FERRINUX-PANIC-MODEL markers ×8 — the exercise passed ALL FOUR real
geometries); evidence `docs/evidence/mb12d-runtime-free-integration-
20261217/`.

1. **The exercise** (`mb12_allocator_exercise`, the payload bridge —
   inside the flag-gated `mb5c_memory_accounting`, immediately after
   `mb11_buddy_free_path` — the model seeded, the exercise is the
   runtime-owner readiness test at the real geometries): the
   deterministic Q/W sequence over the seeded allocation model —
   Q1/Q2 o0 (gfp 8 / flags 0 — the corpus-verified decode: mt 0
   UNMOVABLE / highest 2; the mt-0 request over the MOVABLE-seeded
   lists exercises the fallback family — the corpus-proven shape) →
   W o0 ×2 (the pcp path — commit + drain-1) → Q3 o2 → W o2 (the
   high-order pcp — the B6 resolution-3 bound) → Q4 o4 → W o4 (the
   DIRECT path — order > 3 bypasses the pcp — the B4 shape). The
   check level is the INVARIANTS (the expected pfns are
   geometry-dependent): the conservation (the D22: Σ listed + Σ
   allocated == pre_total after EVERY Q/W) + the pcp structure (the
   M-B.12c drain-1 bound: count == 0 ∧ lens_sum == 0 after every W)
   + the loop closure (Σ listed == pre_total ∧ allocated == 0 — the
   net-zero D21 shape). Every Q's Ok(Some) is a HARD expectation (the
   real geometries carry thousands of free pages — a None is a
   model/geometry mismatch). SILENT on success (D17); the runtime
   sentinels fail-loud (D16 — the AllocError family / the exhaustion /
   the conservation / the pcp structure — distinctive markers + HALT).

2. **The zonelist** (the build_zonerefs_node product — page_alloc.c:
   5839-5855 — the populated zones DESCENDING; the same construction
   the M-B.12c mirror uses). The `alloc_error_text` helper extraction
   (the alloc-seed sink sentinel reuses it — behavior-identical).

3. **THE FOOTPRINT FINDING — the model moved .bss → .data (the
   M-B.12b cause — NOT an M-B.12d regression)**: vs M-B.11d-d (bss
   1505K / rwdata 0K), M-B.12d is **bss 83K / rwdata 1421K** — the
   ~1.4 MiB `MB11_ALLOC_MODEL` moved from `.bss` (NOLOAD, zero-fold)
   to `.data` (PROGBITS, loaded). **The root cause**: M-B.12b added
   the `pcp: PcpState` field; `PcpState::new()` sets `batch:
   BOOT_PAGESET_BATCH` (= 1 — NON-ZERO). A `static` whose const
   initializer contains ANY non-zero byte is placed in `.data` (the
   initial data is loaded), NOT `.bss` (zero-filled) — the single
   non-zero `batch=1` byte pushes the ENTIRE model into `.data`.
   Pre-M-B.12b the model had no pcp field → all-zero const → `.bss`
   (the M-B.11d-d "const-zero fold"). M-B.12b/c never booted with the
   "Memory:" line (M-B.12b's smoke was reg-only; M-B.12c is
   library/oracle-only) — the shift surfaced only at M-B.12d (the
   first flag boot). **Correctness impact: NONE** — the `.data`
   placement is MORE robust for the pcp init (the `.data` section is
   LOADED with its initial values — `pcp.batch=1` is correctly
   present; the `.bss` placement would rely on the bootloader/QEMU
   zeroing — the payload has NO general `.bss` zeroing loop, entry32
   clears only `early_pgtable`). **Footprint impact** (benign,
   recorded): payload.bin ~110K → 1.5 MB (the `.data` 1456K ~99.9%
   zeros — objcopy dumps it); the on-disk image stays SMALL (gz_size
   25 KB — the zeros compress; image 35 KB); reserved 1652K → 1668K
   (+16K — the code growth 56K→71K + alignment; the model is covered
   by the image reservation either way — `ferrinux_image_end` follows
   `.bss`). **The compaction option** (a FOLLOW-UP candidate — NOT
   this unit): a library `new_zero()` (all-zero const → `.bss`) + a
   runtime `init_boot_pageset()` (the mb11 prep calls it before the
   mb12 exercise), OR explicit `.bss` zeroing in the entry code (the
   baseline head_64.S precedent) so `.bss` is protocol-reliably
   zeroed. BOTH trade the current robustness (the `.data` loads
   `batch=1` explicitly) for the footprint (1.5 MB → ~110K) — a
   separate engineering decision, recorded not actioned (M-B.12d
   scope = the integration + the matrix, complete + passing).
   **RESOLVED by M-B.12e (§3.11.4)**: the explicit `.bss`
   zeroing (entry32, the head_32.S:80-88 primitive) removed the
   QEMU reliance, and the model compaction (`new_zero()` + runtime
   `init_boot_pageset()`) restored the `.bss` placement — payload.bin
   1.5 MB → 74 KB (20x reduction).

4. **The verification**: the boot matrix ×8 (reg ×4 strict
   `compare_boot.py` DIFF-PASS vs the per-config reference goldens +
   flag ×4 `check_meminfo.py`/`check_zonemap.py` DIFF-PASS; the
   available+reserved == total identity HOLDS ×4; the TOTALs = the
   goldens; 0 sentinel markers ×8 — RAN-TO-END ×8); cargo test -p
   buddy 114/114; the buddy-alloc DIFF-PASS 260 + buddy-free 558
   (unchanged — the library unit touches no oracle surface in M-B.12d);
   the no_std payload build + clippy clean.

#### 3.11.4 M-B.12e — the BSS initialization fix + the model compaction

**Status: LANDED 2026-12-17** — resolves the M-B.12d footprint finding
(§3.11.3 point 3) + the latent `.bss`-init QEMU reliance. Evidence
`docs/evidence/mb12e-bss-init-compaction-20261217/`. Boot matrix ×8
DIFF-PASS + 0 markers; cargo test -p buddy 118/118; oracle 260 + 558
unchanged.

1. **The BSS initialization fix (explicit zeroing — no QEMU reliance)**:
   the payload had NO general `.bss` zeroing loop (entry32 cleared only
   `early_pgtable`); the `.bss` statics relied on the bootloader's /
   QEMU's zeroed RAM ("latent-benign by layout luck"). The fix: entry32
   clears `.bss` explicitly — the baseline head_32.S:80-88 primitive
   ("Clear BSS first so that there are no surprises"): `movl
   $ferrinux_bss_start, %edi; movl $ferrinux_bss_end, %ecx; subl %edi,
   %ecx; shrl $2, %ecx; xorl %eax, %eax; rep stosl`. **Placement safety**:
   at `cs_reloaded`, `esp = boot_stack_top` (the stack EMPTY — the
   :118-120 pushes were popped by the :120 `lretl`), so zeroing the
   `boot_stack` region (inside `.bss`, the `.boot_bss` tail) is harmless.
   **Addressing**: 32-bit flat (paging not yet on; ES = 0x18 flat) covers
   `.bss` (< 4 GiB). **Disassembly-verified** (the `rep stos` at
   0x1000036, correct operands). The `.bss` init is now
   protocol-guaranteed, NOT QEMU-dependent.

2. **The model compaction (`.data` → `.bss`)**: with `.bss` reliably
   zeroed, the `.bss` placement is viable — restoring the M-B.11d-d
   "const-zero fold" + the compact payload. The library additions
   (ADDITIVE — `new()` unchanged, the oracle/mirror/tests keep it):
   - `PcpState::new_zero()` — the all-zero pcp (batch=0; reuses `new()`'s
     array init, zeroes the pageset).
   - `BuddyAllocModel::new_zero()` — the all-zero model (`.bss`-foldable
     static).
   - `BuddyAllocModel::init_boot_pageset()` — the RUNTIME boot-pageset
     (high_min=high_max=0, batch=1 — page_alloc.c:6080-6082, the
     per_cpu_pages_init :6332-6352 runtime-state precedent). MUST
     precede any pcp read (`nr_pcp_free`'s `high < batch` branch :2801-
     2802 needs batch=1 for the drain-1 bound — the M-B.12a resolution 2).
   The payload: `MB11_ALLOC_MODEL` → `new_zero()` (`.bss`); `mb11` prep
   step 2b → `init_boot_pageset()` (before the mb12 exercise — the first
   pcp reader; the ordering guarantee). The pins P15-P18 (new_zero
   all-zero / init applies / new_zero+init == new / the drain-1 identical).

3. **The footprint resolution**: `MB11_ALLOC_MODEL` `d`→`b` (.data→.bss);
   `.data` 1456K→64 bytes; `.bss` 83K→1513K; **payload.bin 1531952
   (1.5 MB)→76160 (74 KB) — 20× reduction**; image 35968→33344; gz
   25573→22950. The Memory: m2048: 0K rwdata / 1505K bss (the M-B.11d-d
   placement restored); available+reserved == total HOLDS (2094960+1668
   = 2096628 — the TOTAL = the golden); reserved 1668K (vs M-B.11d-d's
   1652K = the M-B.12d code growth 56K→71K + alignment). The model is
   covered by the image reservation either way (`ferrinux_image_end`
   follows `.bss`).

4. **The verification**: cargo test -p buddy 118/118 (108 alloc-tests
   incl. P15-P18 + 1 alloc-dump + 1 free-dump + 8 free); the buddy
   no_std build + clippy 0 buddy-crate warnings; the buddy-alloc
   DIFF-PASS 260 + buddy-free 558 (unchanged — additive); the boot
   matrix ×8 (reg ×4 strict + flag ×4 meminfo/zonemap DIFF-PASS; 0
   markers ×8 — the exercise's drain-1 bound passed with the RUNTIME
   pageset + the model in `.bss`); the `.bss` zeroing disassembly-
   verified.

### 3.12 M-B.13 — the slab era (SLUB): design analysis

**Status: M-B.13a IN PROGRESS** — the initial scope recon is recorded
(PROGRESS work log 2026-12-17); this section is the full design
analysis (the architecture map + the slice scope + the reductions +
the observable surface + the decomposition). SLUB is ~12.6K lines
(mm/slub.c 10234 + mm/slab.h 962 + include/linux/slab.h 1461) with
v7.3.9's NOVEL sheaf-based per-CPU allocator — the largest subsystem
since the boot protocol. The design analysis is the ROADMAP; the
per-subunit implementation does the detailed chain reconstruction
(the M-B.11a/M-B.12a pattern, scaled to SLUB's size).

1. **The boot chain + the slice extension**: the current slice ends
   at `mem_init` (the Memory: print — mm_init.c:2669). The baseline
   continues: `mm_core_init` (mm_init.c:2641) → `memblock_free_all`
   (:2668 — the buddy, M-B.11b) → `mem_init` (:2669 — SLICE ENDPOINT)
   → **`kmem_cache_init` (mm_init.c:2670 — SLUB's entry)** → ... →
   `kmem_cache_init_late` (main.c:1133 — slab merge/sysfs/workqueue)
   → `vfs_caches_init` (main.c:1185 — the dentry/inode/files/... caches).
   **M-B.13 EXTENDS the slice past mem_init** into the slab init +
   the consumers. The payload's boot slice grows: the SLUB init runs
   over the SEEDED buddy model (the M-B.11d-d D21 handoff — the slab
   pages come from buddy via `alloc_slab_page` → `alloc_pages`).

2. **The architecture map** (the source recon):
   - **`struct kmem_cache`** (slab.h:240): the cache descriptor —
     `cpu_sheaves` (slub_percpu_sheaves __percpu — the v7.3.9 per-CPU
     layer), `flags`, `size`/`object_size`/`offset`/`align` (the object
     geometry), `sheaf_capacity`, `oo`/`min` (kmem_cache_order_objects
     — the slab order), `allocflags` (gfp), `refcount`, `ctor`, `name`,
     `list`, `kobj` (sysfs), `per_node[MAX_NUMNODES]`
     (kmem_cache_per_node_ptrs), `cpu_stats` (SLUB_STATS unset).
   - **`struct slab`** (slab.h:116): the slab descriptor — `objects`
     (the object count), `counters` (frozen/inuse/flags), `slab_cache`.
   - **The sheaf per-CPU layer** (v7.3.9 NOVEL — slub.c:430-453):
     `struct slab_sheaf` (the `objects[]` flexible array — the LIFO
     object cache + `capacity`/`cache`/`size`); `struct
     slub_percpu_sheaves` (per-CPU: `main` sheaf + `spare` + `rcu_free`
     + `local_trylock_t lock`); the refill/flush machinery
     (`refill_sheaf` :2877, `sheaf_flush_main` :2946,
     `__pcs_replace_empty_main`, `__alloc_empty_sheaf` :2808).
   - **`struct kmem_cache_node`** (slub.c:456): the per-node partial
     list (`nr_partial`, `partial` list_head; SLUB_DEBUG `full`/
     `nr_slabs`/`total_objects` — debug off by default).
   - **The allocation path**: `kmem_cache_alloc` → `slab_alloc_node`
     (slub.c:4975) → `slab_pre_alloc_hook` → `kfence_alloc` (kfence
     unset) → `apply_strict_numa_policy` → **`alloc_from_pcs`
     (:4833 — the per-CPU FAST path: trylock the sheaves, if
     `main->size == 0` refill (`__pcs_replace_empty_main`), pop
     `objects[size-1]` (LIFO), `size--`, unlock)** → if NULL,
     **`___slab_alloc` (:4539 — the SLOW path: per-CPU partial → node
     partial → `allocate_slab` :3447 → `alloc_slab_page` →
     `alloc_pages` → BUDDY)** → `slab_post_alloc_hook` (memcg unset).
   - **The deallocation path**: `kfree`/`kmem_cache_free` → the sheaf
     push (per-CPU) OR the node partial (sheaf full / flush) →
     `sheaf_flush_main` / `__sheaf_flush_main_batch` → the node lists.
   - **The slab geometry**: `calc_slab_order` (slub.c:~7760) — the
     order selection (`slub_min_order` 0, `slub_max_order` =
     PAGE_ALLOC_COSTLY_ORDER 3 — SLUB_TINY unset); `oo_objects`/
     `oo_order`; the object size/align/redzone (SLUB_DEBUG off).
   - **The init chain** (`kmem_cache_init` slub.c:8741): the boot
     caches (`create_boot_cache` kmem_cache_node + kmem_cache) →
     `slab_state = PARTIAL` → `bootstrap` (switch boot→real caches) →
     `setup_kmalloc_cache_index_table` + `create_kmalloc_caches` (the
     kmalloc-* caches) → `bootstrap_kmalloc_sheaves` →
     `init_freelist_randomization` (DISABLED) → `cpuhp_setup_state_
     nocalls` → **`pr_info("SLUB: HWalign=%d, Order=%u-%u,
     MinObjects=%u, CPUs=%u, Nodes=%u")`**.

3. **The observable surface (THE differential targets)**:
   - **THE boot line** (in the reference golden — verified):
     `[ 0.079371] SLUB: HWalign=64, Order=0-3, MinObjects=0, CPUs=4,
     Nodes=1`. The inputs: `cache_line_size()` = L1_CACHE_BYTES = 64
     (L1_CACHE_SHIFT 6 — arch/x86/include/asm/cache.h:9);
     `slub_min_order` 0 / `slub_max_order` 3 (PAGE_ALLOC_COSTLY_ORDER);
     `slub_min_objects` 0; `nr_cpu_ids` 4 (the harness smp=4);
     `nr_node_ids` 1 (single node). **This line is the payload
     differential target** (the slice extension produces it).
   - **The allocation/deallocation behavior**: the oracle differential
     (the M-B.11c-c/M-B.12c pattern — hand-derivations FIRST, the
     frozen fragments, the mirror byte-identical). The object
     addresses, the slab orders, the per-CPU sheaf states, the node
     partial lists — the observable allocation semantics.
   - **The consumers** (vfs_caches_init): the dentry/inode/files/...
     cache creation (the KMEM_CACHE macro) — the cache geometry +
     the allocation behavior.

4. **The reductions (the config pins + the boot slice)**:
   - CONFIG_SLUB=y; **MEMCG unset** (no memcg hooks —
     memcg_slab_post_alloc_hook / obj_exts dead); **SLAB_FREELIST_
     RANDOM unset** (init_freelist_randomization no-op); **SLAB_
     FREELIST_HARDENED unset** (no freelist pointer obfuscation);
     **SLUB_STATS unset** (cpu_stats dead); **SLUB_DEBUG=y but
     SLUB_DEBUG_ON unset** (the debug paths compiled, off by default —
     red_zone/poison/check dead unless enabled); SLAB_MERGE_DEFAULT=y
     (slab merging — observability TBD per subunit); SYSFS=y (the slab
     sysfs interface — kobj; observability TBD — the sysfs emission is
     likely out of the boot slice's scope).
   - **Single-threaded BSP** (the early boot — the per-CPU sheaves are
     per-CPU but the boot executes on the BSP; nr_cpu_ids=4 is the
     CONFIGURED count, the per-CPU state is BSP-local in the slice).
   - **Single node** (nr_node_ids=1 — the per_node[MAX_NUMNODES] +
     kmem_cache_node reduce to node 0).
   - **kfence unset** (kfence_alloc dead); **SLAB_TINY unset**
     (slub_max_order = PAGE_ALLOC_COSTLY_ORDER 3).

5. **The decomposition (the dependency order — ALL scopes required;
   sequencing is the engineering decision)**:
   - **M-B.13a** (this analysis): the architecture map + the scope +
     the reductions + the observable surface + the decomposition.
   - **M-B.13b**: the SLUB core library — the data structures
     (kmem_cache, slab, sheaf, per-CPU, node) + the slab geometry
     (calc_slab_order, oo, cache_line_size, the object size/align) +
     the init chain (kmem_cache_init: boot caches, bootstrap, kmalloc
     caches) + **the "SLUB:" line** (the first observable). The
     detailed chain reconstruction (the create_boot_cache/bootstrap/
     create_kmalloc_caches fragments).
   - **M-B.13c**: the sheaf per-CPU allocator + the allocation path
     (alloc_from_pcs fast, ___slab_alloc slow, allocate_slab →
     alloc_slab_page → buddy) + the deallocation path (the sheaf push,
     the node partial, the flush). The buddy interaction (the slab
     pages from the seeded model).
   - **M-B.13d**: the oracle differential (the M-B.11c-c/M-B.12c
     pattern — the frozen SLUB fragments + the harness + the hand-
     derivations + the mirror).
   - **M-B.13e**: the payload integration + the boot matrix (the slice
     extension past mem_init — the SLUB init over the seeded buddy
     model + the "SLUB:" line differential + the boot matrix ×8).
   - **M-B.13f**: the real consumers (vfs_caches_init — the
     dentry/inode/files/... caches; the KMEM_CACHE geometry + the
     allocation behavior).
   - The decomposition REFINES per subunit (the M-B.11d-d pattern —
     the sub-unit boundaries adjust to the source reality).

    - **Refinement (2026-12-17, M-B.13b landing)**: M-B.13b's
      DERIVABLE surface is complete — the geometry core, the cache
      descriptor, `calculate_sizes`/`calculate_sheaf_capacity` + the
      kmalloc bucket tables, the "SLUB:" banner + tunables, and the
      boot-cache + kmalloc-cache creation geometry (all pins; the
      boot-cache inputs are reference-binary disassembly facts —
      `docs/evidence/mb13b-boot-cache-geometry-20261217/`). The
      remaining init-chain fragments (`bootstrap`, the
      `create_kmalloc_caches` wiring, `bootstrap_kmalloc_sheaves`,
      the `kmem_cache_init` sequence assembly) all depend on the
      allocation machinery (`kmem_cache_zalloc` → `allocate_slab` →
      `alloc_slab_page` → buddy) → they are sequenced into M-B.13c
      per the refinement clause above.

6. **The open items (to resolve by source analysis per subunit —
   recorded, NOT user questions)**: (1) the sheaf refill/flush/RCU
   machinery's full chain (the v7.3.9 novelty — the deepest
   complexity); (2) the slab merging (SLAB_MERGE_DEFAULT=y — the
   boot-time observability + the merge semantics); (3) the sysfs
   interface (kobj — likely out of the boot slice's scope; the cache
   creation is, the sysfs emission may not be); (4) the kmalloc cache
   index table + the kmalloc-* cache geometry; (5) the SLUB_DEBUG
   compiled-but-off paths (the reduction boundary); (6) the consumer
   caches' geometry (dentry/inode object sizes). Each resolves by the
   subunit's chain reconstruction (the differential is the authority).

7. **The struct-page coupling (M-B.13b refinement — the page-model
   reconciliation, DERIVED from source)**: the baseline SLUB's
   `struct slab` (slab.h:116-134) is a VIEW OVER `struct page` — the
   `SLAB_MATCH` static asserts (slab.h:136-147) pin the field offsets
   to `struct page` (flags / compound_info=slab_cache / _refcount);
   `__free_slab` (slub.c:3522-3537) does `struct page *page =
   slab_page(slab); compound_order(page); free_frozen_pages(page,
   order)` — the slab IS the folio's first page, and the slab alloc/
   free goes through the PAGE allocator (buddy) + the page metadata
   (page_type / refcount / mapping). **The slice's buddy model is
   PFN-BASED** (the M-B.11 D16 representation: per-(zone,order,mt)
   block lists of pfns; the M-B.11d-b page-state table is a
   counter-only pageblock map — NO struct-page table). **The modeling
   decision (derived)**: the SLUB model is PFN-LEVEL — a slab = a
   pfn RANGE (the order-N buddy allocation) + a slab-metadata entry
   (the slab_cache, the freelist, the inuse/objects counters — a
   side table keyed by the slab's base pfn, NOT a struct-page view);
   an object = a byte OFFSET within the slab's pfn range
   (`slab_address` = base_pfn << PAGE_SHIFT; object i at
   slab_address + i*stride, the baseline's object layout). This
   REPRODUCES the observable behavior (the object addresses, the
   slab alloc/free ↔ buddy interaction, the "SLUB:" line) with the
   slice's pfn-based representation — the struct-page fields are
   INTERNAL metadata the baseline uses; the pfn-level model tracks
   the same state in a side table. The fidelity authority is the
   differential (the oracle runs the frozen struct-page SLUB; the
   mirror runs the pfn-level model; the observable outputs match).
   The struct-page view is an implementation detail the mission's
   "preserve observable behavior" permits rerepresenting (the
   AGENTS.md ABI/behavior contract is about OBSERVABLE semantics, not
   the internal C representation). **Consequence for the page
   model**: the slice will need a slab-metadata table (the pfn-level
   slab state) — a NEW surface M-B.13b introduces (recorded; the
   struct-page table itself stays out of scope — the pfn-level model
   does not require it).

### 3.13 M-B.13c — the sheaf allocator + the alloc/free paths: design
### analysis (2026-12-17 — the source reconstruction; implementation
### subunits c.1-c.4 follow)

**Status: analysis LANDED; M-B.13c.1 (the slab allocation core)
LANDED 2026-12-17 — `src/gfp.rs` + `src/slab.rs` + the 16 pins
(G1-G2/A1/S1-S3/R1/N1/V1/AL1-AL3/F1-F2/FR1/X1); M-B.13c.2 (the sheaf
layer + the alloc path + the free core the alloc path calls) LANDED
2026-12-17 — `src/sheaf.rs` + the 12 pins (SH1-SH12); M-B.13c.3 (the
pcs-level free path) LANDED 2026-12-17 — `src/free.rs` + the 7 pins
(SF1-SF7); the c.2/c.3 decomposition REFINED (the leaf dependency
circular — the flush/free core merged into c.2; c.3 = the pcs-level
free path — landed); M-B.13c.4 (the init-chain wiring) LANDED 2026-12-17
— `src/init_chain.rs` + the 12 pins (IC1-IC9); the c.2/c.3 decomposition
REFINED (the leaf dependency circular — the flush/free core merged into
c.2; c.3 = the pcs-level free path — landed); the bulk family + kfree_nolock
+ the hotremove teardown + the rcu batching + slab_ksize DEFERRED (M-B.13f /
out of slice — recorded at src/free.rs); M-B.13c COMPLETE.**
The decomposition below is the derived dependency order (the M-B.13a
pattern). The full object-flow reconstruction from the frozen baseline
(v7.3.9 `d88db0afbbce`):

1. **The allocation flow** (`kmem_cache_alloc` → `slab_alloc_node`
   slub.c:4975): `slab_pre_alloc_hook` (flags &= gfp_allowed_mask;
   might_alloc; should_failslab — FAILSLAB off) → `kfence_alloc`
   (KFENCE off → NULL) → `apply_strict_numa_policy` (static key off →
   node unchanged) → **`alloc_from_pcs`** (4833 — the FAST path:
   `local_trylock(&s->cpu_sheaves->lock)`; `pcs->main->size == 0` →
   `__pcs_replace_empty_main` (4720); pop `objects[main->size - 1]`
   — LIFO from the TAIL; `size--`) → on NULL → **`___slab_alloc`**
   (4539 — the SLOW path: `get_from_partial` (node partial detach +
   freelist take) → `new_slab` (→ `allocate_slab` 3447 →
   `alloc_slab_page` 3339 → buddy; the order fallback oo → s->min on
   failure + ORDER_FALLBACK) → `alloc_from_new_slab` (4484 — takes
   `count` objects, `slab->inuse = count`, `build_slab_freelist` chains
   the rest, `add_partial` head) → `slab_out_of_memory` on total
   failure) → `maybe_wipe_obj_freeptr` (4475 — init_on_free off →
   no-op) → `slab_post_alloc_hook` (init_on_alloc DEFAULT off; KASAN/
   memcg off → zeroing ONLY on __GFP_ZERO).

2. **The free flow** (`kmem_cache_free` 6704): `virt_to_slab(x)`
   (address → slab; the model: the side-table pfn-range lookup) → the
   hardening/debug check branch DEAD (FREELIST_HARDENED off;
   kmem_cache_debug_flags → __slub_debug_enabled false) →
   `slab_free(s, slab, x)` dispatcher → FAST: **`free_to_pcs`** (6096
   — trylock; `main->size == sheaf_capacity` →
   `__pcs_replace_full_main` (5972 — spare swap / barn exchange /
   flush); push `objects[main->size++]` — LIFO to the TAIL) → SLOW:
   `__slab_free` (5801 — the detached-freelist chain + the slab state
   transitions + the node lists + the possible `__free_slab` → buddy)
   + `__kmem_cache_free_bulk` (7312 — `build_detached_freelist` groups
   by slab → `__slab_free`) + `kmem_cache_free_bulk`/`slab_free_bulk`
   (cache_has_sheaves → `free_to_pcs_bulk` 6444).

3. **The sheaf lifecycle**: `struct slab_sheaf` (slub.c:430-438 —
   the union 16 (rcu_head / barn_list / llnode / {capacity,
   pfmemalloc}) + `cache` 8 + `size` 4 + `node` 4 → `objects[]` at
   offset **32** — the pinned SLAB_SHEAF_OBJECTS_OFFSET ✓);
   `struct slub_percpu_sheaves` (440-444 — lock + `main` + `spare` +
   `rcu_free`); `struct node_barn` (421-428 — lock + sheaves_full +
   sheaves_empty + sheaf_partial + nr_full + nr_empty;
   MAX_FULL_SHEAVES/MAX_EMPTY_SHEAVES 10/10, slub.c:418-419).
   `init_percpu_sheaves` (7804 — per POSSIBLE cpu:
   `!s->sheaf_capacity` → the shared static zero-size
   `bootstrap_sheaf` (fast paths back off via `cache_has_sheaves`);
   else `alloc_empty_sheaf(s, GFP_KERNEL, ...)` — the sheaf memory is
   KMALLOC'd (struct_size_t(slab_sheaf, objects, cap) = 32 + cap*8 ≤
   512 → the kmalloc-512 bucket) — **the init-time buddy consumption
   includes 4 (possible CPUs, smp=4) sheaf kmalloc allocations per
   cache**). `refill_sheaf` (2877 — to_fill = capacity - size →
   `refill_objects` (7480): `__refill_objects_node` (7361 — local
   partial bulk detach (`get_partial_node_bulk`) → per slab
   `get_freelist_nofreeze` (4448 — cmpxchg-detach the whole chain,
   inuse = objects) → copy the chain FIFO into the sheaf array →
   overflow: `__slab_try_return_freelist` optimistic or walk-to-tail
   `__slab_free`; leftover slabs spliced back to partial) →
   `__refill_objects_any` (7435 — cross-node; NUMA=y but SINGLE node →
   no-op; `remote_node_defrag_ratio` 1000 + `get_cycles() % 1024 >
   1000` racy skip — recorded) → `new_slab` loop until min).
   `__pcs_replace_empty_main` (4720 — cache_has_sheaves gate → spare
   swap → `barn_replace_empty_sheaf` (3230 — full-out/empty-in,
   nr_full--/nr_empty++) → else alloc_empty_sheaf + refill (+ the
   `gfp | __GFP_NOMEMALLOC | __GFP_NOWARN`) → the install/race
   recovery). `__pcs_replace_full_main` (5972 — spare swap when
   spare->size < capacity → `barn_replace_full_sheaf` (3263 — -E2BIG
   at nr_full ≥ 10 / -ENOMEM at nr_empty == 0) → the flush/alloc_empty
   paths). The flush family (2918-2996 — `__sheaf_flush_main_batch`:
   batch = min(PCS_BATCH_MAX 32, size); takes the TAIL batch; unlock;
   `__kmem_cache_free_bulk`; `sheaf_flush_main`/`sheaf_try_flush_main`
   loop; `sheaf_flush_unused` 2984). The rcu_free path (call_rcu
   batching — the kfree_rcu consumers; DEFERRED with tracking —
   open item).

4. **The freelist machinery**: `struct freelist_counters` (slab.h:83-
   113 — `freelist` head + `counters` {inuse:16, objects:15, frozen:1
   + the 64bit opt bits} + the u128 `freelist_full_t` ABA-combined
   form — `system_has_freelist_aba()` = 64bit + cmpxchg128 RUNTIME
   CPU feature; `do_kmem_cache_create` sets `__CMPXCHG_DOUBLE` when
   available; the single-threaded model: the lock discipline is
   outcome-inert — recorded). `__slab_update_freelist` (703 —
   cmpxchg fast / irq-save slow — both the same logical transition).
   `struct slab_obj_iter` (239 — pos + start; the FREELIST_RANDOM
   fields compiled out) + `next_slab_obj` (3674 —
   `setup_object(s, start + pos++ * s->size)` — SEQUENTIAL;
   `setup_object` (2796 — debug/kasan/ctor hooks; ctor None for the
   boot/kmalloc caches → identity) + `build_slab_freelist` (3699 —
   nr = objects - inuse; head = the first free object; the chain via
   `set_freepointer`; tail NULL) + `get/set_freepointer` (558/569 —
   object + s->offset; FREELIST_HARDENED off → the encode/decode
   IDENTITY (532/545)). `get_freelist_nofreeze` (4448 — detach the
   whole chain: new.freelist = NULL, new.inuse = objects; count =
   objects - inuse).

5. **The page interaction**: `alloc_slab_page` (3339 — order =
   oo_order(oo); the allow_spin/node branches →
   `alloc_frozen_pages_nolock(0 /* __GFP_COMP implied */, node, order)`
   / `alloc_frozen_pages(flags, order)` / `__alloc_frozen_pages(...)`;
   `__SetPageSlab`; the pfmemalloc check) — the model: the buddy
   crate's `get_page_from_freelist(zonelist, order, flags, ac)` +
   `prepare_alloc_context(gfp)` (the M-B.11/M-B.12 handoff; the
   zonelist = the populated zones DESCENDING — the M-B.10 product).
   `allocate_slab` (3447 — `flags &= gfp_allowed_mask; flags |=
   s->allocflags`; `alloc_gfp = (flags | __GFP_NOWARN | __GFP_NORETRY)
   & ~__GFP_NOFAIL`; the DIRECT_RECLAIM && order > min-order →
   `| __GFP_NOMEMALLOC & ~__GFP_RECLAIM`; the min-order fallback;
   `slab->counters = 0`; `slab->objects = oo_objects(oo)`;
   `slab->slab_cache = s`; `account_slab` (memcg off → the vmstat
   `mod_node_page_state(NR_SLAB_RECLAIMABLE|UNRECLAIMABLE, PAGE_SIZE <<
   order)` — OBSERVABLE via meminfo post-init — M-B.13e)).
   `__free_slab` (3519+ — `compound_order`; `__slab_clear_pfmemalloc`;
   `page->mapping = NULL`; `__ClearPageSlab`; `free_frozen_pages(page,
   order)` → buddy) + `unaccount_slab` (the vmstat minus).
   `new_slab` (3507 — GFP_SLAB_BUG_MASK fixup + the ctor/__GFP_ZERO
   WARN + `flags &= GFP_RECLAIM_MASK | GFP_CONSTRAINT_MASK`).

6. **The init-chain sheaf pieces**: `early_kmem_cache_node_alloc`
   (7852+ — the manual node-0 slab for kmem_cache_node during
   bootstrap — "No kmalloc_node yet so do it by hand");
   `bootstrap_cache_sheaves` (8668+ — finish the sheaves for the
   bootstrap caches — capacity via `calculate_sheaf_capacity(empty
   args)`); `bootstrap_kmalloc_sheaves` (the kmalloc caches' sheaf
   fill — "sheaves and barns are allocated by kmalloc");
   `init_freelist_randomization` (FREELIST_RANDOM off → no-op); the
   `slab_state` enum (slab.h:389-394 — DOWN 0 / PARTIAL 1 / UP 2 /
   FULL 3; the disassembly-verified PARTIAL store between the boot
   caches; `create_kmalloc_caches` sets UP — slab_common.c:1052).

7. **The reference-config reductions** (config-verified): single-
   threaded BSP (the trylocks always succeed; the allow_spin
   distinction outcome-inert; the per-CPU sheaves EXIST for all
   possible CPUs (4 — smp=4; the init consumes their kmalloc) but
   only the BSP's is touched); single node (NUMA=y → the cross-node
   paths compile but no-op: numa_mem_id() = 0; the barn per node 0);
   SLUB_DEBUG compiled/OFF (kmem_cache_debug false → the
   alloc_from_new_slab debug branch dead; setup_*_debug no-ops; no
   redzone/poison/store_user/consistency); FREELIST_RANDOM off
   (sequential iter); FREELIST_HARDENED off (identity encode/decode;
   the kmem_cache_free hardening branch dead); MEMCG/KASAN/KFENCE/
   KMEMLEAK/KCSAN/DEBUG_OBJECTS/LOCKDEP/PROVE_LOCKING/DEBUG_SPINLOCK/
   FAILSLAB/PARTITION_*/SLAB_BUCKETS/INIT_ON_ALLOC/INIT_ON_FREE/DMA_
   BOUNCE all unset (the hooks no-op; no zeroing unless __GFP_ZERO);
   the boot caches (SLAB_NO_SHEAVES → sheaf_capacity 0 →
   cache_has_sheaves false → the fast paths back off → ALL their
   allocations go the slow path — the 39 kmalloc-descriptor zallocs
   during create_kmalloc_caches included); pfmemalloc normally false;
   SLAB_MERGE_DEFAULT=y — the merging applies to the RUNTIME
   kmem_cache_create path (M-B.13f consumers); the bootstrap path
   (boot/kmalloc caches) does NOT merge (open item 2 → M-B.13f).

8. **The representation decisions (the pfn-level model — extends
   §3.12 point 7)**:
   - **The slab side table**: `[SlabEntry; SLAB_CAP]` keyed by the
     base pfn — {allocated, base_pfn, cache_id, order, objects,
     inuse, frozen, on_partial, pfmemalloc, freelist_head: i32 (-1 =
     NULL), next: [i32; MAX_OBJS_PER_SLAB]}.
   - **The freelist in INDEX SPACE**: the chain nodes = the object
     indices; `next[idx]` = the next index (-1 NULL). The baseline
     stores the next pointer INSIDE the object (at object +
     s->offset); the model's next-array is the faithful observable
     counterpart (the returned addresses derive from the chain ORDER,
     which the index space reproduces exactly; `freeptr_outside_
     object` (offset ≥ inuse — the RCU/ctor caches) handled
     identically).
   - **MAX_OBJS_PER_SLAB = 512** — the slice's cache geometries: the
     max objects/slab = kmalloc-8 order 0 = 4096/8 = 512
     (`calculate_order` never picks a higher order for small objects
     — min_order 0, waste 0); the consumer geometries (M-B.13f)
     RE-VERIFY the bound; a fail-loud overflow guard (no silent
     truncation).
   - **The object identity**: the byte address = (base_pfn <<
     PAGE_SHIFT) + idx × stride (u64) — what the differential
     compares; the sheaf `objects[]` = [u64; SHEAF_CAP] addresses;
     the slab↔object conversions at the boundaries.
   - **The cache registry**: `[KmemCache; CACHE_CAP]` + the cache_id
     (the registry index — the baseline's `slab->slab_cache` pointer
     counterpart); the KmemCache instances owned by the registry.
   - **The sheaf storage**: per cache — the per-CPU sheaves (the
     POSSIBLE-CPU count 4 allocated at init — the buddy consumption
     charged; only the BSP's touched) + spare/rcu_free slots; the
     sheaf = {cache_id, size, capacity, node, pfmemalloc, objects:
     [u64; SHEAF_CAP]}; SHEAF_CAP bound 64 (calculate_sheaf_capacity
     max 60; fail-loud); **the sheaf memory's kmalloc consumption is
     charged to the buddy** (alloc_empty_sheaf → kmalloc(32 + cap*8)
     → the kmalloc-512 bucket → its slab → buddy).
   - **The barn/node lists**: node_barn {sheaves_full/sheaves_empty
     fixed lists, sheaf_partial, nr_full, nr_empty}; kmem_cache_node
     {nr_partial, partial: the slab-id list} — fixed-capacity arrays
     + heads (the model-scale bounds, fail-loud).
   - **The locking**: none (single-threaded BSP — the trylock/lock
     semantics outcome-equivalent; recorded).
   - **The vmstat accounting**: the model tracks the slab vmstat
     deltas (NR_SLAB_RECLAIMABLE vs UNRECLAIMABLE per
     cache_vmstat_idx — SLAB_RECLAIM_ACCOUNT) — observable via the
     post-init meminfo (M-B.13e).
   - **The rcu_free/call_rcu path**: DEFERRED with tracking (the
     kfree_rcu consumers — M-B.13f decides; open item).

9. **The decomposition (the derived dependency order)**:
   - **M-B.13c.1 — the slab allocation core**: the side table + the
     object addressing + the cache registry skeleton +
     alloc_slab_page → buddy (the gfp composition — allocate_slab's
     alloc_gfp; the order fallback oo → min) + allocate_slab
     (counters/objects/slab_cache; the vmstat) + the freelist build
     (the iter/next_slab_obj/build_slab_freelist/set_freepointer
     identity; get_freelist_nofreeze; __slab_update_freelist
     index-space) + alloc_from_new_slab + __free_slab → buddy free +
     the unaccount. Pins: the pfn selection from the seeded buddy,
     the order fallback, the object address sequences, the chain
     build, the vmstat deltas.
   - **M-B.13c.2 — the sheaf layer + the alloc path**: the sheaf
     structs + the per-CPU sheaves (the possible-CPU count) + the
     barn + the node partial lists + init_percpu_sheaves (+ the
     bootstrap_sheaf) + alloc_from_pcs + __pcs_replace_empty_main +
     refill_sheaf/refill_objects/__refill_objects_node (+ the
     new_slab loop) + get_from_partial_node/get_partial_node_bulk +
     alloc_from_new_slab integration + slab_alloc_node/___slab_alloc
     + alloc_empty_sheaf (the kmalloc charging!) +
     early_kmem_cache_node_alloc. Pins: the fast/slow path sequences,
     the sheaf swap/barn exchanges, the refill order (the FIFO copy
     → the LIFO pop), the partial detach/return.
   - **M-B.13c.3 — the free path**: kmem_cache_free + virt_to_slab
     (the address → slab lookup) + the slab_free dispatcher +
     free_to_pcs + can_free_to_pcs + __pcs_replace_full_main +
     __pcs_install_empty_sheaf + the flush family (the batch 32 /
     sheaf_flush_main / sheaf_try_flush_main / sheaf_flush_unused) +
     __kmem_cache_free_bulk + build_detached_freelist + __slab_free
     (the state transitions — add_partial/add_full/remove_partial/
     set_node_partial_state) + __slab_try_return_freelist +
     slab_free_bulk/kmem_cache_free_bulk. Pins: the push/flush
     sequences, the detached-freelist grouping, the state
     transitions, the buddy return.
   - **M-B.13c.4 — the init-chain wiring**: bootstrap +
     bootstrap_cache_sheaves + bootstrap_kmalloc_sheaves +
     create_kmalloc_caches (the 39 descriptor zallocs from the boot
     kmem_cache — the slow path → buddy) + the kmem_cache_init
     assembly (the slab_state DOWN → PARTIAL → UP transitions; FULL
     — when: c.4 verifies) + the banner emission point. Pins: the
     full init sequence, the buddy consumption profile, the "SLUB:"
     line position.

10. **The open items (resolve per subunit — recorded, NOT user
    questions)**: (i) the slab_free dispatcher + __slab_free full
    body (5801+) — c.3; (ii) get_from_partial_node/get_partial_
    node_bulk full bodies (3820-4030) — c.2; (iii)
    build_detached_freelist + slab_free_bulk + __slab_try_return_
    freelist — c.3; (iv) bootstrap_kmalloc_sheaves +
    bootstrap_cache_sheaves full bodies (8668+) — c.4; (v)
    get_barn/cache_has_sheaves/alloc_flags_allow_spinning/
    SLAB_ALLOC_DEFAULT/SLAB_FREE_* — c.2/c.3; (vi)
    alloc_empty_sheaf/__alloc_empty_sheaf full bodies (2808-2870) —
    c.2; (vii) __pcs_install_empty_sheaf — c.3; (viii) the
    possible-CPU sheaf count verification (smp=4 → 4 sheafs/cache —
    the init buddy consumption) — c.2/c.4; (ix) the rcu_free/call_rcu
    path — deferred, M-B.13f decides; (x) the slab merging
    (SLAB_MERGE_DEFAULT=y) — M-B.13f; (xi) the __CMPXCHG_DOUBLE
    runtime CPU capability — recorded, outcome-inert single-threaded;
    (xii) the vmstat/meminfo observability post-init — M-B.13e;
    (xiii) the remote_node_defrag_ratio get_cycles() racy skip —
    single-node no-op, recorded; (xiv) early_kmem_cache_node_alloc
    full body (7852+) — c.4.

### 3.14 M-B.13d — the SLUB oracle differential: design analysis (2026-12-17)

**Status: analysis LANDED 2026-12-17; the harness build PENDING (the
decomposition below — d.1/d.2/d.3).**

The M-B.11b/c-c + M-B.12c C-oracle pattern applied to the slab era:
the frozen SLUB code extracted verbatim (anchor + brace-balance, the
provenance discipline — `out/provenance.json`: the anchor / the line
range / the sha256 / the IS_ENABLED set pinned against the reference
`.config`) compiled as a host harness, run over a SHARED scenario
corpus; the Rust SLUB mirror (`mm/slub/` — the c.1-c.4 model) runs
the SAME corpus; the two dumps byte-diffed (identical = DIFF-PASS).
The buddy oracle verifies the page allocator; THIS verifies the slab
allocator's observable behavior against the frozen original (AGENTS.md:
the original defines the specification; the differential is the
resolution mechanism — the oracle is test-only tooling, never enters
the kernel build).

1. **The differential surface (what is compared)**: the slab-allocator
   observable state after each scenario operation — the cache registry
   (the geometry: the name/size/flags/align/oo/min/capacity/min_partial),
   the slab table (the base pfn / the order / the objects / the inuse /
   the on_partial / the cache_id / the freelist head + the chain), the
   node partial lists, the sheaf pool (the slot / the size / the
   capacity / the objects) + the per-CPU main/spare, the barns, and
   the allocation/free operation results (the returned object
   addresses; the free-path accounting). The init-chain consumption
   profile (the §3.13 ic6 equivalent — the buddy blocks, the slab
   inuse, the sheaf/barn counts, the vmstat) is the anchor family.

2. **The fragment inventory (~55-65 functions — the buddy scale)**:
   grouped by path (the dependency order — C requires the definition
   before the use):
   - GEOMETRY/HELPERS: calculate_alignment, calculate_sizes,
     calculate_sheaf_capacity, calculate_min_partial, oo_make/
     oo_objects/oo_order, the kmalloc bucket tables (kmalloc_info /
     the size index — slab_common.c), gfp primitives (gfp_zone /
     gfp_migratetype), the list primitives.
   - INIT CHAIN: kmem_cache_init, create_boot_cache, bootstrap,
     bootstrap_cache_sheaves, bootstrap_kmalloc_sheaves,
     early_kmem_cache_node_alloc, init_kmem_cache_nodes,
     init_kmem_cache_node, do_kmem_cache_create, create_kmalloc_caches,
     new_kmalloc_cache, create_kmalloc_cache, init_percpu_sheaves.
   - SLAB CORE: allocate_slab, alloc_slab_page (:3339-3364 — the
     buddy-backend call site — see §4 below), new_slab,
     alloc_from_new_slab, build_slab_freelist, init_slab_obj_iter /
     next_slab_obj, __add_partial / add_partial / remove_partial /
     get_first_partial, inc_slabs_node / dec_slabs_node.
   - ALLOC PATH: kmem_cache_alloc(_node), slab_alloc_node,
     alloc_from_pcs, __pcs_replace_empty_main, ___slab_alloc,
     get_from_partial / get_from_partial_node / get_partial_node /
     get_partial_node_bulk, refill_sheaf / refill_objects /
     __refill_objects_node, __alloc_empty_sheaf / alloc_empty_sheaf /
     free_empty_sheaf, the barn ops (get/put_empty/full,
     replace_empty/full).
   - FREE PATH: kmem_cache_free, slab_free, free_to_pcs,
     can_free_to_pcs, __pcs_replace_full_main, __pcs_install_empty_
     sheaf, __slab_free, __slab_try_return_freelist,
     build_detached_freelist, the flush family (__sheaf_flush_main_
     batch / sheaf_flush_main / sheaf_try_flush_main).
   The extraction asserts the occurrence counts + the IS_ENABLED set
   (the generator's loud-failure discipline — the buddy precedent).

3. **The coupling / stub strategy (the harness provisions what the
   frozen fragments expect)**:
   - `struct slab` / `struct page`: the harness models the slab state
     (the pfn-keyed slab table — the mirror's SlabTable counterpart in
     C) + the page metadata the fragments touch (__SetPageSlab /
     page_slab / page_is_pfmemalloc / slab_set_pfmemalloc — stubbed to
     the harness's model).
   - per-CPU: `per_cpu_ptr` / `this_cpu_ptr` / the per-CPU sheaf area
     — stubbed single-CPU (BSP_CPU 0 — the slice's single-threaded
     convention; the mirror's BSP_CPU ≡). The possible-CPU count = 4
     (the sheaf bootstrap allocates 4 per cache — the init
     consumption).
   - Spinlocks / local locks: `spinlock_t` / `spin_lock_irqsave` /
     `local_trylock` — stubbed (single-threaded → outcome-inert — the
     mirror's recorded convention; the trylock-failure branches dead).
   - `list_head`: INIT_LIST_HEAD / list_add / list_add_tail /
     list_for_each_entry(_safe) / list_del — the kernel list.h
     semantics (extracted or equivalent macros — the buddy precedent).
   - vmstat: account_slab / unaccount_slab (the per-CPU + the node
     vmstat) — stubbed to the harness's vmstat model (the mirror's
     SlabVmstat counterpart).
   - gfp: the gfp_mask / the __GFP_* bits / the gfp_allowed_mask /
     the gfp_zone decode — the harness's gfp model (the mirror's
     gfp.rs counterpart).
   - The dead config paths (SLUB_DEBUG / SLAB_OBJ_EXT / MEMCG /
     KASAN / KFENCE / codetag / FREELIST_HARDENED / FREELIST_RANDOM /
     SLUB_STATS / HARDENED_USERCOPY / SLAB_BUCKETS / memcg-kmem) —
     the IS_ENABLED macros set to the reference `.config` values (the
     provenance discipline pins them; the buddy oracle precedent) →
     the frozen `#ifdef`/`IS_ENABLED` branches compile out (the
     fragments carry the config-off shape — verified by the IS_ENABLED
     pin set).

4. **The buddy-backend decision (THE CRUX)**: `alloc_slab_page`
   (:3339-3364) calls the buddy via `alloc_frozen_pages_nolock` /
   `alloc_frozen_pages` / `__alloc_frozen_pages` (the allow_spin /
   node branches). DECISION: a **deterministic FIFO stub** aligned
   with the seed corpus — NOT the frozen buddy chain extraction. The
   rationale: (i) the buddy interaction's fidelity is ALREADY covered
   by the buddy oracle (buddy-alloc/buddy-free — the W-record chain +
   the conservation invariants) + the c.1-c.4 pins (the seeded-model
   interaction); (ii) the SLUB oracle's focus is the SLUB LOGIC (the
   slab/sheaf/barn state machine), for which the buddy backend is an
   opaque page source; (iii) the seed corpus specifies the block
   layout (the exact orders — as the mirror's tests seed: the o0/o1
   blocks at the chronological pfns) + the stub serves them in the
   SAME list-head (chronological) order as the Rust model's
   `get_page_from_freelist` → so the pfn sequence (hence the object
   addresses — `object_address(base_pfn, stride, idx)`) ALIGNS between
   the oracle and the mirror. The stub = a per-(zone, order, mt) FIFO
   queue over the seeded pfns (the model's `push_tail`/list-head
   discipline). OPEN (refine in d.1 if the dump alignment fails): the
   split/coalesce paths — the SLUB scenarios seed the EXACT orders
   SLUB requests (no splitting) → the FIFO suffices; any order-fallback
   (the min-order retry — `allocate_slab`'s ORDER_FALLBACK) gets a
   matching stub branch.

5. **The scenario corpus (the shared grammar — oracle_main.c
   authoritative)**: the record families (the buddy grammar precedent —
   `scenarios.txt`): `S <name> <family>` (the scenario start + the
   family tag); `B <pfn> <order> <mt>` (the buddy seed block — the
   layout input); `C <name> <size> <flags> <align>` (the cache
   creation — the KMEM_CACHE/create_boot_cache surface); `I` (the
   init-chain invocation — the kmem_cache_init family); `A <cache>
   <count>` (the allocation — kmem_cache_alloc/_bulk); `F <cache>
   <obj|count>` (the free — kmem_cache_free/_bulk); `X` (the sheaf/
   barn observation points). The INIT family is the anchor (the
   consumption profile — the ic6 equivalent); the A/F families exercise
   the object flow (the c.2/c.3 paths); the corpus discipline: the
   seeds lie within the zone extent + the orders match the cache
   geometries (the loud-failure on a mismatch — the buddy precedent).

6. **The dump format (the record families — byte-comparable)**: the
   per-operation state records — `K` (the cache registry row), `L`
   (the slab row: pfn/order/objects/inuse/on_partial/cache_id/freelist
   head), `N` (the node partial list), `H` (the sheaf pool row + the
   per-CPU main/spare), `R` (the barn row), `O` (the operation result
   — the object address / the free accounting), `V` (the vmstat), `Q`
   (the init consumption summary — the buddy counts / the slab counts /
   the sheaf/barn counts). The dump is deterministic (the fixed
   scenario order + the single-threaded state); the byte-diff is the
   gate (any mismatch = FAIL — the raw dumps + provenance kept for
   evidence — the buddy precedent).

7. **The decomposition (each = one commit — the M-B.11d-d pattern)**:
   - **d.1 — the harness infrastructure + the init-chain family**:
     generate_oracle.py (the SLUB_FUNCTIONS inventory + the provenance +
     the IS_ENABLED pin) + oracle_main.c (the macro/struct-slab/
     per-cpu/lock/list/vmstat/gfp stubs + the FIFO buddy backend + the
     scenario runner + the dump framework) + the INIT scenario family
     (the consumption profile — the ic6-equivalent differential) + the
     Rust mirror dump emission (the harness) + run.sh + the first
     DIFF-PASS. THE anchor unit (the highest-value surface).
   - **d.2 — the alloc/free families**: the A/F scenario families (the
     object-flow differential — the c.2/c.3 paths: the sheaf fast/slow,
     the replace, the flush, the barn) + the corpus expansion.
   - **d.3 — the stress + the edge corpus**: the multi-cache / the
     order-fallback / the partial-list / the sheaf-capacity edge
     scenarios + the conservation invariants (the post-every-operation
     checks — the buddy-alloc precedent) + the final full-corpus
     DIFF-PASS. **d.3 STATUS (2026-12-17)**: multi-cache (of3),
     order-fallback (of5 — 389 lines), sheaf-capacity (of6 — 513 lines,
     the cap-28 crossing + the replace boundary) LANDED — all
     DIFF-PASS. **The partial-list edge — INVESTIGATED + RECORDED (the
     grammar limitation)**: the slow-free path (`__slab_free` →
     add_partial) + the consumption path (get_from_partial during
     refill) require the sheaf-full AND replace-fail state (sheaf-
     memory exhaustion) — `can_free_to_pcs` = `!pfmemalloc` (always
     true, NUMA off), `free_to_pcs` returns false only when
     main_size == capacity AND `__pcs_replace_full_main` fails
     (alloc_empty_sheaf exhaustion; free.rs:145-215). The single-CPU
     scenario grammar (S/B/I/A/F) doesn't naturally reach it (the
     sheaf absorbs all frees; A×30 F×30 A×30 probes confirm the
     partial slab is never consumed). The partial-list DISCIPLINE
     (on/off partial, the node lists) IS covered: of6's slab 3005
     (the partial creation) + the init adds (init_chain.rs:522). The
     slow-free/consumption forcing (sheaf-memory exhaustion) is
     recorded for M-B.13f (the consumers + the bulk-free family —
     `__kmem_cache_free_bulk` may exercise the slow path). The harness
     multi-page-slab virt_to_slab gap (the head-only pfn-table) was
     found + fixed en route (22cacce — the cover map).

8. **The open items (resolve per subunit — recorded, NOT user
   questions)**: (i) the exact SLUB_FUNCTIONS inventory + the
   occurrence selections (the anchor uniqueness — d.1); (ii) the
   struct-slab memory model (the pfn-keyed table — d.1); (iii) the
   FIFO buddy stub's order-fallback branch (the ORDER_FALLBACK
   alignment — d.1); (iv) the dump record grammar finalization (d.1);
   (v) the scenario corpus grammar finalization (d.1/d.2); (vi) the
   IS_ENABLED pin set vs the reference .config (d.1 — the provenance);
   (vii) the Rust mirror dump emission surface (the harness — d.1);
   (viii) the object-address alignment verification (the pfn sequence
   — the seed corpus + the stub — d.1); (ix) the bulk-family corpus
   (the deferred M-B.13f bulk APIs — d.2 gates on the bulk family
   landing — recorded: the bulk family is DEFERRED at src/free.rs, so
   the d.2 bulk scenarios follow M-B.13f or are scoped to the landed
   single-object paths); (x) the vmstat/meminfo observability —
    M-B.13e (the payload layer — not the oracle); (xi) THE kmalloc-128
    sheaf-charging mismatch (d.3a — the of3 scoping cause): the
    kmalloc-128 object flow (main sheaf empty + no spare + cap 60 +
    partial 8 + buddy drained) triggers a multi-level sheaf charge
    (kmalloc-128 replace → alloc_empty_sheaf → kmalloc-512 charge →
    kmalloc-512 refill → slab 2010) where the mirror charges kmalloc-512
    per-alloc (+2) vs the harness (+1: alloc1 +1, alloc2 +0 — the
    kmalloc-512 sheaf retention across allocs). Both sides agree on the
    init state (cap 60, main_sz 0, spare N) + the refill_sheaf semantics
    (-ENOMEM underfill); the divergence is the kmalloc-512 sheaf state
    across the two allocs. ROOT CAUSE CONFIRMED (d.3a-trace): the
    harness's frozen free_empty_sheaf does kfree(sheaf) → the sheaf-memory
    object (a kmalloc-512 object, sheaf_size → the kmalloc-512 bucket)
    returns to kmalloc-512's sheaf (free_to_pcs → k512 main +1); the
    mirror's free_empty_sheaf only does sheaf_pool.release (re-zero) — it
    DISCARDS the charged object (the __alloc_empty_sheaf charging address
    → recorded as discarded), missing the k512 sheaf return. The reach:
    the kmalloc-128 replace (no spare + barn empty → alloc_empty_sheaf
    → the k512 charge; refill_sheaf underfills — partial 1007 has 8 < cap
    60 + buddy exhausted → REFILL_ENOMEM → the free_empty_sheaf path). The
    mirror's own free_empty_sheaf doc claimed this path was → "outside the
    golden window" — CORRECTED: of3's kmalloc-128 (buddy-exhausted +
    partial-underfill) reaches it. FIX: the sheaf pool slot tracks the
    charged object (sheaf-memory address) + source cache_id (sheaf_size
    decode); free_empty_sheaf frees the object (kmem_cache_free → the
    source-cache sheaf return) before the slot release. **FIX LANDED +
    VERIFIED**: the Sheaf slot tracks charged_obj + mem_cache_id; the
    free_empty_sheaf kfree return; of4 (kmalloc-128 flow) in the corpus;
    run.sh DIFF-PASS 316 lines / 5 scenarios; ic6/ic7 unbroken (init-
    safe). The mismatch RESOLVED.

### 3.15 M-B.13e design analysis (2026-12-17) — the payload integration + the boot matrix

**Scope**: the slice extension past mem_init — the SLUB init chain
(`kmem_cache_init`) over the payload's SEEDED buddy model + the
"SLUB:" line differential + the boot matrix x8 (design §3.12 item
M-B.13e; the M-B.13d oracle landed the mirror logic — this unit
integrates it into the real boot).

**The integration pattern** (the init_chain_tests.rs run_chain
template): `kmem_cache_init(&mut state, &mut model, &zonelist,
&order_cfg, &mut banner)` — the chain runs over a seeded
`BuddyAllocModel<CAP>` + emits the "SLUB:" banner. The payload
ALREADY has the seeded buddy model (MB11_ALLOC_MODEL,
`BuddyAllocModel<{ALLOC_LIST_CAP=1024}>`, M-B.11 D21 handoff);
slub is generic over CAP → the chain instantiates at CAP=1024 (the
payload's model passes directly). The integration point: AFTER
mb11_buddy_free_path (the buddy seeding) — the SLUB init is the
start_kernel order after mem_init/buddy.

**The constraints (the design-critical facts)**:
1. **SlubState ~470 KB .bss** (table [SlabEntry; SLAB_CAP=128] +
   sheaf_pool [Sheaf; SHEAF_POOL_CAP=320] + node_lists/barns/
   cache_sheaves [.; CACHE_CAP=64] + registry). The payload .bss is
   `(NOLOAD)` (link.ld) — a memory cost, NOT an image-size cost; the
   256 MB min boot config absorbs it. The state lives in .bss (a
   static) OR boxed (the tests box it — the harness stack artifact);
   the payload's choice: a .bss static (the boot is single-shot).
2. **The boot stack 16 KiB** (main.rs:276-293 — baseline
   BOOT_STACK_SIZE 0x4000; the measured peak post-M-B.11b 4496 B).
   The init chain is DEEP (kmem_cache_init → bootstrap → replace →
   alloc_empty → charge → slab_alloc → refill; the tests run it on an
   8 MB worker stack — a DEBUG-build artifact, init_chain_tests.rs:93-
   101). The Rust mirror's RELEASE stack usage is UNMEASURED — the
   baseline C fits 16 KiB (the init_chain_tests comment), but the
   Rust frames may differ. **THE OPEN RISK**: if the chain exceeds the
   ~12 KiB headroom (16384 - 4496), it overflows (the payload's
   chronic-overcommit precedent, main.rs:282-284 — latent .bss-tail
   writes). The mitigation (if needed): a dedicated .bss stack region
   for the chain (the test worker-thread pattern, kernel-resident) —
   the measurement decides.
3. **The banner**: "SLUB: HWalign=64, Order=0-3, MinObjects=0,
   CPUs=4, Nodes=1" (the golden, init.rs write_slub_banner; the
   `[    0.079371] ` timestamp prefix per the M-B.3 protocol). The
   emission position: the start_kernel order (after the mem_init/
   Memory: cluster — the golden timestamp 0.079371 is post-Memory:).
4. **The boot matrix x8**: 4 memory sizes (256/512/2048/4096) x 2
   modes (reg strict compare_boot DIFF-PASS + flag ferrinux.meminfo
   content DIFF-PASS) — the M-B.11/12 precedent (PROGRESS §M-B.11d-d).
   The SLUB init runs on EVERY config (the buddy seeding varies with
   the memory size → the init chain's consumption varies; the banner
   is config-INDEPENDENT — HWalign/Order/MinObjects/Cpus/Nodes fixed).

**The decomposition**:
- **M-B.13e.1 — the design analysis** (this section).
- **M-B.13e.2 — the payload integration**: the slub dep + the
  MB11_ALLOC_MODEL → kmem_cache_init wiring + the banner emission +
  the stack measurement (the open risk — a dedicated stack if the
  chain exceeds 16 KiB headroom). The boot regression (reg strict +
  flag content) per config.
- **M-B.13e.3 — the boot matrix x8**: the 4 sizes x 2 modes
  verification + the evidence.

**The open items (resolve per subunit — REFINED 2026-12-17 after the
integration recon)**:
(i) THE STACK — the init chain runs on the 16 KiB boot stack (peak
post-M-B.11b 4496 B; the chain's Rust release usage UNMEASURED — the
tests' 8 MB worker stack is a debug artifact). The overflow precedent
is LATENT-BENIGN (silent .bss-tail writes, main.rs:282-284) — so the
integration carries a STACK CANARY (a pattern at the boot-stack tail,
checked after the chain); a dedicated .bss stack (the rsp switch) is
the fallback if the canary fires.
(ii) the SlubState .bss static (~470 KB; `static ... = SlubState::
new()` — the const-fn init → .bss NOLOAD; the single-shot boot).
(iii) THE BANNER POSITION — CORRECTED: the golden SLUB (0.079371) is
BEFORE the Memory: line (0.626127) + AFTER the zonelist cluster
(0.068018) — so the emission is after mb11_buddy_free_path (the buddy
seeded) + before mb12_allocator_exercise/Memory: (NOT after Memory: —
the earlier draft erred). The payload's record() emits ts=0 (the
slice invariant — compare_boot.py EARLY_TS); the golden's 0.079371 is
the baseline's real clock (the comparison is the BODY — the protocol
subset compares banner/cmdline/header/e820 bodies; the SLUB body is
the differential target).
(iv) THE ZONE RECONCILIATION — the slub oracle REDUCES to ZONE_NORMAL
(the harness simplification, oracle_main.c); the payload's memory is
DMA32 + DMA (golden "Normal empty" — zone_present[Normal]=0). The
slub alloc_slab_page → get_page_from_freelist(zonelist, ...) ITERATES
the zonelist (buddy alloc.rs:1926-1940 — skipping zone >
highest_zoneidx, rmqueue per zone). So the payload passes a zonelist
REACHING DMA32 (e.g. [ZONE_DMA32, ZONE_DMA] — DMA32=1 has the memory;
the filter admits it at highest_zoneidx ≥ 1); the slabs come from
DMA32. The banner is config-independent (unaffected). RESOLVED — the
zonelist is derived from the payload's Mb9ZoneModel (the zones with
memory, the baseline fallback order).
(v) the boot-matrix evidence structure (the M-B.11d-d precedent).

### 3.16 M-B.13f design analysis (2026-12-17) — the consumers + the deferred family

**Scope** (design §3.12 item M-B.13f + the §3.13/§3.14 deferrals): the
real consumers (`vfs_caches_init` — the dentry/inode/files/... caches;
the KMEM_CACHE geometry + the allocation behavior) + the deferred
family (the bulk-free APIs, kfree_nolock, the hotremove teardown, the
rcu batching, slab_ksize) + the slab merging (SLAB_MERGE_DEFAULT=y).
This is the LAST M-B.13 sub-unit (a-f) + the largest (the consumer
surface + the deferred inventory).

**The create/merge path (the consumer-facing API — NOT yet in the
mirror)**: the slub crate has the boot/kmalloc creation (init_chain →
`do_kmem_cache_create` geometry, src/boot.rs) + `kmem_cache_alloc`/
`kmem_cache_free` (src/sheaf.rs/src/free.rs), but NO `kmem_cache_create`
(the consumer API). The baseline path (line-verified):
`__kmem_cache_create_args` (slab_common.c:318) → `create_cache` (:232)
→ `find_mergeable` (:194 — the slab merging: reverse slab_caches walk,
size ≤ s->size + SLAB_MERGE_SAME match + alignment-compatible +
s->size - size < sizeof(void*)) → `slab_unmergeable` (:155 — slab_nomerge
| SLAB_NEVER_MERGE | ctor | usersize | refcount < 0) → `do_kmem_cache_
create` (slub.c:8815 — the geometry). The merging is the v7.3.9
`kmem_cache_args` shape (args->ctor/usersize/align/use_freeptr_offset).

**The consumers (`vfs_caches_init`, dcache.c:3561)**: filename_init /
dcache_init / inode_init / files_init / files_maxfiles_init /
dquot_cache_init / mnt_init / bdev_cache_init / chrdev_init. Each
creates its cache via KMEM_CACHE(_USERCOPY) → `__kmem_cache_create_
args`. The observable: the cache geometry (the object size → the slab
order/objects via `calculate_sizes`/`calculate_order`) + the allocation
behavior. The fs/ struct sizes (struct dentry/inode/files/...) are
config-dependent (the reference defconfig).

**The deferred family (src/free.rs:15-29)**: the BULK family
(kmem_cache_free_bulk/slab_free_bulk/slab_free_freelist_hook/
free_to_pcs_bulk/__free_to_pcs_batch + the alloc side alloc_from_pcs_
bulk/__kmem_cache_alloc_bulk); kfree_nolock (slub.c:6935-6960 — the
NOLOCK defer_free list); __pcs_flush_all_cpu/the hotremove teardown
(slub.c:3076+); the rcu sheaf batching (rcu_free_sheaf/rcu_free);
slab_ksize/__ksize.

**The decomposition (the dependency order)**:
- **M-B.13f.1 — the design analysis** (this section).
- **M-B.13f.2 — the kmem_cache_create path**: `__kmem_cache_create_args`
  + `create_cache` + `find_mergeable`/`slab_unmergeable` (the slab
  merging) + the `kmem_cache_args` shape. The consumer-facing cache
  creation API (the foundation for the consumers). The oracle
  differential (the M-B.13d pattern — the frozen fragments + the mirror
  byte-identical): the create path's geometry + the merge decisions.
- **M-B.13f.3 — the consumers**: `vfs_caches_init` (the dentry/inode/
  files/... caches — the KMEM_CACHE geometry at the reference
  defconfig struct sizes). The cache geometry + the allocation
  behavior; the slab merging's effect on the consumer caches (the
  merged-cache observable).
  **LANDED 2026-12-17 — DIFF-PASS (1113 dump lines, the 17-scenario
  corpus)**. The 8 consumer caches (names_cache/dentry_cache/inode_cache/
  filp/bfilp/dquot/mnt_cache/bdev_cache; files_maxfiles_init +
  chrdev_init create NO cache) via the f.2a kmem_cache_create path at
  the open-item-(i) sizes. The C record → 7 fields (name/size/flags_hex/
  align/ctor/use_freeptr/freeptr_offset — the KMEM_CACHE geometry; the
  harness marker ctor models inode/bdev's init_once; the harness_rec
  gained calign/c ctor/cusefreeptr/cfreeptr; ORACLE_MAX_RECS 512→2048
  for the 694-record corpus). The MERGE observable (the f.3 target):
  MERGED (absent from slab_caches) — dentry (192 RECLAIM_ACCOUNT →
  kmalloc-rcl-192), names_cache (192 merge_same 0 → kmalloc-192), dquot
  (200 → HWCACHE_ALIGN grows the effective align to 64 → size 256 →
  kmalloc-rcl-256); CREATED — inode_cache (ctor → unmergeable), filp/
  bfilp (TYPESAFE_BY_RCU → NEVER_MERGE), mnt_cache (376 — no candidate
  within 8 bytes), bdev_cache (ctor). Mirror pins: V 86016 ×9 / 94208
  (inode/bfilp/mnt/bdev) / 98304 / 110592; L 278; N 703; the 8-cache
  observables. Mirror TEST_CAP 64→128 (vs8 bdev = 87 seeds; the oracle
  buddy is unbounded FIFO, the mirror's a fixed pageblock array).
  cargo test slub 105 pass; clippy clean.
- **M-B.13f.4 — the deferred family**: the bulk-free APIs + kfree_nolock
  + the hotremove teardown + the rcu batching + slab_ksize. The
  consumer-facing batch APIs + the size-query surface.

**The observable surface (the oracle differential — the M-B.13d
pattern)**: the cache geometry (the object size → the order/objects),
the merge decisions (find_mergeable), the allocation behavior (the
object flow), the bulk-free paths. The frozen fragments (slab_common.c
+ slub.c + the fs/ cache creations) + the harness + the hand-derivations
+ the mirror byte-identical.

**The open items (resolve per subunit)**: (i) RESOLVED 2026-12-17 — the
reference-defconfig consumer struct sizes (x86-64; the standalone probe
compile against the reference build headers with the kernel's layout-
critical `-fms-extensions` flag — the MS anonymous-struct extension the
kernel relies on for `struct __filename_head;` embedding in
`struct filename`; WITHOUT it the probe mis-parses the layout, caught by
the fs.h:2465 `sizeof(struct filename) % 64` static_assert). Probe sizes
cross-checked against the reference vmlinux disassembly (the create-call
size immediates) — ALL AGREE: filename=192 (names_cache,
kmem_cache_create_usercopy namei.c:139), dentry=192 (dentry_cache,
KMEM_CACHE_USERCOPY dcache.c:3525 — disasm 0xc0), inode=544
(inode_cache, inode.c:2677), file=176 (filp, file_table.c:640 — disasm
0xb0), backing_file=200 (bfilp, file_table.c:646 — disasm 0xc8),
dquot=200 (dquot_cache_init, quota/dquot.c:2953), mount=376 (mnt_cache,
namespace.c:6509 — disasm 0x178), bdev_inode=1496 (bdev_cache,
block/bdev.c:491 — disasm 0x5d8; block_device=952). NOTE: files_struct
=704 is created in fork_init (fork.c:3186), NOT vfs_caches_init — out of
the f.3 consumer scope (a fork_init unit). The vfs_caches_init consumer
set (dcache.c:3561): filename_init/dcache_init/inode_init/files_init/
files_maxfiles_init/dquot_cache_init/mnt_init/bdev_cache_init/
chrdev_init (chrdev_init creates NO cache — cdev registration).
(ii) the slab merging's observability (the merged-cache list state —
the N-record counterpart); (iii) the bulk-free family's corpus (the
d.2 bulk scenarios — deferred at d.2, open item ix — land with f.4);
(iv) the kfree_nolock/hotremove/rcu reachability (the consumer/out-of-
slice inventory — the slice's reach); (v) the KMEM_CACHE_USERCOPY
(hardened-usercopy — the usersize unmergeable branch).

**The open items (v) RESOLVED 2026-12-17 — the KMEM_CACHE_USERCOPY
reachability record** (the line-verified mechanism inventory; the
mirror reductions already recorded at [`crate::boot`]/[`crate::cache`]/
[`crate::create`]): `KMEM_CACHE_USERCOPY(struct, flags, field)`
(slab.h:506-512 — the legacy wrapper's usercopy whitelist:
`args.useroffset = offsetof(field)`, `args.usersize =
sizeof_field`) → the unmergeable branches: `slab_args_unmergeable`
(slab_common.c:177-192 — `IS_ENABLED(CONFIG_HARDENED_USERCOPY) &&
args->usersize` — DEAD: HARDENED_USERCOPY unset) + `slab_unmergeable`
(:155-175 — the `s->usersize` check under `#ifdef
CONFIG_HARDENED_USERCOPY` — compiled out) + the fail-closed zeroing
(`do_kmem_cache_create` :369-374 — `!IS_ENABLED(CONFIG_HARDENED_USERCOPY)`
→ `args->usersize = args->useroffset = 0` — the usersize never reaches
the cache: `s->usersize = args->usersize` (slub.c:8832) stores 0). The
mirror's `KmemCacheArgs` carries no useroffset/usersize (the zeroing
guarantees the observability-equivalence — the caches merge as usual).
The consumer (the usercopy whitelist enforcement at copy_to/from_user —
the HARDENED_USERCOPY unit) implements the reach when that subsystem
lands; the reference config keeps it off. (iii) LANDED f.4a (the vb1/
vb2/vb3 bulk corpus); (iv) LANDED f.4c (the line-verified inventory —
above).

**M-B.13f.2b — the create-path oracle differential (the concrete plan,
scoped 2026-12-17)**. The harness (tools/oracle/slub-init/) extension:

- **The fragments** (generate_oracle.py FRAGMENTS — dependency order):
  `calculate_alignment` (slab_common.c:128), `kmem_cache_sanity_check`
  (:103 — the CONFIG_DEBUG_VM branch; the `#else` :118 no-op since
  DEBUG_VM unset), `slab_unmergeable` (:155), `slab_args_unmergeable`
  (:177), `find_mergeable` (:194), `create_cache` (:232),
  `__kmem_cache_alias` (:266), `__kmem_cache_create_args` (:318). Deps
  ALREADY present: `kmem_cache_flags` (harness :2624), `calculate_sizes`
  /`do_kmem_cache_create` (extracted), `kmem_cache_zalloc` (harness
  :2103), `KMALLOC_MAX_SIZE` (:879), list.h.
- **The harness masks**: `SLAB_MERGE_SAME`/`SLAB_NEVER_MERGE`/
  `SLAB_FLAGS_PERMITTED` (the reference-config eval 0x4060 / 0x1E87 /
  0x7FFF — pinned by create_tests.rs) as harness #defines.
- **The harness env**: `kstrdup_const` (the mirror's `&'static str` —
  the harness models it as a no-op returning the string; the corpus
  names are .rodata — kstrdup_const returns them as-is); the
  `C <name> <size> <flags>` record (parse + dispatch →
  `__kmem_cache_create_args`). The existing `kmem_cache_create` stub
  (:2723 — the SLAB_BUCKETS dead branch, the OLD signature) stays.
- **The scenarios**: the create non-merge (geometry) + the create merge
  (refcount/object_size/inuse) + the reverse-walk order. The merge
  decisions are pinned by create_tests.rs (f.2a).
- **The mirror side** (slub_init_oracle_dump.rs): the C record →
  `slub::create::kmem_cache_create`; the N/L records already cover the
  merged caches.

The open risk: the `kstrdup_const`/descriptor-alloc observability (the
baseline's `kstrdup_const(name)` + `kmem_cache_zalloc(kmem_cache)` — the
descriptor is a kmem_cache object; the mirror's `desc_zalloc` models it;
the differential pins the descriptor-alloc's kmem_cache-slab-inuse
effect).

**M-B.13f.4 — the deferred family (the design analysis, 2026-12-17)**.

**Open item (iv) RESOLVED — the reachability inventory** (the slice's
reach; the single-threaded oracle model):

- **IN-SCOPE (oracle-verifiable)** — the BULK family (the consumer-facing
  batch APIs; many subsystems consume them) + `slab_ksize`/`__ksize`/
  `ksize` (the size-query surface — the object model addresses objects, so
  the slab→ksize query is derivable).
- **OUT-OF-SLICE REACH (the mechanism modeled; the consumer external)**:
  - `kfree_nolock` (slub.c:6904-6959) — the NMI-context free (the
    `defer_free` list — `can_free_to_pcs && free_to_pcs` fast, else
    `defer_free`); its consumers are the NMI free path / kmalloc_nolock —
    NMI context is outside the slice's single-threaded model.
  - `__pcs_flush_all_cpu` (slub.c:3075) — called ONLY from `slub_cpu_dead`
    (slub.c:4255 — the cpu-dead notifier, cpu hotremove); no cpu hotplug
    in the slice. The mechanism (`sheaf_flush_main`'s batch family) IS
    in-slice (landed c.3); the hotremove caller is not.
  - `rcu_free_sheaf`/`rcu_free_slab`/`rcu_free_sheaf_nobarn` (slub.c:
    6121/3548/3024 — the `call_rcu` callbacks) — the rcu subsystem's
    deferral; `rcu_free` stays `SHEAF_NONE` in the slice (recorded at
    [`crate::sheaf`]). The rcu subsystem is outside the slub slice.

**The BULK family structure (the baseline — line-verified)**:

- FREE: `kmem_cache_free_bulk` (slub.c:7333) → `free_to_pcs_bulk` (:6444
  — the fast path → `__free_to_pcs_batch` :6377) | `slab_free_bulk` (:6622
  — the per-slab slow path → `slab_free_freelist_hook` :2753). The
  internal `__kmem_cache_free_bulk` (:7312) ALREADY landed (sheaf.rs — the
  free-path flush consumer).
- ALLOC: `kmem_cache_alloc_bulk_noprof` (slub.c:7580) →
  `alloc_from_pcs_bulk` (:4886 — the fast path) + `__kmem_cache_alloc_
  bulk` (:7530 — the slow path; the sheaf-refill consumer at :5353).

**The size-query structure**: `slab_ksize` (slub.c:6728 — RED_ZONE/POISON
→ object_size; TYPESAFE_BY_RCU/STORE_USER → inuse; else size; KASAN/OBJ_EXT
branches dead for the reference config) / `__ksize` (:6757 — large_kmalloc
→ large_kmalloc_size; else slab_ksize) / `ksize` (:6794 — ZERO_OR_NULL → 0;
kfence off → __ksize).

**The decomposition (the dependency order)**:
- **M-B.13f.4a — the BULK family**: the consumer-facing batch alloc/free
  APIs (kmem_cache_free_bulk/alloc_bulk + free_to_pcs_bulk/__free_to_pcs_
  batch/slab_free_bulk/slab_free_freelist_hook/alloc_from_pcs_bulk/
  __kmem_cache_alloc_bulk). The oracle differential (the bulk object flow
  — the O records + the sheaf state). Open item (iii) (the d.2 bulk
  scenarios) lands here.
  **LANDED 2026-12-17 — DIFF-PASS (1515 dump lines, the 20-scenario
  corpus)**. FREE (free.rs): __free_to_pcs_batch (the gate/barn-dance/
  do_free batch push — no alloc_empty fallback: the batch-0 → the
  caller's __kmem_cache_free_bulk) + free_to_pcs_bulk (the partitioning
  loop — the hooks ≡ true / can_free_to_pcs ≡ true → remote_nr ≡ 0
  recorded + the batch loop + the fallback) + slab_free_freelist_hook
  (the reference-config reduction: the ≡true walk = the chain REVERSAL
  — the new head = the old tail) + slab_free_bulk (corpus-UNREACHABLE:
  every post-init cache has sheaves — cache_has_sheaves ≡ true; the
  unit-test direct surface — sf7's non-sheaf branch) + kmem_cache_free_
  bulk (the sheaf/non-sheaf branches). ALLOC (sheaf.rs):
  alloc_from_pcs_bulk (the spare/barn exchange + the LIFO tail-take
  loop) + __kmem_cache_alloc_bulk (the refill_objects path + the
  partial free-back) + kmem_cache_alloc_bulk (the pre-hook ≡ identity /
  kfence ≡ NULL / post-hook ≡ true reductions). ORACLE: the 8 frozen
  fragments (the __kmem_cache_alloc_bulk anchor #1 = the :7530
  definition — the :5182 forward decl) + the G/H records (the O 'A'/'F'
  audit unchanged) + the __kfence_free/get_random_u32_below reduction
  stubs. CORPUS (open item iii): vb1 (the bulk cycle — the slow-path
  refill + the sheaf LIFO re-alloc: the tail-take idx 3,2,1,0) / vb2
  (the bulk overflow — 70 > cap 28: the sheaf 28 + the bulk-fallback 42
  split across the 6 vb2c slabs — the sheaf-retention inuse span) / vb3
  (the multi-cache bulk — the kmalloc-64 partial collect + the vb3c new
  slab + the mixed single/bulk stack). The unmergeable sizes (300 — the
  nearest kmalloc ≥ 300 is 512, diff 212 ≥ 8 — find_mergeable's window)
  + the +8 o0 seeds per vb scenario (the post-init new-slab demand —
  the FIFO head unchanged: the init consumes the ic6 anchor blocks).
  VERIFICATION: DIFF-PASS 1515; cargo test slub 107 pass (sf7 the bulk
  free family — the sheaf branch + the batch-0 fallback + the hook-
  reversal non-sheaf branch; sf8 the bulk alloc family — the
  fast/slow paths + the buddy-exhaustion false); clippy clean.
- **M-B.13f.4b — slab_ksize/__ksize/ksize**: the size-query surface (the
  oracle differential — the size of the allocated objects).
  **LANDED 2026-12-17 — DIFF-PASS (1670 dump lines, the 22-scenario
  corpus)**. Mirror (ksize.rs — new module): slab_ksize (the
  RED_ZONE/POISON + KASAN + obj_exts branches dead for the reference
  config; TYPESAFE_BY_RCU/STORE_USER → inuse LIVE — the relocated-
  freeptr caches; else size) + __ksize (the ZERO_SIZE_PTR gate + the
  PageLargeKmalloc back-off corpus-unreachable + the virt_to_slab
  fail-loud + skip_orig_size_check ≡ no-op) + ksize (the ZERO_OR_NULL
  gate + kasan_check_byte ≡ true + kfence_ksize ≡ 0). ORACLE: the 3
  frozen fragments + the harness stubs (obj_exts_in_object verbatim /
  PageLargeKmalloc ≡ false — evaluated every __ksize call /
  large_kmalloc_size fail-loud / page_size / skip_orig_size_check ≡
  no-op / kasan_check_byte ≡ true / kfence_ksize ≡ 0 / the SLAB_KASAN
  UNUSED define) + the K record (the stack TOP count — PEEK; the Z
  record in peek order). CORPUS: vk1 (kmalloc-64 → 64 + vk1c 304 →
  304 — the s->size branch) / vk2 (vk2c 128 TYPESAFE_BY_RCU → 128 —
  the inuse branch: size 136 ≠ inuse 128 — the distinction observable).
  The of1 idx-8 O-count pin 4 → 5 (the vk1 drift — caught by the
  differential). VERIFICATION: DIFF-PASS 1670; cargo test slub 108 pass
  (sf9 — both branches + the gates); clippy clean.
- **M-B.13f.4c — the deferred-mechanism inventory**: kfree_nolock/
  hotremove/rcu — the mechanisms modeled + the reachability recorded
  (open item (iv) resolved above); the out-of-slice consumers documented
  (the NMI/cpu-hotplug/rcu units implement the reach when those subsystems
  land).
  **LANDED 2026-12-17 — the line-verified inventory** (the citations
  corrected against the frozen baseline; free.rs header + the
  sheaf_flush_main doc). The inventory: (1) `kfree_nolock`
  (slub.c:6903-6960 — the kasan hooks (no quarantine) +
  `can_free_to_pcs && free_to_pcs(allow_spin=false)` fast + `defer_free`
  :6557-6568 — the llist_add + irq_work_queue → `deferred_percpu_work_fn`
  :6509; the NMI consumer out of slice; free_to_pcs/__slab_free landed).
  (2) `pcs_flush_all` (slub.c:3048-3073 — `sheaf_flush_main`'s caller
  :3072 ← `slub_flush_work_fn` :4067-4074 ← `flush_all_cpus_locked`
  :4077-4105 — the workqueue/sysfs flush path; out of slice). (3)
  `__pcs_flush_all_cpu` (slub.c:3075-3093 — `sheaf_flush_unused`(main) +
  the spare flush/free + the rcu_free call_rcu; called ONLY from
  `slub_cpu_dead` :4255-4266 — the cpuhp CPUHP_SLUB_DEAD notifier
  :8796-8797; no cpu hotplug in the slice). (4) the rcu sheaf batching
  (`rcu_free_sheaf` :6121-6176 / `rcu_free_sheaf_nobarn` :3024-3037 /
  `rcu_free_slab` :3548-3553 / `__rcu_free_sheaf_prepare` :2996 — the
  call_rcu callbacks; rcu_free stays SHEAF_NONE — the rcu_free field
  modeled for structural fidelity). CORRECTION: the prior free.rs
  citation attributed `sheaf_flush_main`'s caller to
  `__pcs_flush_all_cpu` — the line-verified caller is `pcs_flush_all`
  (:3072; the workqueue path); `__pcs_flush_all_cpu` (:3082/:3084)
  calls `sheaf_flush_unused`. The NMI/cpu-hotplug/rcu units implement
  the reach when those subsystems land.


**M-B.13f CLOSE-OUT (2026-12-17) — COMPLETE**: the f-family landed
f.2 (the create/merge path — f.2a mirror + f.2b oracle differential
DIFF-PASS 633), f.3 (the vfs_caches_init consumers — 8 caches, the
merge observable, DIFF-PASS 1113), f.4a (the BULK family — DIFF-PASS
1515), f.4b (the size-query surface — DIFF-PASS 1670), f.4c (the
deferred-mechanism inventory — line-verified) + the open items
(i)-(v) ALL RESOLVED. The cumulative oracle corpus: 22 scenarios /
1670 dump lines byte-identical. The slub crate: 108 unit tests + the
oracle differential; clippy/rustdoc at baseline. The slice's SLUB
surface (the init chain + the alloc/free paths + the create/merge +
the consumers + the bulk/size APIs) is complete against the frozen
baseline. NEXT golden window: M-B.14 (the vfs-caches-early unit —
D18: the Dentry/Inode-cache hash prints, vfs_caches_init_early →
dcache_init_early/inode_init_early → alloc_large_system_hash —
MEMBLOCK-based, boot-positioned BETWEEN mm_core_init_early
(init/main.c:1023) and mm_core_init (init/main.c:1062 — the zonelist
window at golden 0.068018; the prints at golden 0.063086/0.063349)).

### 3.17 M-B.14 design analysis (2026-12-17) — the vfs-caches-early unit
(D18: the Dentry/Inode-cache hash prints)

**Trigger**: D18 (the Dentry/Inode-cache prints are MEMBLOCK-based —
future vfs-caches unit, positioned BEFORE the zonelist window). The
M-B.13 slice endpoint (vfs_caches_init consumers) closed; the next
golden window = the two hash-table prints (golden m2048:
`Dentry cache hash table entries: 262144 (order: 9, 2097152 bytes,
linear)` @ 0.063086 + `Inode-cache hash table entries: 131072
(order: 8, 1048576 bytes, linear)` @ 0.063349 — reference-defconfig-
boot.log; the zonelist window at 0.068018).

**The boot chain + position** (init/main.c start_kernel, line-verified):
`mm_core_init_early` (:1023 — free_area_init → calc_nr_kernel_pages
:1856 — the sizing input) → `setup_per_cpu_areas` (:1031 — the
`percpu: Embedded` print @ 0.060345 — NOT M-B.14 scope; a separate
future window) → `vfs_caches_init_early` (:1059 — dcache_init_early +
inode_init_early — THE M-B.14 prints) → `mm_core_init` (:1062 —
build_all_zonelists :2648 — the zonelist cluster; memblock_free_all
:2668 → mem_init :2669 — the Memory: line). The payload insertion
point: AFTER the Initmem/unavailable window (mm_core_init_early) +
BEFORE the mb10 zonelist cluster (the golden order: percpu → Dentry/
Inode → zonelists; the payload skips percpu — recorded).

**The mechanism** (line-verified):
- `dcache_init_early` (fs/dcache.c:3494-3516): the `hashdist` gate
  (NUMA single node → `fixup_hashdist` mm_init.c:671-675 — hashdist =
  false → the early path runs; the late `dcache_init` :3518-3548
  returns at :3531-3532 — the hash already set up). `alloc_large_
  system_hash("Dentry cache", sizeof(struct hlist_bl_head) = 8,
  dhash_entries = 0 (no `dhash_entries=` on the corpus cmdline),
  scale = 13, HASH_EARLY | HASH_ZERO, &d_hash_shift, NULL, low_limit =
  2, high_limit = 0)`; `d_hash_shift = 32 - d_hash_shift` (:3512).
- `inode_init_early` (fs/inode.c:2654-2672): same gate; `alloc_large_
  system_hash("Inode-cache", sizeof(struct hlist_head) = 8,
  ihash_entries = 0, scale = 14, HASH_EARLY | HASH_ZERO,
  &i_hash_shift, &i_hash_mask, low_limit = 0, high_limit = 0)`.
- `alloc_large_system_hash` (mm/mm_init.c:2307-2407): the auto-sizing
  (numentries = 0): `numentries = nr_kernel_pages`; `round_up(…,
  SZ_1M/PAGE_SIZE = 256)` (:2331); the adapt-scale loop (:2337-2339 —
  high_limit = 0 → `ADAPT_SCALE_NPAGES` = 64G>>12 = 16M pages; the
  corpus sizes' numentries ≤ ~1M < 16M → NO iterations — scale
  unchanged); the scale shift (:2344-2347 — dentry scale 13 > PAGE_SHIFT
  12 → `>>= 1`; inode scale 14 → `>>= 2`); the low floor (:2349-2350 —
  `numentries * 8 < 4096` → 512 — not hit at the corpus sizes);
  `roundup_pow_of_two` (:2352); `max` (:2355-2359 — high = 0 →
  `nr_all_pages << 12 >> 4 / 8` = nr_all_pages × 32; `min(…,
  0x80000000)`); the low/high clamps (:2361-2364); `log2qty =
  ilog2(numentries)`; `size = 8 << log2qty` (:2371); the HASH_EARLY
  path (:2372-2374 — `memblock_alloc(size, SMP_CACHE_BYTES = 64 —
  CONFIG_X86_L1_CACHE_SHIFT=6)`; HASH_ZERO → memblock_alloc, not
  _raw); virt = false → "linear" (:2397-2399). The print: `"%s hash
  table entries: %ld (order: %d, %lu bytes, %s)\n"` (tablename,
  `1UL << log2qty`, `get_order(size)`, `size`, "linear"). The shift/
  mask side effects (:2401-2404 — d_hash_shift = 32 − log2qty;
  i_hash_shift = log2qty; i_hash_mask = (1 << log2qty) − 1 — internal,
  not boot-observable).

**The sizing input** — `calc_nr_kernel_pages` (mm_init.c:1253-1275):
`for_each_free_mem_range` (MEMBLOCK_NONE) — `nr_all_pages += PFN_DOWN
(end) − PFN_UP(start)` per free range; `nr_kernel_pages` += the same
(the HIGHMEM clamp :1268-1271 — x86_64 no HIGHMEM → nr_all ≡
nr_kernel). Called at free_area_init (mm_core_init_early — :1023,
BEFORE the hash allocations :1059 → the hash reservations do NOT feed
back into the sizing). The free memblock ranges at that point = the
e820-trimmed System RAM minus the reservations (M-B.5c/M-B.7/M-B.8 —
the image/initrd/setup reservations; the percpu reservation lands at
:1031 — AFTER the count — the count includes the future percpu
region). The payload's memblock state after the memory_setup pipeline
is the single source (the Mb9ZoneModel spans discipline).

**The golden derivation (m2048 — the anchor)**: nr_kernel_pages ≈
524157 (present) − reservations (~8K pages — image/initrd/…) ∈
(261888, 524288] → round_up(…, 256) ∈ (262144, 524288] → dentry >>1
→ (131072, 262144] → pow2 = 262144 = 2^18 → size 2097152, order 9 ✓;
inode >>2 → (65536, 131072] → pow2 = 131072 = 2^17 → size 1048576,
order 8 ✓. The per-config derivations (m256/m512/m4096) follow from
the payload's per-config memblock state (the e820 maps + the
reservations) — the M-B.14b hand-derived pins (the M-B.10 pattern —
every scenario hand-derived FIRST).

**The side effects** (recorded): the hash memblock_alloc (+3MB — 2MB
dentry + 1MB inode, align 64) adds memblock RESERVED regions BEFORE
memblock_free_all → the buddy free totals exclude them → the
`Memory:` available/reserved figures shift (the reported-not-required
figures — check_meminfo [5]; the payload's reserved model
(168K — image-only) already diverges from the golden (79724K) by
design). DECISION: model the hash reservations in the payload's
memblock state (the chain fidelity — the memblock_alloc path is part
of the observable chain; the reserved figure narrows toward the golden
by 3MB; the HARD checks unaffected).

**The observable surface**: the two golden prints (m2048 anchor:
262144/9/2097152/linear + 131072/8/1048576/linear) + the per-config
hand-derived pins. The shift/mask side effects internal (not printed).

**The decomposition**:
- **M-B.14a — the design analysis** (this section).
- **M-B.14b — the payload integration**: the vfs_caches_init_early
  window (the sizing + the memblock_alloc + the two prints) at the
  payload position (after the Initmem/unavailable window, before the
  mb10 zonelist cluster) + the boot matrix ×8 (reg ×4 strict +
  flag ×4 content — the new prints in the flag window) + the
  per-config hand-derived pins.
- **M-B.14c — the oracle differential (DECISION: NOT NEEDED)**: the
  sizing is arithmetic over the payload's own memblock state (the
  frozen fragments add no independent authority — the C oracle's
  value is the frozen-fragment cross-check; alloc_large_system_hash's
  arithmetic is hand-derivable + the golden anchor verifies m2048
  exactly). The per-config pins carry the regression value (the
  M-B.10 zonelist precedent — the design analysis + the boot matrix,
  no C-oracle leg). RE-VERIFY if a sizing mismatch appears.

**The open items (resolve per subunit)**: (i) the per-config
nr_kernel_pages derivations (the payload memblock state — M-B.14b
pins); (ii) the memblock_alloc position/alignment fidelity (the bump
allocator — the position affects nothing beyond the totals — recorded
at M-B.14b); (iii) the `runtime_const_init` (dcache.c:3514-3515 —
the v7.3.9 runtime-const mechanism — internal state, not
boot-observable — recorded); (iv) the percpu window (0.060345 —
separate future unit — NOT M-B.14 scope).

**M-B.14b LANDED 2026-12-17** (the payload integration + the boot
matrix ×8; evidence docs/evidence/mb14-vfs-caches-early-20261217/):
`mb14_vfs_caches_early` at the payload position (after the mb9 zone
cluster, before the mb10 zonelist cluster — the golden order
Initmem/unavailable → Dentry/Inode → zonelists verified in the
flag-2048 capture). The sizing input = the payload's free-memblock
page count at the window = the golden zonelists `Total pages` figure
(the same free-range sum). The hand-derived pins ×4 (the M-B.10
pattern — derived FIRST): m256 32768/16384 + m512 65536/32768 +
m2048 262144/131072 + m4096 524288/262144 — ALL byte-exact vs the
goldens (the m2048 golden anchor 262144/9/2097152 + 131072/8/1048576
✓). The boot matrix ×8: reg ×4 compare_boot.py strict DIFF-PASS +
flag ×4 check_meminfo/check_zonemap DIFF-PASS; 8/8 RAN-TO-END; 0
panic markers; reg ×4 emit 0 hash lines (the gate discipline). The
memblock_alloc side effect modeled (the §3.17 DECISION — alloc_range
top-down + the reserved-list growth +3MB): the Memory: reserved delta
+3584K = the hash 3072K + the image growth ~512K (decomposed; the
available+reserved == total identity holds). Open items: (i) RESOLVED
(the pins derived + empirically verified ×4); (ii) RESOLVED (the
top-down bump shape — the position unobservable beyond the totals;
the +3072K reserved delta verified); (iii) recorded (internal); (iv)
the percpu window = the NEXT dependency-ready unit. clippy: the two
manual_div_ceil warnings fixed (div_ceil — the buddy idiom); 8
pre-existing remain. Image sha256 42b0b917…3a95. **M-B.14 COMPLETE.**


### 3.18 M-B.15 design analysis (2026-12-17) — the percpu window
(setup_per_cpu_areas)

**Trigger**: design §3.17 open item (iv) — the percpu window (the
golden `setup_percpu: NR_CPUS:64 nr_cpumask_bits:4 nr_cpu_ids:4
nr_node_ids:1` @ 0.058671 + `percpu: Embedded 53 pages/cpu s176920
r8192 d31976 u524288` @ 0.060345 — reference-defconfig-boot.log
lines 93-94). Position: setup_per_cpu_areas (init/main.c:1031) —
BETWEEN mm_core_init_early (:1023) and vfs_caches_init_early (:1059 —
the M-B.14 Dentry/Inode window).

**The boot chain** (line-verified):
- setup_per_cpu_areas (arch/x86/kernel/setup_percpu.c:111):
  - print 1 (:117 — pr_fmt KBUILD_MODNAME = "setup_percpu"):
    `NR_CPUS:%d nr_cpumask_bits:%d nr_cpu_ids:%u nr_node_ids:%u` —
    NR_CPUS = 64 (CONFIG_NR_CPUS — defconfig), nr_cpumask_bits ≡
    nr_cpu_ids (cpumask.h:79 — `#define nr_cpumask_bits nr_cpu_ids` —
    the alias explains the equal 4/4), nr_cpu_ids (boot-derived — the
    possible-CPU count; QEMU -smp 4), nr_node_ids (boot-derived — the
    NUMA node count; 1).
  - the allocator: pcpu_embed_first_chunk(PERCPU_FIRST_CHUNK_RESERVE,
    dyn_size, atom_size = PMD_SIZE, ...) (:148 — the embedded first
    chunk; x86_64 atom = PMD) → pcpu_build_alloc_info (percpu.c:2814)
    → the sizing → print 2. (The page-first-chunk fallback :157 — not
    taken; the embedded succeeds.)
- print 2 (mm/percpu.c:3116 — pr_fmt "percpu"): `Embedded %zu
  pages/cpu s%zu r%zu d%zu u%zu` — PFN_DOWN(size_sum), static_size,
  reserved_size, dyn_size, unit_size.

**The sizing arithmetic** (FULLY reconstructable — percpu.c:2836-2931
+ the constants):
- reserved_size = PERCPU_FIRST_CHUNK_RESERVE = PERCPU_MODULE_RESERVE
  = 8192 (setup_percpu.c:43 — x86_64; percpu.h:19 — CONFIG_MODULES=y).
- dyn_size (input) = PERCPU_MODULE_RESERVE + PERCPU_DYNAMIC_RESERVE −
  PERCPU_FIRST_CHUNK_RESERVE = 8192 + 28672 − 8192 = 28672
  (setup_percpu.c:132-133; PERCPU_DYNAMIC_RESERVE = 28 << 10 = 28672 —
  percpu.h:71, BITS_PER_LONG 64; PERCPU_DYNAMIC_SIZE_SHIFT = 10 —
  percpu.h:47, !CONFIG_KMALLOC_PARTITION_CACHES).
- static_size = __per_cpu_end − __per_cpu_start (percpu.c:2822) = the
  kernel binary's `.data..percpu` section size = **176920** (VERIFIED:
  readelf — section size 0x2b318 = 176920; nm — __per_cpu_start
  ffffffff8387d000 / __per_cpu_end ffffffff838a8318; delta = 0x2b318).
  **IMAGE-SPECIFIC** (the reference kernel's percpu variables).
- size_sum = PFN_ALIGN(static_size + reserved_size + max(dyn_size,
  PERCPU_DYNAMIC_EARLY_SIZE)) (percpu.c:2837-2838; PERCPU_DYNAMIC_
  EARLY_SIZE = 20 << 10 = 20480 — percpu.h:57) = PFN_ALIGN(176920 +
  8192 + 28672) = PFN_ALIGN(213784) = 217088 = 53 pages.
- dyn_size (output) = size_sum − static_size − reserved_size = 31976
  (percpu.c:2839).
- min_unit_size = max(size_sum, PCPU_MIN_UNIT_SIZE = PFN_ALIGN(32K) =
  32768) = 217088 (percpu.c:2847; percpu.h:25).
- alloc_size = roundup(217088, atom_size = PMD_SIZE = 2 MiB) = 2 MiB =
  2097152 (percpu.c:2850).
- upa (best) = 4 (the units-per-alloc wastage loop — percpu.c:2885-
  2912; the single local group group_cnt[0] = 4; upa = 8 → wasted 4 >
  num_possible/3 = 1 → skip; upa = 4 → wasted 0, allocs 1 → best;
  upa = 2 → allocs 2 > 1 → break).
- unit_size = alloc_size / upa = 2097152 / 4 = 524288 (percpu.c:2931).
- pages/cpu = PFN_DOWN(size_sum) = 53.
- **GOLDEN VERIFICATION**: 53 pages/cpu ✓, s176920 ✓, r8192 ✓,
  d31976 ✓, u524288 ✓ — ALL five reconstructed exactly.

**The scope constraint (the decisive finding)**: static_size (176920)
is **IMAGE-SPECIFIC** — the reference kernel binary's `.data..percpu`
section size (all the kernel's DEFINE_PER_CPU variables). The Ferrinux
boot payload is a minimal image with **NO** `.data..percpu` section
(grep — no percpu in link.ld/main.rs; the payload does not invoke
setup_per_cpu_areas at all). Therefore the percpu Embedded print
**CANNOT be byte-exactly reproduced** by the boot-slice payload — the
payload's static_size would be ~0, yielding radically different values
(s~0, pages/cpu ~reserved+dyn only). This is the SAME CLASS as the
"Memory:" figure (§3.4 — image-specific, reported-not-required): the
value reflects the specific kernel binary's percpu data layout, which
the minimal boot payload does not possess. It becomes reproducible only
when the full kernel rewrite produces a percpu layout (a later phase).

**The NR_CPUS print (print 1)** is partially reproducible (NR_CPUS =
CONFIG; nr_cpu_ids/nr_node_ids boot-derived) — but it is one line in
the same window, and modeling it alone (without the Embedded print)
has low value + requires the boot-derived nr_cpu_ids/nr_node_ids
(open item (i)).

**The decomposition / decision**:
- **DEFER the percpu window** (both the print reproduction and the
  mechanism modeling): the Embedded print is image-specific (blocked
  by the kernel binary's percpu layout — absent until the full kernel
  rewrite produces it). Tracked as a later-phase item (dependency-
  ordered); NOT a boot-slice DIFF-PASS target.
- The memory slice's boot-print window is otherwise COMPLETE (e820 →
  memblock/reservations → zones → zonelists → buddy → SLUB →
  Dentry/Inode → Memory:). The two other unmodeled early prints
  (`Kernel command line` @ 0.061591 — print_kernel_cmdline :1036;
  `printk: log buffer` @ 0.062690 — printk init) are OUT of the
  memory-slice scope (cmdline protocol + printk subsystem — later
  slices).
- **The next dependency-ready unit**: a new slice/design note (Phase 3
  item 1 remainder — page tables/VM — or item 2 — interrupts/timers),
  assessed against the broader slice status.

**The open items**: (i) the nr_cpu_ids / nr_node_ids derivations
(setup_nr_cpu_ids — init/main.c:1030; the NUMA node count) — needed
only if the NR_CPUS print is modeled standalone; (ii) the percpu
window revisit timing (when the full kernel's percpu layout exists);
(iii) whether the NR_CPUS print is worth standalone modeling (low
value — deferred with the window).


### 3.19 M-B.16 design analysis (2026-12-17) — the page-tables/VM
slice (the mm_core_init tail AFTER Memory:)

**Trigger**: PLAN item 1 remainder (page-tables/VM) + the deviation
ledger "buddy/zones/page-tables absence (Phase 3.1+ subsequent
units)". Position: the mm_core_init tail AFTER the Memory: emit —
the mechanism chain the boot payload does not yet model. (Scope
note §1: "page tables/VM proper" is tracked here as the
dependency-ordered later unit of item 1; this section is its
analysis, per the §3.17/§3.18 accumulation pattern.)

**The chain (line-verified, mm/mm_init.c:2670-2690)**:
- :2670 kmem_cache_init — ALREADY MODELED (mb13e_slub_init; design
  §3.15; the SLUB crate rust/mm/slub + the "SLUB:" banner).
- :2677 ptlock_cache_init (mm/memory.c:7803):
  `page_ptl_cachep = kmem_cache_create("page->ptl",
  sizeof(spinlock_t), 0, SLAB_PANIC, NULL)` — a single
  kmem_cache_create over the existing SLUB crate.
- :2678 pgtable_cache_init — **WEAK NO-OP on x86**:
  init/main.c:803 `void __init __weak pgtable_cache_init(void) { }`;
  only powerpc/arm64/sparc/riscv/sh override it. x86 allocates page
  tables via alloc_pages — NO page-table cache exists. (This
  resolves the "definition elusive in mm/*.c" recon: there IS no
  x86 definition — the generic weak stub is the x86 behavior.)
- :2679 debug_objects_mem_init (lib/debugobjects.c:1547) —
  CONFIG_DEBUG_OBJECTS unset (defconfig) → no-op (record).
- :2680 vmalloc_init (mm/vmalloc.c:5529) — THE VM CORE:
  vmap_area_cachep = KMEM_CACHE(vmap_area, SLAB_PANIC) + per-cpu
  vmap_block_queue/vfree_deferred init + vmap_init_nodes +
  vmap_init_free_space + the vmap-node shrinker.
- :2685 init_espfix_bsp — x86 espfix (CPU-feature dependent).
- :2687 pti_init (arch/x86/mm/pti.c:626): `if
  (!boot_cpu_has(X86_FEATURE_PTI)) return;` — under QEMU (no PTI
  CPU feature) + CONFIG_PAGE_TABLE_ISOLATION absent from defconfig
  → no-op (record; runtime condition open item (i)).
- :2689 mm_cache_init (kernel/fork.c:3156): the mm_struct cache —
  TASK-MODEL dependent (Phase 3.3+) → DEFER.
- :2690 execmem_init (mm/execmem.c:595 → __execmem_init) — module
  exec memory → DEFER (modules slice).

**x86 page-table setup (init_mem_mapping, arch/x86/mm/init.c:758)**:
the direct physical mapping (memory_map_top_down/bottom_up +
load_cr3(swapper_pg_dir) + flush_tlb) — runs in setup_arch BEFORE
Memory:. The payload's boot page tables (2MiB/4GiB direct map)
already cover it (recon) — NOT part of the post-Memory: mechanism
chain. Recorded as covered (no new unit).

**The SLUB-crate API for the cache-creation units**:
kmem_cache_create<const CAP>(state, model, zonelist, order_cfg,
name, object_size, args, flags) (rust/mm/slub/src/create.rs:343) —
ptlock_cache_init maps directly (name "page->ptl", object_size
sizeof(spinlock_t), flags SLAB_PANIC). KMEM_CACHE(vmap_area,
SLAB_PANIC) expands to __kmem_cache_create_args("vmap_area",
sizeof(struct vmap_area), {.align = __alignof__(vmap_area)},
SLAB_PANIC) (include/linux/slab.h:496) — the M-B.16c input (the
struct size = open item (ii)).

**Placement + verification**: the new window lands at the END of
mb5c_memory_accounting (rust/arch/x86/kernel/kernel-x86-64/src/main.rs), AFTER the
Memory: emit (:2830), flag-gated like mb13e/mb12 (flag ×4 boots
exercise it; reg ×4 unchanged — the strict-protocol regression gate
holds). Silent mechanism → NO new output → the boot matrix stays
green. Verification = host unit tests (the SLUB crate's
kmem_cache_create over the seeded model) + the flag ×4 boots
exercising the mechanism; NO observable diff (recorded honestly —
the post-Memory: chain emits nothing in the golden between Memory:
and devtmpfs, which are later slices).

**The first coherent unit (M-B.16b)**: the post-Memory: cache
window HEAD — ptlock_cache_init (kmem_cache_create "page->ptl") +
pgtable_cache_init (x86 weak no-op record) + debug_objects_mem_init
(no-op record). Rationale: the cache-creation mechanisms at the
chain head, SLUB-dependent (the existing crate), establishing the
post-Memory: window placement + pattern. Small but coherent.

**Decomposition**:
- M-B.16b: ptlock_cache_init + pgtable_cache_init no-op +
  debug_objects no-op record (the head cache window; the window
  pattern).
- M-B.16c: vmalloc_init (the VM core — vmap_area cache + nodes +
  free space; the largest unit).
- M-B.16d: pti_init + init_espfix_bsp (x86-specific; runtime/
  config dependent — record the no-op conditions).
- DEFER: mm_cache_init (task model, Phase 3.3+), execmem_init
  (modules).

**Open items**: (i) the pti_init runtime condition (X86_FEATURE_PTI
under QEMU — verify the no-op empirically in M-B.16d); (ii) the
vmap_area struct size for the M-B.16c KMEM_CACHE modeling (the
baseline struct layout — image/baseline specific); (iii) whether the
post-Memory: window is flag-gated or unconditional (flag-gated
chosen — consistency with mb13e/mb12 + the regression gate);
(iv) the vmalloc free-space interaction with the buddy model
(M-B.16c — the vmap_init_free_space over the MB11 model).


**M-B.16b/c LANDED 2026-12-17** (the post-Memory: cache windows;
evidence docs/evidence/mb16-pgtable-head-20261217/ + docs/evidence/
mb16c-vmalloc-area-cache-20261217/):
- **M-B.16b** (commit 6b94c1f): `mb16_pgtable_head_window` — ptlock_
  cache_init (mm/memory.c:7803 — kmem_cache_create "page->ptl",
  object_size = sizeof(spinlock_t) = 4 on x86_64 defconfig:
  !DEBUG_SPINLOCK/!DEBUG_LOCK_ALLOC → raw_spinlock = arch_spinlock_t
  qspinlock union 4 bytes) + pgtable_cache_init (x86 weak no-op) +
  debug_objects_mem_init (no-op) records. Boot matrix ×8 green
  (reg ×4 compare_boot strict + flag ×4 check_meminfo/check_zonemap;
  0 panic; silent).
- **M-B.16c**: `mb16c_vmalloc_init` — the vmalloc_init head (mm/vmalloc.
  c:5540 — KMEM_CACHE "vmap_area"), object_size = sizeof(struct
  vmap_area) = **72** (va_start 8 + va_end 8 + rb_node 24 + list 16 +
  union 8 + flags 8; vmalloc.h:71-89), align = __alignof__ = **8**
  (the KMEM_CACHE .align — distinct from ptlock align 0). Boot matrix
  ×8 green (0 panic; silent).
- **THE SLICE MODELABLE CONTENT IS EXHAUSTED**: the rest of vmalloc_init
  (vmap_init_nodes kmalloc_objs, vmap_init_free_space rbtree, per-cpu
  vbq/vfree spinlock/workqueue/xarray, the shrinker) is BLOCKED on the
  Phase 3.2 concurrency/data-structure primitives; pti_init/init_espfix_
  bsp are no-ops under QEMU (no X86_FEATURE_PTI); mm_cache_init (task
  model, Phase 3.3+) + execmem_init (modules) deferred. The dependency
  analysis (PLAN item 1 → item 2) → NEXT: the Phase 3.2 concurrency-
  primitives slice (spinlock/rbtree/workqueue/xarray/kmalloc_objs — the
  vmalloc_init unlock).

**M-B.19 (the vmalloc_init continuation — decomposition recorded
2026-12-17, M-B.19a landed)**: the kmalloc_objs primitive (M-B.19a —
rust/mm/slub sheaf.rs; size_mul + kmalloc_objs → kmalloc_charge) lands
the first unlock piece. **The structural finding that sizes the
continuation** (the probe — tools/reference/vmalloc_struct_sizes.sh,
the M-B.13f.3 recipe; compile-time _Static_asserts prove the branch):
`struct vmap_node` (mm/vmalloc.c:959-975 — the size-segregated pools
`vmap_pool pool[256]` (24 B each) + rb_list busy/lazy (32 B) +
purge_list/purge_work/nr_purged) = **6272 B** (hand-verified: 6144 +
4 + 1 + pad 3 + 32 + 32 + 16 + 32 + 8); the vmap_init_nodes consumer
(:5472 — `kmalloc_objs(*vn, n, GFP_NOWAIT)`, n = clamp(
num_possible_cpus, 1, 128) = 4 under the golden's -smp 4) products
**4 × 6272 = 25088 > KMALLOC_MAX_CACHE_SIZE (8192)** → the baseline
takes the **LARGE kmalloc path** (`__do_kmalloc_node` :5482-5487 →
`___kmalloc_large_node` :5422-5450 — get_order(25088) = 3 →
`alloc_frozen_pages_noprof(GFP_NOWAIT|__GFP_COMP, 3)` → vmstat
unconditional unreclaimable +32768 → `__SetPageLargeKmalloc`). The
slub crate's `KmallocChargeTooLarge` fail-loud was the recorded
out-of-scope boundary — M-B.19b.1 lands the large path transcription
(`kmalloc_large` — the order-boundary guard `order > MAX_PAGE_ORDER →
Ok(None)` = the baseline NULL outcome (no zone's free_area covers an
order above the maximum; the vmap_init_nodes pr_err path :5477-5479
consumes it), the bug-mask guard first (the baseline order of
operations; GFP_NOWAIT = 0x2800 never trips — bits 11/13 ⊂
GFP_BITS_MASK), __GFP_COMP added (:5432 — decode-inert), the node
boundary (the alloc_slab_page precedent), the frozen convention
recorded (page-ownership wrapper — selection-outcome-equivalent), the
vmstat + the `LargeKmallocTable` (__SetPageLargeKmalloc — the
kfree/__ksize back-off consumers out of slice; the mechanism lands
with the allocator).
**Decomposition**: b.1 the slub large-kmalloc path (DONE — LP1-LP4
pins; SH2/KM2 pins updated to the large-path outcomes) → b.2 the
rust/mm/vmalloc crate (the vmap_node model + the vmap_init_nodes flow:
the n-gate/clamp, the globals vmap_nodes/nr_vmap_nodes/vmap_zone_size
(the single-node defaults :982-984 — nr=1/zone=1), the
for_each_vmap_node init loop :5484-5499 (busy/lazy RB_ROOT +
INIT_LIST_HEAD + spin_lock_init ×2 + the pool[i] head/len ×256 +
pool_lock), the kmalloc_objs None → pr_err branch) → b.3 the payload
integration (mb19b after mb16c — flag-gated, silent; the vmlist
import loop :5556-5567 — the payload's vmlist ≡ empty (no vmalloc
before this point — recorded); vmap_init_free_space (rbtree) +
vmap_initialized + the shrinker stay DEFERRED (the rbtree/shrinker
primitives); the per-cpu vbq loop :5542-5551 stays DEFERRED (the
per-cpu runtime — design percpu-slice.md open item (i))).
**Verification discipline**: the struct sizes probe-verified (the
compile-time assertions); the large-path pins hand-derived (the SH3
charging-derivation reuse); the payload boot matrix at b.3.


## 4. Sub-unit decomposition (each = one commit, evidence classes per PROGRESS.md)

### M-B.5a — e820 processing (crate `arch/x86/kernel/e820/`)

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

**Status: IMPLEMENTED + VERIFIED 2026-12-17** — crate `arch/x86/kernel/bootparam/`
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

**Status: IMPLEMENTED + VERIFIED 2026-12-17** — crate `mm/memblock/`
(RegionList sorted-insert + union-merge, observationally equivalent to
the baseline gap-insertion + contiguous-merge; `ingest_e820_table` bridge
= e820.c:1332-1347 mirror; 18 host tests incl. exact golden physpages
524157) + e820 trim primitives (`arch/x86/kernel/e820/src/trim.rs`: `range_update`
= e820.c:476-541, `range_remove` = :555-608, `trim_bios_range` =
setup.c:753-775; append-during-iteration faithful; 8 host tests incl. the
golden page-0 scenario) + payload integration (link.ld geometry symbols,
gated `mb5c_memory_accounting`: 64K-low + kernel-image + initrd
reservations → trim → ingestion → `RAMDISK:` + `Memory:` lines).
**Verification**: 38/38 host tests; ELF geometry audit — every Memory:
section figure genuine (0K rwdata = 64 B, 0K rodata = 960 B, both < 1024);
regression gate (no flag, golden conditions) strict DIFF-PASS + zero
emission; flagged boots `-m 256/512/2048/4096` (design §5.3 matrix
COMPLETE) RAN-TO-END + content parity **DIFF-PASS ×4** via
`tools/tests/check_meminfo.py` (RAMDISK content identical; format
identical; totals identical 261620K/523764K/2096628K/4193780K; totals ==
e820-derived physpages on BOTH sides of every capture). Image
`7837d37b…973b`. Pre-buddy model divergences recorded (§3.5): golden
available+reserved ≠ total by 3284-4452K (buddy overhead); section
figures image-specific; trim primitives' C-oracle leg LANDED
2026-12-17 post-close-out (tools/oracle/e820/ extension — DIFF-PASS,
928 dump lines / 53 scenarios; `docs/evidence/mb5c-trim-oracle-20261217/`).
Evidence: `docs/evidence/mb5c-memblock-20261217/`.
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
  (custom loader needed);
  table-full drops DURING trim operations not corpus-exercised (headroom
  discipline; the table-full path itself is covered by the M-B.5a
  rangeadd scenarios).
- LANDED post-M-B.5c (2026-12-17): e820 trim primitives C-oracle leg —
  tools/oracle/e820/ extension (real frozen range_update/range_remove/
  trim_bios_range fragments from e820.c + setup.c), DIFF-PASS 928 dump
  lines / 53 scenarios; evidence
  `docs/evidence/mb5c-trim-oracle-20261217/`.
- LANDED M-B.7 (2026-12-17): initrd relocate branch (§3.6) — M-B.7a
  allocation primitives (rust/mm/memblock/src/alloc.rs), M-B.7b payload
  hard-path integration (mb5c_memory_accounting relocate branch +
  panic_model_no_ramdisk_room; boot regression easy-path DIFF-PASS x2),
  M-B.7c C-oracle differential (tools/oracle/initrd-relocate/, 34 frozen
  fragments, 18 scenarios, DIFF-PASS 159 dump lines). The differential
  CAUGHT + FIXED a real defect: RegionList::remove single-pass
  reconstruction clobbered unread slots on split (two-phase port of
  memblock_isolate_range/remove_region landed; regression test
  remove_split_clobber_regression). Boot level stays regression-only
  (decision 7: hard path unreachable under the fixed QEMU harness).
  Evidence `docs/evidence/mb7-initrd-relocate-20261217/`.
- LANDED M-B.8 (2026-12-17): the four setup.c reservation flows (§3.7) —
  setup_data walk (D1: full walk, early_memremap-failure branches
  unmodelable/recorded), reserve_bios_regions (D2: verbatim; ACTIVE on
  QEMU — probe: subarch 0, reserve [0x9F000,0x100000) = 97 pages = the
  golden zone-DMA unavailable span, cross-validation recorded),
  trim_snb_memory (D3: gate faithful — QEMU 0:2.0 = default NIC
  8086:10d3 ∉ snb_ids → FALSE), reserve_brk (D4: recorded NO-OP — no
  brk mechanism in the slice; trigger: page-table unit). Probe
  instrument `mb8_probe` (ferrinux.probe-gated, stays in-tree). Boot
  evidence: reg strict DIFF-PASS (zero emission) + flag-2048 content
  DIFF-PASS; Memory: figures moved only via image growth (§3.4 class —
  the BIOS reservation adds 0 pages to reserved∩memory, verified).
  Evidence `docs/evidence/mb8-reservation-flows-20261217/`.
- LANDED M-B.8 addendum (2026-12-17): C-oracle leg for the four
  flows — tools/oracle/reservation-flows/ (16 frozen fragments from
  setup.c + ebda.c + bios_ebda.h + platform-quirks.c + the memblock
  reserved-list engine; 20-scenario corpus: QEMU-actual composition +
  bios clamp/pull-down/boundary/gate variations + snb gate open/closed
  paths + setup_data single/chain/INDIRECT + combined + brk no-op +
  overlap-merge; every scenario hand-derived first; DIFF-PASS 102 dump
  lines). No kernel code changed. Evidence
  `docs/evidence/mb8-reservation-flows-20261217/` (oracle-run.log +
  dumps + provenance).
- ANALYZED M-B.9a (2026-12-17): zone/memmap emission unit — design
  §3.8. Frozen chain + emission formats + computation model + ALL FOUR
  config goldens hand-derived; the m4096 section-validity trap resolved
  (for_each_valid_pfn = present-section granularity); decisions D6-D10
  (gating/positions; NUMA fake-node prints included, NODE_DATA print
  unmodeled — §3.4 allocation-address class; zonelists cluster deferred
  to Phase 3.2; MAX_ARCH_PFN hardware-derived). Implementation
  (M-B.9b) + C-oracle (M-B.9c) pending — the ledger item "buddy/zones
  absence" partially closes at M-B.9b (emission only; buddy itself
  stays Phase 3.2+).
- LANDED M-B.9b (2026-12-17): zone/memmap emission unit — payload
  implementation (mb9_*: e820 end_ram_pfn walk + per-call last_pfn
  prints; NUMA dummy-fallback prints (D7); zone cluster = span loop +
  Zone ranges/Movable/Early-ranges + Initmem/memoryless +
  calculate_node_totalpages + memmap walk with persistent hole_pfn +
  the for_each_valid_pfn section-validity counter; new ConsoleOut
  formatters hash018llx/hashlx/str_pad8) + NEW tool check_zonemap.py
  (byte-exact pattern-group comparison). Boot matrix 8/8 RAN-TO-END:
  reg ×4 strict DIFF-PASS + zero-emission gate; flag ×4 zonemap
  DIFF-PASS (the m4096 trap reproduces byte-exact: Normal:33
  attribution + two last_pfn prints) + meminfo DIFF-PASS ×4. Memory:
  figures moved only via image growth (§3.4 class). Evidence
  `docs/evidence/mb9-zone-memmap-20261217/`.
- LANDED M-B.9c (2026-12-17): zone/memmap C-oracle differential —
  `tools/oracle/zone-memmap/` (generate_oracle.py extracts 22 frozen
  fragments with per-fragment sha256 provenance + a generator-time
  IS_ENABLED=CONFIG_SPARSEMEM_VMEMMAP assertion for the harness
  simplification; span loop + prints and the Initmem block are harness
  copies of frozen TEXT) + 10-scenario shared corpus (S1-S4 the four
  boot-evidence configs at oracle level — m4096 attribution trap; six
  edges: mid-holes, section-aligned end, above-4G P2 ZERO edge + count-0
  hole, ACPI inclusion, limit-clamp+break, DMA/DMA32 boundary-crossing)
  vs the Rust mirror `rust/mm/memblock/tests/zone_memmap_oracle_dump.rs`:
  **DIFF-PASS 198 dump lines, 10/10 scenarios** first full run.
  First-pass hand-derivation slips (S1-S4 region-2 overlap; S8 node
  start 0x100) caught by the cross-check — derivations corrected with
  slip record (reservation-flows precedent). Post-commit sanity on the
  citation-fix image: reg strict DIFF-PASS + 0 emission; flag-2048
  meminfo + zonemap DIFF-PASS. **Phase 3.1 (boot/memory slice)
  complete** — remaining slice items (M-B.5d IDT bridge, D8 zonelists
  cluster) are Phase 3.2. Evidence: `docs/evidence/mb9-zone-memmap-
  20261217/` (oracle-run.log, oracle-dump.txt, rust-dump.txt,
  provenance.json, README addendum).
- LANDED M-B.10b (2026-12-17): zonelist window — payload
  implementation (`mb10_zonelist_cluster`: the four mm_core_init-window
  prints — Fallback order / Built zonelists + Total pages / Policy zone
  / mem auto-init; vm_total_pages = Σ zone_present over populated zones;
  mobility gate 512 × 4 = 2048; D12 ferrinux.meminfo gating; D13
  positions after the zone cluster, before Memory:) + the M-B.9
  computation-hoisting refactor (`Mb9ZoneModel` / `mb9_zone_model` — the
  spanned/absent/present model is the SINGLE SOURCE for both units) +
  check_zonemap.py group [4] (the zonelist window; trailing-space +
  double-space shapes encoded). Boot matrix 8/8 RAN-TO-END: reg ×4
  strict DIFF-PASS + 0 emission; flag ×4 four-group zonemap + meminfo
  DIFF-PASS. ALL FOUR Total-pages values golden-exact (65405/130941/
  524157/1048445 = Σ zone_present == the golden Memory: totals ×4) +
  m4096 Policy zone: Normal reproduces. Evidence
  `docs/evidence/mb10-zonelist-20261217/`. M-B.10c (C-oracle) pending.
- LANDED M-B.10c (2026-12-17): zonelist window C-oracle differential —
  `tools/oracle/zone-memmap/` extended (design §3.9 D14 + its
  implementation note): 12 new frozen fragments (34 total; mmzone.c
  zone_in_nodemask/__next_zones_zonelist; gfp.h gfp_zone; page_alloc.c
  zoneref_set_zone/build_zonerefs_node/build_zonelists_in_node_order/
  build_thisnode_zonelists/find_next_best_node/build_zonelists
  (CONFIG_NUMA occurrence)/nr_free_zone_pages; mempolicy.h
  check_highest_zone; string_choices.h str_on_off) + the GFP_ZONE_TABLE
  0xa == ZONE_MOVABLE generator assertion + the harness environment
  (gfp chain, zoneref/zonelist, single-node nodemask simplifications —
  all cited) + corpus extended to 12 (S11 tiny-mem mobility-off; S12
  boundary-2048 strict-`<`) + the G guard records. **DIFF-PASS 318
  dump lines, 12/12 scenarios**; the four golden-config windows
  reproduce the M-B.10b boot evidence EXACTLY at oracle level. Corpus-
  comment corrections: the S11/S12 G derivations ("G 1 2" → "G 0 2" —
  ZONE_DMA = 0) + the S1 derivation typo (0x7eddf → 0x7efdf). Evidence
  `docs/evidence/mb10-zonelist-20261217/` (oracle-run.log, oracle-dump.
  txt, rust-dump.txt, provenance.json, README addendum).
- ANALYZED M-B.11a (2026-12-17): buddy allocator unit — design §3.10
  (PLAN §4 item 1 remainder; the skeleton working-notes record at
  `docs/design/buddy-skeleton-notes.md` is SUPERSEDED). The boot free
  path mapped end-to-end with line-verified citations (memblock_free_all
  → free_unused_memmap NO-OP (VMEMMAP) → reset_all_zones_managed_pages
  (managed = 0 AFTER the zonelist window — §3.9 step-3 model stands) →
  for_each_free_mem_range → __free_memory_core (HIGHMEM-unset clamp) →
  __free_pages_memory chunk decomposition (MAX_PAGE_ORDER 10) →
  memblock_free_pages → __free_pages_core(MEMINIT_EARLY) (ClearPage-
  Reserved + refcount 0 + managed restore) → __free_pages_ok(FPI_TO_
  TAIL) → free_one_page → split_large_buddy (pageblock-order cap) →
  __free_one_page insert+coalesce (FPI_TO_TAIL → tail insert; shuffle
  off)); the allocation path core mapped (entry → get_page_from_freelist
  → watermarks-at-boot-0 → rmqueue → pcp batch-1 pass-through (D19) →
  rmqueue_buddy → __rmqueue smallest/claim/steal + fallbacks table +
  should_try_claim_block + expand). D16-D20 recorded (payload scope +
  the OPEN page-state representation decision; verifiability — no
  direct golden print, oracle-level differential + consumer boot
  DIFF-PASSes; the Dentry/Inode-cache correction — MEMBLOCK-based,
  future vfs-caches unit, positioned BEFORE the zonelist window; pcp
  pass-through; recorded unmodeled list). Config facts verified
  (COMPACTION=y capture-inactive-at-boot; MEMCG/MEMORY_HOTPLUG/
  PAGE_REPORTING/DEBUG_PAGEALLOC/SHUFFLE/CMA/THP/MEMORY_ISOLATION/
  UNACCEPTED off; MAX_PAGE_ORDER 10; NR_PAGE_ORDERS 11; PAGE_ALLOC_
  COSTLY_ORDER 3) + the M-B.11b verify-list. Sub-units: M-B.11b boot
  free path (payload + oracle), M-B.11c allocation core (payload +
  oracle), M-B.11d consumer-integration prep.
- LANDED M-B.11b (2026-12-17): buddy boot free path — rust/mm/page_alloc
  crate (FreeRangeWalk = __next_mem_range lockstep; zone_spans
  transcription; the frozen free chain __free_memory_core →
  __free_pages_memory → memblock_free_pages → __free_pages_core →
  __free_pages_ok → free_one_page → split_large_buddy → __free_one_page
  merge loop; the pageblock mt machinery + the mobility gate) +
  tools/oracle/buddy-free (54 frozen fragments, sha256 provenance +
  the IS_ENABLED pin assertion; the harness zone model = the
  NODE-CLAMPED span transcription; the conservation invariants Σ
  listed == Σ managed == Σ vmstat == T loud-abort) + the 8-scenario
  shared corpus (B1-B8 hand-derived FIRST; the B4/B8 first-pass slips
  corrected against the oracle authority) — **DIFF-PASS 558 dump
  lines, 8/8 scenarios**. D16 RESOLVED (counts + conservation + the
  per-range transient positional index + the ListSink layering; the
  cross-range buddy soundness proven — the head-block-containment
  argument). The pageblock mt story resolved (§3.10 refinements
  inline: the memory∩zone pageblocks are MOVABLE via the memmap walk;
  change_pageblock_range never fires via the buddy-pair argument).
  Payload integration: mb11_buddy_free_path (the baseline mm_core_init
  position; NoopSink; SILENT on success D17; the fail-loud conservation
  sentinel); PLACEMENT NOTE — flag-gated with mb5c (the baseline is
  unconditional; the unconditional placement deferred to M-B.11c/d).
  Bring-up defect caught by the differential + fixed (the merge loop's
  missing per-mt count decrement — B2 3072 != 2048). **BOOT STACK
  FINDING (pre-existing, fixed)**: the payload's 4 KiB boot stack was
  a DEVIATION (baseline BOOT_STACK_SIZE 0x4000 — boot.h:36-37) AND
  chronically over-committed (peak 4424 B pre-M-B.11b — the excess
  wrote into the .bss tail below boot_stack, latent-benign by layout
  luck) → fixed to 0x4000 (peak 4496 B << 16384). Boot matrix 8/8
  RAN-TO-END: reg ×4 strict DIFF-PASS + flag ×4 meminfo/zonemap
  DIFF-PASS; the model conservation passes on all four real geometries
  (0 sentinel markers). Evidence
  `docs/evidence/mb11-buddy-free-20261217/`.
- LANDED M-B.11c (2026-12-17): buddy allocation core — the D21/D22
  design (§3.10 refinements 2026-12-17) implemented + differentially
  verified. **M-B.11c-b the Rust allocation core** (rust/mm/page_alloc/src/
  alloc.rs — 12 sub-pieces, 74 hand-derived pins): the per-(zone,
  order, mt) BLOCK LISTS representation (D21 — ALLOC_LIST_CAP=64 fixed
  capacity; the list order head-first; expand adds the upper halves to
  the HEAD — :1754 list_add) + the frozen chain transcription: store +
  smallest/expand (1) / fallbacks+steal (2) / pageblock mt map (3a) /
  block-move (3b) / prep_move zone-straddle guard (3c) / claim
  dispatch FULL+PARTIAL (4 — the alike_pages signed i64 for the
  order-10 pageblock crossing; the boost_watermark/ALLOC_KSWAPD branch
  dead — watermarks 0) / __rmqueue dispatch + RmqueueMode (5a) / the
  buddy workers nr_pcp_alloc D19 + rmqueue_buddy + rmqueue_bulk (5b) /
  the pcp pass-through + rmqueue entry (5c) / the gfp decode
  gfp_migratetype+gfp_zone (5d-i) / AllocContext + ac construction
  (5d-ii) / get_page_from_freelist boot-reduced zonelist walk (5d-iii
  — watermarks 0 → the FIRST zone with a non-NULL rmqueue; the
  bridge-provided zonelist — the M-B.10 order). **M-B.11c-c the
  C-oracle leg** (tools/oracle/buddy-alloc/ — 89 frozen fragments:
  the 54-fragment free chain reused via the buddy-free generator
  import + the 35-fragment alloc chain; provenance.json sha256 per
  fragment; the IS_ENABLED set extended CONFIG_CMA/
  CONFIG_TRANSPARENT_HUGEPAGE pinned unset) + the harness (the
  buddy-free copy + the ALLOC EXTENSION + the get_page_from_freelist
  boot-reduced walk copy — the watermark gate IMPLEMENTED with the
  frozen fragments; the observational-equivalence argument recorded) +
  the 12-scenario corpus (D22 BOTH families — A1-A9 synthetic-list +
  B-1..B-3 layout-back; ALL hand-derived FIRST; the derivations
  matched the oracle on the first run) — **DIFF-PASS 136 dump lines,
  12/12 scenarios**; the per-alloc conservation (Σ listed + Σ
  allocated == pre-total; Σ vmstat == Σ listed) checked after EVERY
  allocation (loud abort). The movable_pages=0 corpus discipline
  recorded (no LRU/movable-ops pages — the M-B.11d page-state table
  lifts it; the partial-claim threshold with a nonzero movable count
  is the hardest fidelity point — :1529-1531). Evidence
  `docs/evidence/mb11c-buddy-alloc-20261217/`. The CLIPPY correction
  recorded (the earlier per-piece "zero warnings" verifications were a
  grep artifact — the pre-existing buddy warnings fixed; the buddy
  package now warning-free). M-B.11d (consumer-integration prep: the
  page-state table + the payload alloc integration / D21
  reconciliation at the real geometries) NEXT.
- LANDED M-B.11d (2026-12-17): consumer-integration prep — the D16
  OPEN POINT RESOLVED + the page-state table + the corpus discipline
  lifted + the payload bridge. **d-1 the representation decision**:
  uniform CAP 64 → 1024 as a CONST GENERIC (`BuddyAllocModel<CAP>`;
  the payload config ALLOC_LIST_CAP = 1024 = the 4 GiB/4 MiB
  theoretical bound; the host tests + the mirror instantiate 64 —
  the 1.4 MB CAP-1024 model overflows the 2 MiB libtest stack — the
  empirical discovery; the alternatives rejected on the record: heap
  (none in the slice) / interval (the LIST-ORDER semantics are
  observable — drift risk) / arena (the future option)). **d-2 the
  page-state table**: the per-pageblock LRU counter + the mark/unmark
  API (the LRU-page-not-free scan; the AllocError +3 fail-loud
  variants; the counter-only blind spot recorded) + prep_move's
  num_movable read side (page_has_movable_ops ALWAYS false in the
  slice — cited). **d-3 the oracle corpus**: the X records (the
  stream-order attachment to the next Q) + the harness PageLRU real
  flag read + the 5 scenarios (the A11/A12 + A14/A15 single-variable
  differential pairs + the A13 consumer-flow) — DIFF-PASS 176 lines,
  17/17; the first 136 IDENTICAL to the M-B.11c-c evidence
  (behavior-neutral); the two first-pass derivation slips caught by
  the pins + corrected against the frozen source (the mt encoding +
  the expand page[size] form — the M-B.9c precedent). **d-4 the
  payload bridge (the D21 handoff)**: del_pfn + the Mb11SeedSink
  (the ListSink replay — the mirror's ListLog pattern) + the seeded
  run + the full prep (the zone ranges / the mobility gate / the
  pageblock mt map; the LRU table empty at boot) + the per-cell
  conservation vs the free result + the sentinels (the marker + HALT
  pattern). **Boot matrix 8/8**: reg ×4 strict DIFF-PASS + flag ×4
  meminfo/zonemap DIFF-PASS; **0 FERRINUX-PANIC-MODEL markers** —
  the conservation passed on ALL FOUR real geometries (the empirical
  CAP-1024 test: the m4096 o10 ~768 < 1024); the Memory: figures
  moved via the image growth (bss 83K→1505K / reserved→1652K — the
  §3.4 image-specific class; the available+reserved == total identity
  ×4; the TOTALs = the goldens). Evidence
  `docs/evidence/mb11d-buddy-alloc-integration-20261217/`. The buddy
  unit (M-B.11a-d) COMPLETE — the consumer units (the slab/vfs-caches
  era; the runtime free path; the heap) are the NEXT dependency-ready
  work (they exercise the seeded model's allocation paths + the
  page-state transitions at the real geometries).
