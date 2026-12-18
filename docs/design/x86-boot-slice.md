# Design note: x86_64 boot slice (first Rust kernel milestone)

Status: REFINED 2026-12-17 — grounded in baseline source analysis (v7.3.9 @
d88db0afbbce), QEMU loader source, and harness experiments. Implementation
proceeds milestone by milestone; each step verified against the golden capture.

## Goal

Produce a Ferrinux kernel image that is **loadable and bootable by the same
loaders under the same conditions as the baseline** (QEMU `-kernel` first;
GRUB/BIOS-disk/EFI paths as tracked later milestones), consuming the loader
ABI identically, and demonstrating early-boot observable behavior comparable
to the reference under the fixed harness (`tests/golden/`).

## Verified baseline evidence

### Image format (bzImage)

- `bzImage = pad4k(setup.bin) || payload` — kbuild command recorded in
  `.bzImage.cmd`: `(dd if=setup.bin bs=4k conv=sync; cat vmlinux.bin)`.
  Baseline: setup.bin 17,980 B → padded 20,480 B (40 sectors); payload
  starts at file offset `(setup_sects+1)*512`.
- Setup block link layout (`arch/x86/boot/setup.ld`), verified against built
  `setup.elf` symbols:
  - `.bstext` padded to 495; `.header` (hdr symbol **must be at 0x1f1** —
    linker ASSERT); `.entrytext` (`start_of_setup`); `.inittext/.initdata`
    (must end ≤ 5*512 — "very-old-loader check"); `.text/.text32`; `.pecompat`;
    `.rodata`; `.videocards`; `.data`; `.signature` (`setup_sig` =
    `LONG(0x5a5aaa55)` baked at link time); then `.bss` (zeropage etc.),
    `_end ≤ 0x8000` ("Setup too big!").
  - `setup_size = ALIGN(end_of_signature, 4096)`; `setup_sects = setup_size/512`
    with ASSERTs `5 ≤ setup_sects ≤ 64`; field at 0x1f1 stores `setup_sects-1`.
    Baseline values: setup_size 0x5000, setup_sects 40, field 39, `_end`
    0x59c0, `boot_params` (zeropage) at block offset 0x4770, `main` at 0x1156.
  - `.bss` is NOT in setup.bin (objcopy drops NOBITS); the setup code zeroes
    `__bss_start.._end+3` itself at entry (`rep stosl`), so bss beyond the
    loader-loaded region is still valid.
- Header part 1 (sector 0): fields at 0x1f1..0x1fe incl. `boot_flag 0xAA55`
  (verified in built image: `55aa` at 0x1fe). Sector-0 code is NOT executed on
  the QEMU `-kernel` path (entry is block+0x200); it matters for disk-boot
  fidelity (later milestone).
- Header part 2 at 0x200..: `_start` at 0x200 (short jmp to `start_of_setup`
  at 0x26c in baseline), `HdrS` @0x202, protocol **0x020f** @0x206,
  `kernel_version` ptr @0x20e, `type_of_loader` @0x210, `loadflags` @0x211,
  `setup_move_size` @0x212, `code32_start` @0x214 (default 0x100000),
  `ramdisk_image/size` @0x218/0x21c, `heap_end_ptr` @0x224, `cmd_line_ptr`
  @0x228, `initrd_addr_max` @0x22c (0x7fffffff), `kernel_alignment` @0x230
  (CONFIG_PHYSICAL_ALIGN = 0x200000), `relocatable_kernel` @0x234,
  `min_alignment` @0x235, `xloadflags` @0x236, `cmdline_size` @0x238,
  `hardware_subarch(_data)` @0x23c/0x240, `payload_offset/length` @0x248/0x24c,
  `setup_data` @0x250, `pref_address` @0x258, `init_size` @0x260,
  `handover_offset` @0x264, `kernel_info_offset` @0x268.
  (Offsets per boot.rst field table + header.S; setup_header is 119 bytes,
  capped at 144 by the 2-byte jump/length field reach.)
