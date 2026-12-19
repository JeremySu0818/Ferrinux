# Design note — x86 compressed-boot image milestone (M-B.6)

Slice rule per the mission PLAN: baseline source citations FIRST (all
line-verified against the frozen tree v7.3.9 `d88db0afbbce`,
`/home/jeremy/ferrinux-ref/linux`, read-only, on 2026-12-17), then the
slice architecture and decisions. Companion notes:
`docs/design/x86-boot-slice.md` (M-B.1 image format + QEMU load contract,
verified), `docs/design/x86-memory-slice.md` (M-B.5 memory slice).

This note covers the ledger's "image milestone" item: decompress-gz boot
integration (M-B.4 decision: in-tree pure-Rust decompressor, boot
integration lands here) + compression in the image build (xtask-side
host gzip — build tooling).

## 1. Baseline analysis (line-verified facts)

### 1.1 Image composition

- `bzImage = pad4k(setup.bin) || payload-image`, where the payload-image
  is the **decompressor**: `arch/x86/boot/Makefile:64` (`bzImage:
  setup.bin vmlinux.bin`), `:68-69` (`OBJCOPYFLAGS_vmlinux.bin := -O
  binary -R .note -R .comment -S`; `vmlinux.bin: $(obj)/compressed/vmlinux`)
  — i.e. arch/x86/boot/vmlinux.bin = objcopy of the COMPRESSED build's
  vmlinux (the decompressor). The kbuild command recorded in M-B.1
  (`.bzImage.cmd`): `(dd if=setup.bin bs=4k conv=sync; cat vmlinux.bin)`.
  Reference sizes: setup.bin 17,980 B → padded 20,480 B (40 sectors);
  boot/vmlinux.bin 15,467,520 B; bzImage 15,488,000 B.
