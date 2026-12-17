# rust/ — Ferrinux kernel implementation workspace

## Components

| path | kind | role |
|---|---|---|
| `Cargo.toml` | cargo workspace root | members + shared release profile; `decompress-boot` excluded (standalone, see below) |
| `xtask/` | Rust bin (build tooling) | drives setup-block assembly, stub build, payload compilation, piggy generation, compression, image assembly + round-trip gate, verification, build records |
| `boot-x86_64/` | assembly + linker script (**not** a cargo crate) | x86_64 setup block: bzImage header fields, real-mode entry, A20/e820/keyboard/IST BIOS sequences, protected-mode handoff (exception **E-001**, `docs/exceptions.md`) |
| `decompress-boot/` | Rust bin (**standalone** crate — workspace `exclude`, M-B.6b) | decompressor boot stub = compressed-layout image payload at 0x100000: entry32/entry64 (baseline head_64.S primitives), KASLR clear + sanitize + `gunzip_to` → PAYLOAD_BASE 0x1000000 + handoff. `src/piggy_gen.rs` is xtask-generated per build (gitignored) |
| `kernel-x86-64/` | Rust crate (`x86_64-unknown-none`, no_std) | payload: 32-bit/64-bit entry stubs (inline asm), Rust early boot, serial console, zeropage consumption, baseline early-output protocol (M-B.3), e820 processing + gated meminfo emission (M-B.5). Linked at `PAYLOAD_BASE` (xtask `--defsym`; compressed default = 0x1000000 = baseline `pref_address`). `src/build_info_gen.rs` is xtask-generated (gitignored) |
| `decompress-gz/` | Rust lib (no_std, host-tested) | in-tree gzip/DEFLATE decompressor (M-B.4; 15 host tests incl. baseline-payload differential) |
| `e820/` | Rust lib (no_std, host-tested) | e820 memory-map processing + trim primitives (M-B.5a + trim addendum; C-oracle differential, 53 scenarios) |
| `bootparam/` | Rust lib (no_std, host-tested) | zeropage (`boot_params`) processing + `sanitize_boot_params` (M-B.5b; C-oracle differential vs the real header) |
| `memblock/` | Rust lib (no_std, host-tested) | memblock region-list subset + `e820__memblock_setup` ingestion bridge (M-B.5c) |
| `build/` | intermediates (gitignored via root patterns) | setup.o/elf/bin, stub.bin, payload.bin(.gz) |
| `dist/` | outputs | `ferrinux-mb1-x86_64.bin` (boot-slice image lineage), build records `build-record*.json` (milestone captures pass `--record build-record-<milestone>.json` so earlier records stay frozen; default `build-record.json`) |

## Build

```sh
cd rust
cargo xtask build          # -> dist/ferrinux-mb1-x86_64.bin + dist/build-record.json
                           # DEFAULT layout: compressed (stub + piggy, M-B.6)
cargo xtask build --layout uncompressed   # uncompressed regression layout
cargo xtask build --record build-record-mb2.json --milestone M-B.2   # milestone capture
cargo xtask verify dist/ferrinux-mb1-x86_64.bin
```

The compressed build (default since M-B.6) assembles: setup block →
payload relinked at `PAYLOAD_BASE` 0x1000000 → decompressor stub at
0x100000 with the gzip'd payload piggy-backed → header patches
(`pref_address`, payload offset/length, `syssize`, `init_size`) →
image-level round-trip gate (blob extracted from the assembled image,
gunzipped, byte-exact vs `payload.bin` — runs on every build). Design:
`docs/design/x86-compressed-boot.md`.

Toolchain (stable only, no nightly features):
- `gcc -m16` for the setup block (the baseline kbuild pattern for
  `arch/x86/boot`), `ld -m elf_i386`, `objcopy -O binary`
- `cargo`/`rustc` target `x86_64-unknown-none`, `panic=abort`,
  static relocation, custom linker script (`kernel-x86-64/link.ld`)

## Boot test

```sh
tools/qemu/run_kernel.sh --kernel rust/dist/ferrinux-mb1-x86_64.bin \
  --tag ferrinux-mb3 --marker "FERRINUX-MB3: done" --timeout 60
```

Differential comparison against the golden capture (M-B.3 scope: early
output protocol — banner / command line / e820 RAM map, byte-exact line
structure; run with the golden's append `console=ttyS0 panic=-1` for
condition equality):

```sh
python3 tools/tests/compare_boot.py \
  --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb3-boot.log \
  --report <evidence>/report.txt
```

## Design references

- `docs/design/x86-boot-slice.md` — ABI evidence + milestone breakdown
- `docs/design/x86-compressed-boot.md` — M-B.6 compressed-boot image
  (stub/piggy/relink decisions D1–D12, deviation ledger, verification)
- `docs/exceptions.md` — E-001 (real-mode/PM/LME stubs) justification
- Baseline constants are cited inline in the sources with v7.3.9 file:line
  references; every constant was verified against the pinned reference tree
  (`/home/jeremy/ferrinux-ref/linux`), never from memory.