- `struct boot_params` (zeropage, 4 KiB) layout with offsets: screen_info
  0x000, apm_bios_info 0x040, tboot_addr 0x058, ist_info 0x060,
  acpi_rsdp_addr 0x070, hd0/hd1_info 0x080/0x090 (obsolete),
  sys_desc_table 0x0a0, olpc_ofw_header 0x0b0, ext_ramdisk_image 0x0c0,
  ext_ramdisk_size 0x0c4, ext_cmd_line_ptr 0x0c8, cc_blob_address 0x13c,
  edid_info 0x140, efi_info 0x1c0, alt_mem_k 0x1e0, **scratch 0x1e4**,
  e820_entries 0x1e8, eddbuf_entries 0x1e9, edd_mbr_sig_buf_entries 0x1ea,
  kbd_status 0x1eb, secure_boot 0x1ec, **sentinel 0x1ef (0xff)**, hdr 0x1f1,
  e820_table 0x2d0 (128 entries), eddbuf 0xd00. (`bootparam.h`,
  `Documentation/arch/x86/zero-page.rst` to be read during implementation.)
- xloadflags bits: XLF_KERNEL_64, XLF_CAN_BE_LOADED_ABOVE_4G,
  XLF_EFI_HANDOVER_32/64, XLF_EFI_KEXEC, XLF_5LEVEL(_ENABLED),
  XLF_MEM_ENCRYPTION (`bootparam.h:19-27`). loadflags: LOADED_HIGH,
  KASLR_FLAG, QUIET_FLAG, KEEP_SEGMENTS, CAN_USE_HEAP.
- kernel_info (protocol ≥2.15): "LToP" magic, fields header/size/size_total/
  setup_type_max; primary feature-communication path per boot.rst.
  (`arch/x86/boot/compressed/kernel_info.S`.)

### Loader behavior (QEMU `-kernel`, verified from QEMU master source)

`x86_load_linux()` in QEMU `hw/i386/x86-common.c` (fetched 2026-12-17):

- Checks `HdrS` @0x202, protocol @0x206. For protocol ≥ 0x202 + LOADED_HIGH
  ("high and recent"): `real_addr=0x10000`, `cmdline_addr=0x20000`,
  `prot_addr=0x100000`.
- Patches the in-memory setup copy: `cmd_line_ptr`(0x228)=cmdline_addr;
  `type_of_loader`(0x210)=**0xB0** (QEMU id); `loadflags |= CAN_USE_HEAP`
  (0x80); `heap_end_ptr`(0x224) = `cmdline_addr - real_addr - 0x200` (=0xFE00);
  `ramdisk_image/size` when initrd given; `vid_mode` when `vga=`.
- Hands everything to SeaBIOS via fw_cfg (KERNEL_ADDR/SIZE/DATA,
  SETUP_ADDR/SIZE/DATA, CMDLINE_*, INITRD_*) + option ROM `linuxboot_dma.bin`.
- initrd placed at `(initrd_max - size) & ~4095`; initrd_max from
  XLF_CAN_BE_LOADED_ABOVE_4G → UINT32_MAX, else protocol-gated.
- Bare ELF without PVH note is rejected (harness experiment 2026-12-17:
  "Error loading uncompressed kernel without PVH ELF Note") ⇒ bzImage
  protocol form is required for this path. PVH path exists but is
  Xen-specific (baseline `arch/x86/platform/pvh/` requires hvm_start_info);
  tracked as a later milestone, not the first-slice path.

### Real-mode entry contract (boot.rst "Running the Kernel" + baseline code)

- Loader jumps to **block+0x200** (`_start`): CS=(real_addr>>4)+0x20, IP=0;
  DS=ES=FS=GS=SS=real_addr>>4; SP=loader-chosen; interrupts disabled.
- Baseline `start_of_setup` (header.S:546+): es=ds, cld; **trusts loader SP
  when SS==DS** (recalculates only for LILO/LOADLIN: from `heap_end_ptr` or
  `_end` + STACK_SIZE=1024, dword-aligned); `sti`; normalizes CS via
  push ds/lret; checks `setup_sig == 0x5a5aaa55` (else
  "No setup signature found..." → die/hlt); zeroes bss; `call main` (16-bit C).