- The decompressor image (`arch/x86/boot/compressed/`, Makefile:87-108
  `vmlinux-objs-y`): head_64.S + misc.c + piggy.o + string/cmdline/error/
  kernel_info/cpuflags + (config-gated) kaslr.o, early_serial_console.o,
  idt_64.o, pgtable_64.o, ident_map_64.o, sev/tdx/efi/acpi/mem...
  Linked **at address 0, PIE** (`compressed/vmlinux.lds.S`: `. = 0;` with
  "parts of head_64.S assume startup_32 is at address 0"; Makefile:53-56
  "Compressed kernel should be built as PIE since it may be loaded at any
  address by the bootloader"). Runtime addressing via the `rva(X)`
  convention (head_64.S:79: `(X) - startup_32`). Reference nm evidence:
  startup_32=0x0, _ehead=0x2c4, _text=0xeaef40, _end=0xf02000.
- **kbuild bare-`vmlinux` resolution** (fact that trireme analysis had to
  settle): in `compressed/Makefile`, bare `vmlinux` prerequisites resolve
  to `$(objtree)/vmlinux` = the MAIN kernel (kbuild recursion cwd), while
  `$(obj)/vmlinux` = the decompressor. Evidence: `compressed/vmlinux.bin`
  = 44,740,128 B = objcopy of the MAIN vmlinux (`-R .comment -S`, no
  `-O binary` → stays ELF; savedcmd `objcopy -R .comment -S vmlinux
  arch/x86/boot/compressed/vmlinux.bin`); `voffset.h` values = main-kernel
  VAs (VO__text=0xffffffff81000000 = nm of main vmlinux _text).

### 1.2 Compression input + piggy format

- Input stream: `vmlinux.bin.all = vmlinux.bin ++ vmlinux.relocs`
  (compressed/Makefile:12-18 comments, :132-133; relocs =
  `arch/x86/tools/relocs` over `vmlinux.unstripped`, :125-130; reference:
  bin 44,740,128 + relocs 840,000 = 45,580,128 — the M-B.4 differential
  ground truth).
- Compression rule: `cmd_gzip = cat $(real-prereqs) | $(KGZIP) -n -f -9`
  (scripts/Makefile.lib:339-340). gzip itself appends CRC32+ISIZE
  ("Bzip2 and LZMA do not include size in file... so we have to fake
  that; append the size as a 32-bit littleendian number **as gzip does**"
  — Makefile.lib:345-347; gzip needs no size_append).
- `mkpiggy.c:40-67`: reads the LAST 4 bytes as `olen` (LE u32 = ISIZE =
  output size); `ilen = ftell` AFTER the fread → **full file size** (the
  read advances the position). Emits: `.rodata..compressed` section with
  `input_data`/`input_data_end` (.incbin of the whole gz file, trailer
  included); absolute symbols `z_input_len = ilen`, `z_output_len = olen`;
  `.rodata` u32 variables `input_len = ilen`, `output_len = olen`.
  Reference nm evidence: z_input_len = 0xEAEC6E = 15,395,950 = gz FILE
  size; z_output_len = 0x2B77F60 = 45,580,128 = bin+relocs; input_data
  offset 0x2c4, input_data_end 0xeaef32 (blob len = 15,395,950 ✓ =
  z_input_len).
- Consumption: misc.c:341-342 `extern unsigned int input_len, output_len;`
  + `extern unsigned char input_data[]`; `__decompress(input_data,
  input_len, NULL, NULL, outbuf, output_len, NULL, error)`
  (misc.c:354-355) — RAW-DEFLATE semantics per M-B.4 (rust/lib/decompress
  mirrors lib/decompress_inflate.c; trailer never enforced — the 4-byte
  ISIZE tail + CRC ride along harmlessly inside input_len).

### 1.3 Decompressor boot flow (head_64.S + misc.c)

- Entry ABI: payload offset 0 = `startup_32` ("32bit entry is 0 and it is
  ABI so immutable!"); 64-bit entry at payload+0x200 (`startup_64`,
  "64bit entry is 0x200 and it is ABI so immutable!", head_64.S:283-284).
- startup_32: GDT/segments/boot_stack, verify_cpu, PAE + 6-page early
  page tables (BOOT_INIT_PGT_SIZE) building an IDENTITY map, long-mode
  switch (CR0.EFER dance) → startup_64.
- startup_64 (head_64.S:282-446): cld/cli; segments zeroed; **%rbp =
  decompression target**: `#ifdef CONFIG_RELOCATABLE` → align
  (runtime startup_32, BP_kernel_alignment) if ≥ LOAD_PHYSICAL_ADDR,
  `#else`/fallback → `%rbp = LOAD_PHYSICAL_ADDR` (:314-322); stack:
  `%ebx = BP_init_size - rva(_end); %rsp = rva(boot_stack_end) + %ebx`
  (:325-333 — stack sits in the init_size area above the decompressor
  image); 5-level paging toggle; bss clear; GDTR repoint; `load_stage2_idt`;
  `initialize_identity_maps(%r15=boot_params)`; `extract_kernel(%rdi=
  %r15, %rsi=%rbp)` (:466-473); `movq %r15,%rsi; jmp *%rax` (:476-480 —
  entry returned in %rax, zeropage in %rsi).
- `LOAD_PHYSICAL_ADDR = ALIGN(CONFIG_PHYSICAL_START, PHYSICAL_ALIGN-1)`
  (page_types.h:32); reference defconfig: PHYSICAL_START=0x1000000,
  PHYSICAL_ALIGN=0x200000 → 0x1000000. `MIN_KERNEL_ALIGN` = 1<<PMD_SHIFT
  = 2 MiB on x86_64 (boot.h:11-15).
- `extract_kernel` (misc.c:407-536) sequence: save boot_params ptr;
  `hdr.loadflags &= ~KASLR_FLAG` (:413-414; KASLR_FLAG = 1<<1,
  bootparam.h:14); `parse_mem_encrypt` (:415); **`sanitize_boot_params`**
  (:417 — the decompressor sanitizes; the main kernel sanitizes again,
  idempotent per M-B.5b); video mode (:419-427); `early_tdx_detect`
  (:437); `early_sev_detect` (:440); `console_init` (:447); RSDP
  `acpi_rsdp_addr = get_rsdp_addr()` (:453); heap = static `boot_heap`
  (:457-460, :339); `needed_size = max(output_len, kernel_total_size)`
  ALIGN 2 MiB (:464-475; kernel_total_size = VO__end − VO__text from
  voffset.h, :334-337); `choose_random_location(input_data, input_len,
  &output, needed_size, &virt_addr)` (:490-494); validations: alignment,
  heap < 64 TiB, virt+needed ≤ KERNEL_IMAGE_SIZE, and
  `#ifndef CONFIG_RELOCATABLE: virt_addr != LOAD_PHYSICAL_ADDR → error`
  (:496-512); `accept_memory` (SEV-only, :515-518); `decompress_kernel`
  (:521); `cleanup_exception_handling` (:529); return `output +
  entry_offset` (:536).
- `choose_random_location` (kaslr.c:864-910; the REAL one — reference
  defconfig CONFIG_RANDOMIZE_BASE=y): `nokaslr` cmdline → return (output
  untouched); sets KASLR_FLAG in loadflags; `mem_avoid_init(input,
  input_size, *output)` records unsafe ranges; `min_addr =
  min(*output, 512M)` aligned to PHYSICAL_ALIGN; `find_random_phys_addr`
  walks e820 for a random hole ≥ output_size; virt via
  `find_random_virt_addr(LOAD_PHYSICAL_ADDR, ...)`. The `!RANDOMIZE_BASE`
  build gets an EMPTY stub (misc.h:104-115) — with CONFIG_RELOCATABLE=n
  the %rbp=LOAD_PHYSICAL_ADDR fixed-destination shape (head_64.S:322) is
  the baseline's own non-relocatable behavior.
- `decompress_kernel` (misc.c:344-362): heap init; `__decompress(...)`
  (< 0 → return ULONG_MAX); `entry = parse_elf(outbuf)`;
  `handle_relocations(outbuf, output_len, virt_addr)`; return entry.
- `parse_elf` (misc.c:281-330): reads the decompressed image's ELF
  header + phdrs; each PT_LOAD memmoved to `p_paddr` (or
  `output + (p_paddr − LOAD_PHYSICAL_ADDR)`); returns
  `ehdr.e_entry − LOAD_PHYSICAL_ADDR` (:330) — the main kernel's e_entry
  = its startup_64 = _text → entry_offset 0 for the reference.
- `handle_relocations` (misc.c:198-274; format comment :232-247): the
  reloc blob rides at the END of the decompressed stream — walk BACKWARD
  from `output + output_len − 4`: first the 64-bit set until a zero
  terminator, then `reloc--` into the 32-bit set. Each entry = a kernel
  VA (sign-extended); `delta = min_addr − LOAD_PHYSICAL_ADDR` (32-bit) /
  `virt_addr − LOAD_PHYSICAL_ADDR` (64-bit, :250-251); `map = delta −
  __START_KERNEL_map` (self-map adjustment, :219); range check
  [min_addr, min_addr + (VO___bss_start − VO__text)] (:204, :243-245);
  `*(u32*)ptr += delta` / `*(u64*)ptr += delta` (:246, :258). `delta == 0`
  → "No relocation needed..." early return (:224-227). `!NEED_RELOCS` →
  inline no-op (:276-280).
- Early console gating (why the golden log has NO decompressor messages):
  `console_init` (arch/x86/boot/early_serial_console.c:149-157) =
  `parse_earlyprintk()` + (if unset) `parse_console_uart8250()` — the
  latter requires `console=uart8250,io,...` / `console=uart,io,...`
  (:117-147). Golden conditions (`console=ttyS0 panic=-1`) trigger
  NEITHER → `early_serial_base = 0` → `__putstr` silent. Empirically
  confirmed: zero "Decompressing"/"early console" matches in
  `tests/golden/reference-defconfig-boot.log`.
- `error()` (compressed/error.c:17-25): warn text via error_putstr +
  " -- System halted" + `while (1) asm("hlt")`.
- `init_size` formula (header.S:496-522), ARITHMETIC-VERIFIED against the
  reference build: `ZO_z_extra_bytes = (ZO_z_output_len >> 8) + 131072`;
  `ZO_z_extract_offset = ZO_z_output_len + extra − ZO_z_input_len` (when
  out > in; else extra); `ZO_z_min_extract_offset = max(pagealign
  (ZO__ehead − ZO_startup_32), pagealign(extract_offset))`;
  `ZO_INIT_SIZE = ZO__end − ZO_startup_32 + min_extract`;
  `VO_INIT_SIZE = VO__end − VO__text`; `INIT_SIZE = max(ZO, VO)`.
  Reference: extra = 178,047+131,072 = 309,119; extract = 45,580,128+
  309,119−15,395,950 = 30,493,297 → pagealign 30,494,720; ehead−startup32
  = 708 < extract; ZO_INIT = 15,736,832+30,494,720 = **46,231,552** = the
  built header field ✓; VO_INIT = 43,454,464 < ZO_INIT ✓.
  Runtime consumer: the %rsp placement arithmetic (head_64.S:325-333) —
  init_size = "linear memory required during initialization" (boot.rst
  field table).
- Reference header decode (built bzImage, offsets per boot.rst table +
  M-B.1 verification): setup_sects 40 (field 39 @0x1f1); syssize @0x1f4 =
  966,720 paras = 15,467,520 B = the DECOMPRESSOR image size (ceil/16);
  protocol 0x020f @0x206; loadflags 0x01 @0x211 (LOADED_HIGH);
  code32_start 0x100000 @0x214; initrd_addr_max 0x7fffffff @0x22c;
  kernel_alignment 0x200000 @0x230; relocatable_kernel 1 @0x234;
  min_alignment 21 @0x235; xloadflags 0x7f @0x236; cmdline_size 2047
  @0x238; **payload_offset 0x2c4 @0x248 = ZO_input_data** (offset of the
  compressed blob from the beginning of the protected-mode code,
  boot.rst:773-789 — "The payload may be compressed... determined using
  the standard magic numbers"; **payload_length 15,395,950 @0x24c = the
  gz file size**); **pref_address 0x1000000 @0x258** (= LOAD_PHYSICAL_ADDR
  = the KERNEL's preferred address; the decompressor itself loads at
  code32_start/prot_addr 0x100000 — QEMU's load contract, M-B.1 design
  doc:75-92: protocol ≥ 0x202 + LOADED_HIGH → real_addr 0x10000,
  cmdline_addr 0x20000, prot_addr 0x100000; pref_address is not used by
  QEMU's -kernel path); init_size 46,231,552 @0x260; handover_offset
  15,452,880 = ZO_efi32_stub_entry @0x264 (EFI-only; 0 when
  !CONFIG_EFI_HANDOVER_PROTOCOL, header.S:524-538); kernel_info_offset
  15,457,696 = ZO_kernel_info @0x268 (the "LToP" block, kernel_info.S;
  protocol ≥ 2.15 feature communication).
- zoffset.h generation (boot/Makefile:74-86): nm of the decompressor
  vmlinux → ZO_ symbol offsets; header.S consumes ZO_input_data (via
  payload_offset), ZO_kernel_info, ZO_z_* absolute symbols (mkpiggy's
  `z_input_len = N` assignments — ABSOLUTE in nm, verified: A-type).

## 2. Slice architecture (decision record)

Milestone artifacts: a **compressed-layout image** becomes the default
dist artifact; the uncompressed layout stays buildable (regression
differential). Sub-unit names M-B.6a/b/c (§3).

- **D1 — Stub crate `arch/x86/boot/compressed/`** (new, no_std): the image
  payload at 0x100000. Reuses the M-B.1-proven entry mechanics
  (entry32 GDT/segments/stack/LM-check → PAE → 6-page identity page
  tables covering [0, 4 GiB) → CR3/EFER.LME/CR0 0x80050033 → 64-bit
  entry64), which the baseline decompressor performs with the same
  primitives (head_64.S startup_32/64). The stub's entry64 sets its own
  segments/stack (mirroring our payload's proven entry64 contract) and
  calls the stub Rust main. Linked at 0x100000 (non-relocatable; the
  protocol loads the payload there — code32_start, QEMU prot_addr).
- **D2 — Deterministic destination = the payload's link base
  (0x1000000)**. This is the baseline's OWN non-relocatable shape:
  head_64.S:314-322 (`#else`/fallback → %rbp = LOAD_PHYSICAL_ADDR) +
  misc.c:508-511 (`!RELOCATABLE` → virt_addr must equal
  LOAD_PHYSICAL_ADDR). KASLR (`choose_random_location`, kaslr.c:864-910:
  mem_avoid_init/find_random_phys_addr/find_random_virt_addr/nokaslr)
  is NOT implemented — recorded deviation #1 (destination randomization
  is not observable in the slice's protocol output; the QEMU -m
  conditions all provide RAM at 0x1000000).
- **D3 — Payload relinked at PAYLOAD_BASE = 0x1000000; flat binary +
  constant entry offset 0x200**. link.ld gains a `DEFINED(PAYLOAD_BASE)
  ? PAYLOAD_BASE : 0x100000` base (bare `cargo build` keeps the old
  default; xtask passes `--defsym PAYLOAD_BASE=0x1000000`). The baseline
  decompresses an ELF (parse_elf segment placement, misc.c:281-330) and
  returns `e_entry − LOAD_PHYSICAL_ADDR`; our payload is a single
  contiguous flat image whose 64-bit entry is the protocol-ABI constant
  payload+0x200 ("64bit entry is 0x200 and it is ABI so immutable!",
  head_64.S:283-284; boot.rst 64-bit contract) → entry_offset = 0x200,
  no parse_elf, no relocs. Recorded deviation #2/#3 (baseline: ELF +
  relocs tool + !NEED_RELOCS no-op shape misc.c:276-280 for the reloc
  step — our stream carries no relocs at all since the payload is
  non-relocatable).
- **D4 — Handoff contract** = the 64-bit boot protocol (the baseline's
  own decompressor→kernel handoff, head_64.S:476-480): 64-bit mode,
  paging enabled, identity map covering the payload image + stack +
  zeropage + cmdline (the stub's 6-page PD map covers [0, 4 GiB) —
  payload at 0x1000000 inside; head_64.S:284-291 "We depend on an
  identity mapped page table being provided that maps our entire
  kernel..., zero page and command line"), `%rsi` = zeropage physical,
  jump to `PAYLOAD_BASE + 0x200`. The payload's entry64 is verified
  self-contained (sets its own segments/stack; preserves %rsi → %r15 →
  rust_main) — it does not depend on entry32 having run. Recorded
  deviation #10: the slice payload never accesses ≥ 4 GiB (e820 comes
  from the low zeropage); -m 4096 covered by boot evidence.
- **D5 — Stub mirrors extract_kernel's zeropage-observable effects only**:
  `sanitize_boot_params` (reuse rust/arch/x86/kernel/bootparam — the baseline decompressor
  sanitizes at misc.c:417; idempotent with the payload's own sanitize,
  proven M-B.5b) + `hdr.loadflags &= ~KASLR_FLAG` (misc.c:413-414;
  KASLR_FLAG = 1<<1). Deferred with records (deviation #4): RSDP get
  (misc.c:453 — acpi_rsdp_addr not consumed by the slice), parse_mem_
  encrypt (:415), TDX/SEV detect (:437-440), video mode (:419-427),
  console_init (:447 — NO early console in the stub; the baseline is
  silent under golden conditions anyway, §1.3 gating — parity holds;
  earlyprintk=/console=uart8250,io, paths recorded as future console
  work), 5-level toggle, stage2 IDT, accept_memory (SEV-only),
  cleanup_exception_handling, needed_size/e820 validation of the
  destination (the baseline's non-relocatable shape validates virt_addr
  only; we add no e820 walk — QEMU always provides RAM at the link base;
  recorded).
- **D6 — Stub stack = static boot stack** (the stub image's own .boot_bss,
  as the payload does today) instead of the baseline's init_size-area
  arithmetic (head_64.S:325-333). Safe: the extraction area
  [0x1000000, 0x1000000+init_size) can never touch the stub image at
  [0x100000, stub_end ≈ 0x12xxxx). Recorded deviation #5.
- **D7 — init_size published per the header.S formula** with our
  ZO_/VO_ equivalents (protocol fidelity for loaders; runtime consumer
  is D6's static stack): `ZO_INIT_SIZE = stub__end − stub_startup_32 +
  min_extract`, where min_extract/extract/extra mirror header.S:496-513
  with `z_input_len = gz file size`, `z_output_len = payload.bin size`,
  `ehead − startup_32` = stub's entry-section extent; `VO_INIT_SIZE =
  payload.bin size` (our flat "vmlinux.bin" span ≡ file size);
  `INIT_SIZE = max(ZO, VO)`. The formula is unit-tested against the
  REFERENCE values (46,231,552 from §1.3 arithmetic) as a differential
  formula check.
- **D8 — Header fields (compressed layout)**: pref_address @0x258 =
  PAYLOAD_BASE (0x1000000) — resolves the setup.S:58-60 tracked
  deviation for this layout (baseline shape: LOAD_PHYSICAL_ADDR);
  payload_offset @0x248 = input_data's offset within the stub image
  (xtask reads the stub ELF symbol; mirrors ZO_input_data semantics —
  boot.rst:773-789); payload_length @0x24c = gz file size; syssize
  @0x1f4 = ceil(stub_len/16) (baseline semantics verified: reference
  966,720 paras = decompessor size); init_size @0x260 per D7;
  code32_start @0x214 = 0x100000 (unchanged); kernel_alignment/min_
  alignment/relocatable_kernel/xloadflags/loadflags/cmdline_size/
  protocol: UNCHANGED from the current template (relocatable_kernel 0,
  xloadflags 0x01 — deviation #7: we do not claim EFI-handover/5-level/
  mem-encrypt features the slice does not implement; kernel_info_offset
  /handover_offset = 0 (absent) — deviation #7b; QEMU -kernel path
  proven with these values since M-B.1).
- **D9 — Piggy integration**: xtask generates a stub-crate include
  (gitignored, build_info_gen.rs pattern): absolute constants
  `PIGGY_INPUT_LEN` (= gz file size) / `PIGGY_OUTPUT_LEN` (= payload.bin
  size) + a `global_asm!` block placing the blob via `.incbin` in
  `.rodata..compressed` with `input_data`/`input_data_end` symbols
  (mkpiggy.c:52-61 mirror; incbin path absolute). The stub reads the
  constants, not memory variables (equivalent representation of mkpiggy's
  `.long input_len/output_len` — deviation recorded in D9 note: the
  baseline's misc.c reads the .rodata u32s; the VALUES are identical,
  both sides' observable behavior depends only on the values).
- **D10 — Compression tooling**: xtask runs host `gzip -n -f -9` on
  payload.bin (the baseline's exact KGZIP invocation, Makefile.lib:340) —
  build tooling in the AGENTS-permitted class (like gcc/ld/objcopy; E-001
  register note). The trailer is gzip's own CRC32+ISIZE; mkpiggy-style
  olen = last 4 bytes LE; input_len = full file size (§1.2 ftell-after-
  fread fact).
- **D11 — Error path**: decompression failure → `hlt` loop (the
  baseline's error() halt shape, error.c:23-25) WITHOUT message text (no
  console in the stub — deviation #6; unreachable in practice: xtask
  generates the blob from the payload at build time and the host
  round-trip test gates it, §3 M-B.6b).
- **D12 — Uncompressed variant preserved**: xtask `--layout
  uncompressed|compressed` (default switches to compressed at this
  milestone; the uncompressed image remains buildable for the regression
  differential and keeps pref_address 0x100000 per its documented
  deviation). The setup block is layout-independent (jumps to
  code32_start = 0x100000 = entry32 ABI — unchanged, setup.S:448).

## 3. Sub-unit decomposition

- **M-B.6a — design note** (this document): commit.
  — **ACHIEVED 2026-12-17** (`c2db774`).
- **M-B.6b — implementation**: stub crate + piggy generation + payload
  relink (PAYLOAD_BASE) + xtask compressed assembly/header patching +
  layout flag + ABI asserts parameterized. Host tests: (1) image-level
  round-trip — extract the blob from the built image at the header's
  payload_offset, decompress with rust/lib/decompress → byte-exact
  payload.bin; (2) trailer/length semantics (input_len = file size,
  output_len = trailing u32); (3) INIT_SIZE formula unit test vs the
  reference arithmetic (§1.3: 46,231,552); (4) header assembly asserts
  (field-by-field vs §1.3/D8); (5) uncompressed layout regression build.
  — **ACHIEVED 2026-12-17** (`f3bb585`, smoke-verified): stub crate
  `arch/x86/boot/compressed/` (standalone); piggy gen; gzip -n -f -9;
  payload relink via `--defsym` (link.ld base-relative 0x200 anchor
  bug found+fixed); `--layout` flag; INIT_SIZE formula + 4 unit tests
  (reference arithmetic exact); record-JSON generator defect found+fixed
  (pre-mb6b records invalid — frozen). Smoke: uncompressed regression
  strict DIFF-PASS; compressed strict DIFF-PASS + stub silence;
  compressed flagged content DIFF-PASS; round-trip byte-exact per build.
- **M-B.6c — verification**: boot evidence per §4; captures into
  tests/golden + docs/evidence/mb6-compressed-boot-20261217/; design/
  status/ledger updates; commit.
  — **ACHIEVED 2026-12-17**: image `e10d0a53…6ac0`
  (`build-record-mb6c.json`); 5 boots all RAN-TO-END; strict protocol
  compare DIFF-PASS (conditions 7/7, e820 9/9 + gaps 5/5, all 14
  protocol lines byte-exact, stub silence confirmed); gated content
  parity DIFF-PASS ×4 (256/512/2048/4096; totals == e820-derived
  physpages both sides; av+res==total invariant holds). Evidence:
  `docs/evidence/mb6-compressed-boot-20261217/`; goldens
  `tests/golden/ferrinux-mb6c-*`. Close-out defect recorded (meta
  naming `<tag>.log.meta` vs `${C%.log}.meta` — first formal compare
  ran check [1] skipped; re-run corrected). Not claimed: non-QEMU
  loaders; cross-build byte-identical images (banner timestamp
  normalized by policy).

## 4. Verification strategy

1. **Host (M-B.6b tests above)** — all reproducible commands recorded.
2. **Boot differential (golden conditions)**: compressed image under
   `q35/qemu64/2048M/4smp`, append `console=ttyS0 panic=-1` → RAN-TO-END
   + `compare_boot.py` STRICT DIFF-PASS (protocol block unchanged: the
   payload's emitted lines are content-identical; only its link base
   moved). Gate: the stub emits NOTHING (no early console, D5) — extra
   lines would fail the strict comparator.
3. **Content parity with flag**: `ferrinux.meminfo` runs at
   -m 256/512/2048/4096 → `check_meminfo.py` DIFF-PASS ×4 (RAMDISK
   identical; Memory: TOTAL identical — e820/physpages unchanged;
   reserved/available figures may shift by the image-extent page count —
   image-specific per design §3.4 caveat, format+total+invariant are the
   hard checks).
4. **Uncompressed regression**: rebuild --layout uncompressed → boot
   strict DIFF-PASS (the xtask layout refactor must not disturb the
   proven path).
5. **Stub silence check**: grep the compressed captures for stub-side
   output (expect zero beyond the protocol block).
6. Raw logs + meta per run; every mismatch investigated; no universal-
   equivalence claims from finite tests.

## 5. Deviation ledger for this milestone (explicit, with triggers)

1. Non-relocatable + no KASLR: deterministic destination = link base
   (baseline's own !RELOCATABLE shape; kaslr.c machinery deferred to the
   KASLR/PHYSICAL unit — trigger: relocatable-kernel milestone).
2. Flat payload binary + constant entry offset 0x200 (baseline: ELF +
   parse_elf + relocs; trigger: relocatable/ELF payload unit).
3. No relocs in the stream (!NEED_RELOCS no-op shape, misc.c:276-280).
4. extract_kernel observable-effect subset (D5): sanitize + KASLR_FLAG
   clear mirrored; RSDP/parse_mem_encrypt/TDX/SEV/video/console_init/
   5-level/stage2-IDT/accept_memory deferred (none affect slice-observable
   state; triggers: ACPI unit, SEV/TDX unit, console unit, 5-level unit).
5. Static stub stack (baseline: init_size-area arithmetic).
6. Error path halts without message text (no stub console).
7. Header claims kept minimal: xloadflags 0x01, kernel_info_offset/handover_
   offset 0 (baseline 0x7f/EFI/ZO_kernel_info — we do not claim
   unimplemented features; loaders tolerate absence, QEMU-proven since
   M-B.1).
8. Host gzip -n -f -9 = baseline KGZIP invocation (build tooling class).
9. 32-bit decompressor path (head_32.S) not mirrored (x86_64 target;
   trigger: i386 milestone).
10. Identity map = [0, 4 GiB) (stub's 6-page construction); slice
    payload never touches ≥ 4 GiB (e820 from low zeropage); -m 4096 boot
    evidence covers the harness condition.
    **SUPERSEDED 2026-12-20 (F.12a)**: the assumption broke the first
    time payload code WROTE to buddy-allocated pages — on the 4096M
    q35 fixture ZONE_NORMAL RAM sits at 4-5 GiB and the descending
    zonelist allocates it FIRST, so the F.12a hash-table init loops
    faulted at >4 GiB (silent halt; no identity mapping). The stub
    page tables are now a flat 66-page 64 GiB identity map (PML4 1 +
    PDPT 64 entries + PD 32768 entries, 64-bit stepping with adc
    carry at the 4 GiB wrap; INIT_SIZE propagates automatically from
    `decomp_image_end`). Baseline `__startup_64` instead computes
    mappings from the actual e820 max; our flat map stays loaded for
    the whole boot (D10 — CR3 never reloaded), so it must cover all
    allocatable RAM. 64 GiB covers every matrix fixture; documented
    D-deviation (KASLR/e820-driven mapping remains deviation #1
    territory).
11. QEMU -kernel ignores pref_address (M-B.1-verified load contract) —
    the field is set for loader fidelity (D8); behavior validated via
    QEMU only; other loaders unverified.
12. init_size runtime consumer simplified (D6) — the FIELD is published
    per formula (D7); a loader relying on the stack-placement semantics
    would observe a difference (none in the supported matrix).