- Setup code is compiled `-m16` (REALMODE_CFLAGS, arch/x86/Makefile:52) —
  the baseline's real-mode logic is 16-bit C + asm interface code
  (pmjump.S, bioscall.S, header.S, copy.S).
- Stack/heap/cmdline layout (boot.rst "Sample Boot Configuration"): for
  protocol ≥ 2.02 the cmdline may sit above the 64K segment (QEMU: 0x20000);
  heap grows down from `heap_end_ptr`; stack below/near it.
- `go_to_protected_mode()` (pm.c): realmode_swtch hook or cli + NMI disable
  (port 0x70 val 0x80); `enable_a20()` (die on failure); reset IGNNE
  (0xf0/0xf1); mask PIC (0xa1=0xff, 0x21=0xfb); null IDT; boot GDT with
  GDT_ENTRY_BOOT_CS/BOOT_DS (+32-bit TSS entry "to keep Intel VT happy");
  `protected_mode_jump(code32_start, &boot_params + ds<<4)`.
- `protected_mode_jump` (pmjump.S): %esi=zeropage phys; CR0.PE; ljmp;
  32-bit: DS=ES=FS=GS=SS=__BOOT_DS(0x18), esp += cs<<4, ltr TSS,
  clear ecx/edx/ebx/ebp/edi, lldt 0, `jmpl *entry`.
  Per 32-bit boot protocol doc: at payload entry CS=__BOOT_CS(0x10),
  flat 4G segments, interrupts disabled, **%esi=boot_params**,
  %ebp/%edi/%ebx zero.

### Payload entry ABI (compressed/head_64.S, verified)

- **"32bit entry is 0 and it is ABI so immutable!"** — payload offset 0.
- Entry uses `BP_scratch+4` (zeropage+0x1e8... precisely BP_scratch+4 where
  scratch is at 0x1e4) as a 4-byte temporary stack for the call/popl
  relocation-delta trick; then GDT load, segment setup, boot_stack,
  `lretl` to $KERNEL32_CS, `verify_cpu` (long mode), PAE + early 4K page
  tables, long-mode switch; 64-bit entry at **payload+0x200** (64-bit boot
  protocol: "start address of loaded 64-bit kernel plus 0x200", %rsi=
  zeropage, paging enabled, identity map of init_size range).
- Relocation honors `BP_kernel_alignment` (header 0x230) when
  CONFIG_RELOCATABLE; decompression target sized by `BP_init_size`
  (header 0x260). Baseline defconfig: CONFIG_KERNEL_GZIP payload,
  CONFIG_RELOCATABLE=y, CONFIG_PHYSICAL_ALIGN=0x200000.

## Rust slice architecture (decision record)

### Real-mode language decision (M-B.1 prerequisite)

Stable rustc (1.99) has **no 16-bit real-mode codegen**; the baseline itself
splits this layer as asm interface code + `-m16` C logic. Decision:

- **Real-mode interface stubs in assembly** (inventoried exception,
  `docs/exceptions.md`): entry normalization, A20 enable sequences,
  int 15h E820 invocation, setup_sig check, bss zeroing, PM switch
  (GDT/CR0/ljmp), 32-bit landing + long-mode switch. These are CPU/firmware
  interface sequences — the "unavoidable external interfaces" category.
- **All substantive logic in Rust** at 32/64-bit above the PM switch:
  zeropage finalization, e820 validation/merging, cmdline handling, console,
  memory management, and everything after.
- Fixed-sequence fallback logic inside stubs (e.g., A20 method cascade)
  mirrors baseline behavior and is documented line-by-line in the exception
  register; no open-ended logic lives in assembly.
- Rejected alternative: nightly + custom 16-bit LLVM target (rust-boot
  style) — disproportionate stability/reproducibility risk for ~200 bytes
  of interface code; revisit only if stable tooling emerges.
- **No C anywhere** (baseline objects are never linked; stubs are original
  assembly written for Ferrinux, not transpiled or copied from baseline asm
  beyond behavior contracts documented above).

### Components

1. `arch/x86/boot/` — setup block: header fields (Rust `repr(C)` const
   builders in xtask verified against `setup_header` layout), `.code16`
   stubs, `.code32`/long-mode stubs, zeropage/data buffers, custom linker
   script mirroring setup.ld constraints (ASSERTs reproduced as xtask checks).
2. `rust/arch/x86/kernel/kernel-x86-64/` — payload crate (x86_64-unknown-none, no_std,
   panic=abort): offset-0 `.code32` entry stub → long mode → Rust 64-bit
   entry (zeropage in %rsi/%esi) → early console + boot-parameter
   processing (M-B.2/M-B.3) → controlled stop marker (first slice), then
   memory-management bridge (M-B.5).
3. `tools/xtask/` — image assembler + verifier (Rust build tooling):
   combines setup.bin + payload into bzImage-form image; computes/patches
   syssize, setup_sects field, init_size, payload_offset/length; enforces
   baseline layout ASSERTs (hdr@0x1f1, _end ≤ 0x8000, setup_sects ∈ [5,64],
   init sections ≤ 5 sectors, 0xAA55, HdrS, protocol 0x020f consistency);
   emits build record (hashes, sizes, field dump).

### First-slice payload policy (tracked deviations — explicit, not silent)

- **Uncompressed payload** for M-B.1..M-B.3 (protocol-valid; loaders do not
  inspect compression; `syssize` reflects actual size). Baseline uses gzip
  (defconfig). M-B.4 decision (recorded 2026-12-17, below): in-tree
  pure-Rust decompressor implemented + differentially tested; boot
  integration deferred to the image milestone (after M-B.5) with the
  deviation remaining explicit until then. Recorded in status-map.
  — **RESOLVED 2026-12-17 (M-B.6)**: boot integration landed; the
  compressed layout (stub + piggy, payload relinked at 0x1000000) is
  the xtask DEFAULT; the uncompressed layout remains buildable
  (`--layout uncompressed`) for the regression differential. Design +
  verification: `docs/design/x86-compressed-boot.md`,
  `docs/evidence/mb6-compressed-boot-20261217/`.
- **Non-relocatable** first slice (`relocatable_kernel=0`, canonical load
  addresses) — KASLR/relocatability is a later milestone (baseline defconfig
  has both; deviation tracked). The M-B.1 fixed-0x100000 payload address
  aspect is **RESOLVED for the compressed layout** (M-B.6: payload linked
  at the baseline `pref_address` 0x1000000 — the !RELOCATABLE fixed-
  destination shape, head_64.S:314-322); `relocatable_kernel=0` itself
  remains (KASLR not modeled — later milestone).
- **BIOS/QEMU path only** first; EFI stub/handover, kexec, PVH, SEV/TDX,
  disk-boot sector code, video modes = tracked later milestones (full
  baseline scope retained in status-map).

## Milestones (dependency-ordered)

- **M-B.1** boot sector + setup header + real-mode stubs + PM/long-mode
  landing + Rust 64-bit entry reached; image loads via `qemu -kernel`
  (loader acceptance = header/protocol/size fields correct).
  — **ACHIEVED 2026-12-17**: image `dist/ferrinux-mb1-x86_64.bin`
  (sha256 `b9af9fef67b23eff382c4df54ff9954a9490827d0d2ac5377b069f6f1963a38f`;
  record `dist/build-record-mb1.json`); QEMU `-kernel` acceptance +
  header patching verified from the guest side (protocol/type_of_loader/
  loadflags/cmdline/ramdisk visible through the zeropage); Rust 64-bit
  entry reached; zeropage observed (hdr/cmdline/ramdisk/alt_mem_k/
  kbd_status/e820 ×9); orderly shutdown; verdict RAN-TO-END; capture
  `tests/golden/ferrinux-mb1-boot.log` + `.meta`; debug record
  `docs/evidence/mb1-boot-debug-20261217/`. Tracked deviations of this
  slice remain as listed above (uncompressed payload, non-relocatable,
  BIOS/QEMU path only, minimal LM check, no IDT, no 5-level paging).
- **M-B.2** zeropage consumption in Rust: hdr fields, sentinel handling,
  cmd_line_ptr/cmdline_size, e820_table finalization; observable: baseline-
  comparable command-line echo + memory-map recognition in early output.
  — **ACHIEVED 2026-12-17 (diff-pass)**: payload consumes the zeropage with
  baseline semantics — cmdline ptr = hdr.cmd_line_ptr | ext<<32
  (head64.c:185-192) bounded by COMMAND_LINE_SIZE (head64.c:209-210,
  setup.c:909), ramdisk ext-OR (setup.c:297-315), sentinel check with
  fail-loud (bootparam_utils.h:35-90; full sanitize rebuild tracked to
  M-B.5), e820 at the packed 20-byte uapi stride (bootparam.h:159).
  **Two M-B.1 defects found by differential analysis and fixed**: (1) the
  setup block collected e820 with a 24-byte stride/descriptor width —
  self-consistent for our own reader but violating the 20-byte packed uapi
  ABI a kernel consumes (baseline memory.c:22/28 uses sizeof = 20);
  (2) the payload's 8-digit size mask truncated the top entry's
  0x300000000 size to 0. Comparison tooling `tools/tests/compare_boot.py`
  (conditions equivalence + cmdline + e820 mem/gap differential, baseline
  e820__print_table gap semantics, self-test with defect injection):
  **DIFF-PASS** vs `tests/golden/reference-defconfig-boot.log` under the
  golden's exact conditions; capture `tests/golden/ferrinux-mb2-boot.log`
  + `.meta`; report `docs/evidence/mb2-diff-20261217/report.txt`; image
  sha256 `0b386bf8c4ed8a681f4731c398c5e8a8f6dacf34625f49f0bba21842838ac98f`
  (record `dist/build-record-mb2.json`). Not yet compared (later
  milestones): full e820 sanitize/merge pipeline (M-B.5 memory slice),
  console-output parity (M-B.3).
- **M-B.3** early console (16550 @ ttyS0 defaults) matching baseline early
  output protocol where observable; golden-comparison points defined in
  `tests/golden/` workflow.
  — **ACHIEVED 2026-12-17 (diff-pass, strict byte-exact protocol)**: the
  payload emits the baseline early-output protocol for the slice's
  observable surface, in start_kernel order (init/main.c:1021 banner →
  setup.c:909 Command line → setup.c:975/e820.c RAM map): Linux version
  banner, `Command line: %s`, `BIOS-provided physical RAM map:` + the
  `BIOS-e820: [mem/gap ...]` table (e820__print_table semantics: gap
  synthesis with range_end_prev starting at 0, `%#018Lx` ranges,
  e820_print_type names), the `[%5lu.%06lu] ` time prefix (printk.c
  :1355-1360 + :1376-1394; ts 0.000000 — no timekeeping in this slice;
  every golden compared line is 0.000000), and the 8250 console's
  CR-before-LF write semantics (8250_port.c
  __serial8250_console_fifo_write, mirrored state-machine-exact).
  M-B.1/M-B.2 raw diagnostic lines retired (evidence: their captures);
  the completion marker remains (harness artifact, documented
  deviation). Comparison upgraded to byte-exact line-protocol checking
  (compare_boot.py check [6] + masking guard + 9-check self-test).
  Verdict **DIFF-PASS** vs the golden under its exact conditions:
  image sha256 `dd4140367096388994294b989c01b39ff13550119b5907b39048aa25008a0789`
  (record `dist/build-record-mb3.json`); capture
  `tests/golden/ferrinux-mb3-boot.log{,.meta}`; report
  `docs/evidence/mb3-diff-20261217/report.txt`. Two payload/tool defects
  found and fixed inside this unit (CR-only record terminators; tool
  masking chain + firmware-join asymmetry) — narrative in the evidence
  README. Escape-burst attribution (host-side chardev artifact, proven)
  + capture-configuration independence (first 1782 bytes of the golden
  kernel section identical across configurations):
  `docs/evidence/mb3-console-protocol-20261217/`. Not claimed: messages
  after the RAM-map block; console-registration timing structure (the
  baseline replays a printk buffer to the registered 8250 console; the
  payload writes directly — observably equivalent for this slice's
  lines); baud-rate observability (chardev capture is baud-insensitive);
  other machine configurations.
- **M-B.4** compression decision + implementation (or documented deviation).
  — **DECISION RECORDED + DECOMPRESSOR IMPLEMENTED & DIFFERENTIALLY TESTED
  2026-12-17** (boot integration deferred, deviation explicit):
  - **Decision: in-tree pure-Rust decompressor** — `lib/decompress/`
    (no_std lib; original implementation from RFC 1951 (DEFLATE) +
    RFC 1952 (gzip container) plus the baseline's observed behavior).
    **Vendored-crate option rejected**: the baseline's own precedent is
    in-tree vendoring (lib/zlib_inflate/, lib/decompress_inflate.c),
    AGENTS.md dependency minimization, and supply-chain/review burden on
    a production kernel. **Uncompressed kept as the current-state
    protocol-valid deviation** with an explicit trigger: boot integration
    (decompressor stub between setup and payload) lands with the image
    milestone after M-B.5 — the decompression destination needs
    memory-map awareness (reserved-region safety), and current slices are
    small; loaders accept uncompressed (proven by three boots + two
    DIFF-PASS runs).
  - **Baseline semantics mirrored** (lib/decompress_inflate.c, v7.3.9):
    header check (>= 10 bytes, magic 1f 8b 08 → "Not a gzip file");
    fixed 10-byte skip + optional FNAME (FLG bit 3) with exhaustion →
    "header error"; payload decompressed as RAW DEFLATE
    (zlib_inflateInit2(-MAX_WBITS), 32 KiB window); CRC32/ISIZE trailer
    NEVER enforced (raw inflate never reaches it) — mirrored;
    Z_STREAM_END == success, any other inflate failure (incl. output
    exhaustion) == fatal "uncompression error" class. Error taxonomy in
    the crate maps each class to the baseline string
    (`GzError::baseline_string`).
  - **Recorded superset divergence**: the baseline boot path skips only
    FNAME — it does NOT skip FEXTRA (FLG 0x04), FCOMMENT (0x10), or HCRC
    (0x02) header fields (a quirk; the baseline build never produces
    them — the reference bzImage's single gzip stream has FLG=0x00,
    verified). The crate parses the full RFC 1952 header: byte-identical
    behavior for FLG=0 streams, strictly more correct otherwise.
  - **License**: original code, GPL-2.0-only (kernel alignment); no zlib
    source copied or transpiled (specification-derived implementation).
  - **Verification** (all host-side, no boot required): 13 embedded
    fixtures generated by host tooling (python zlib/gzip, mtime=0) and
    cross-verified against zlib at generation time — stored/dynamic/
    fixed-Huffman raw streams, gzip header variants (FNAME/FEXTRA/
    FCOMMENT/HCRC), truncation/corruption classes; `cargo test -p
    decompress-gz` (15 tests); **baseline payload differential**: the
    reference bzImage's own gzip stream decompressed with this crate →
    byte-exact vs the reference `vmlinux.bin` ++ `vmlinux.relocs`
    (44,740,128 + 840,000 = 45,580,128 bytes — the compression INPUT is
    `vmlinux.bin.all`, arch/x86/boot/compressed/Makefile:132-136,
    CONFIG_X86_NEED_RELOCS=y; the differential test initially expected
    vmlinux.bin alone and zlib ground-truth decompression corrected the
    expectation — recorded here because boot integration must decompress
    bin+relocs and apply the relocs) + trailer CRC32/ISIZE cross-check;
    no_std bare-target build (`--target x86_64-unknown-none`).
    Environment-gated differential test reports explicit SKIP (never a
    silent pass) when the reference tree is absent.
- **M-B.5** handoff bridge: page tables/GDT/IDT/early allocator → memory
  slice (PLAN Phase 3.1). — **Design note WRITTEN 2026-12-17**:
  `docs/design/x86-memory-slice.md` (baseline dependency analysis with
  line-verified citations; sub-units M-B.5a e820 processing / M-B.5b
  sentinel sanitize rebuild / M-B.5c reservation model + "Memory:"
  accounting / M-B.5d IDT bridge decision-record; dual-oracle
  verification strategy incl. frozen-baseline C oracle harness).
  Tracked deviations #1 (sentinel fail-loud) and #2 (raw e820 print) are
  scheduled for resolution by M-B.5b/M-B.5a respectively.

## Identity / build-metadata decisions (recorded 2026-12-17, M-B.3)

- **Version identity**: the replacement claims the baseline release
  identity — `Linux version 7.3.9 ...` banner, UTS_RELEASE `7.3.9`
  (uname-visible ABI contract; consistent with the setup.S
  kernel_version string decision). Payload const
  `UTS_RELEASE_IDENTITY` in `rust/arch/x86/kernel/kernel-x86-64/src/main.rs`.
- **Build metadata fields are TRUE, not baseline-copied**: by@host
  (build user/host), compiler identification (`rustc <v>; setup-block:
  gcc <v>, GNU ld <v>` — kernel logic is Rust; the setup block is the
  E-001 assembly exception), and build timestamp (`LC_ALL=C date`,
  matching the baseline UTS_VERSION timestamp style, init/Makefile:57).
  Injected by xtask into `rust/arch/x86/kernel/kernel-x86-64/src/build_info_gen.rs`
  (gitignored; regenerated every build; rustc dep-info tracks the
  `include!`). A build.rs was rejected deliberately: RUSTFLAGS carries
  `-C link-arg=-T<link.ld>`, which would corrupt the host build script's
  own link step.
- **Migration-state UTS_VERSION**: `#1 <timestamp>` — no SMP/PREEMPT
  flags claimed until those subsystems land (the baseline defconfig
  identity `#1 SMP PREEMPT_DYNAMIC <ts>` becomes claimable when SMP and
  the preemption model exist; tracked here so the transition is a
  deliberate decision, not drift).
- **Comparison policy**: banner version identity compared exact;
  metadata fields pattern-checked (per-build values — the baseline's own
  rebuilds would differ; byte-comparing them would test the build
  environment, not the kernel).

## Verification plan

- Same fixed QEMU conditions as `tools/qemu/run_kernel.sh`
  (q35/qemu64/2048M/4smp, `-initrd`, append `console=ttyS0 panic=-1`).
- Loader-acceptance checks: QEMU loads image without error; header field
  dump from xtask matches baseline-equivalent values where contractual.
- Observable comparison vs `tests/golden/reference-defconfig-boot.log`:
  version line policy (see decision below), command-line echo, e820-derived
  memory reporting, init fixture run (same initramfs), RAN-TO-END verdict.
- Timing-dependent content excluded from byte comparison (permitted-outcome
  comparison per AGENTS.md); raw logs preserved.
- Every mismatch → reproducible case + raw logs; status-map updated only
  with evidence.

### Version-string decision (recorded)

The replacement preserves observable behavior including `uname` identity:
advertise baseline version identity (**7.3.9**) — "Ferrinux" is the project
name, not a userspace-observable rename. Revisit only if contradictory
mission guidance appears. (Baseline golden: `uname sysname=Linux
release=7.3.9 machine=x86_64`.)

## Open questions (resolve within milestones)

1. Exact baseline `main.c` sequence (cmdline fixups, e820 loop, video/tty,
   A20 method cascade) — read during stub implementation; mirror behavior
   contracts, not code.
2. `zero-page.rst` details (fields the loader must fill) — read during M-B.2.
3. Decompressor dependency policy — M-B.4.
4. setup.bin padding: baseline `dd bs=4k conv=sync` zeroes tail; xtask must
   reproduce exact padding semantics.