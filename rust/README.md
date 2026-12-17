# rust/ — Ferrinux kernel implementation workspace

## Components

| path | kind | role |
|---|---|---|
| `Cargo.toml` | cargo workspace root | members + shared release profile |
| `xtask/` | Rust bin (build tooling) | drives setup-block assembly, payload compilation, image assembly, verification, build records |
| `boot-x86_64/` | assembly + linker script (**not** a cargo crate) | x86_64 setup block: bzImage header fields, real-mode entry, A20/e820/keyboard/IST BIOS sequences, protected-mode handoff (exception **E-001**, `docs/exceptions.md`) |
| `kernel-x86-64/` | Rust crate (`x86_64-unknown-none`, no_std) | payload: 32-bit/64-bit entry stubs (inline asm), Rust early boot, serial console, zeropage consumption, baseline early-output protocol (M-B.3). `src/build_info_gen.rs` is xtask-generated (true build metadata; gitignored) |
| `build/` | intermediates (gitignored via root patterns) | setup.o/elf/bin, payload.bin |
| `dist/` | outputs | `ferrinux-mb1-x86_64.bin` (boot-slice image lineage), build records `build-record*.json` (milestone captures pass `--record build-record-<milestone>.json` so earlier records stay frozen; default `build-record.json`) |

## Build

```sh
cd rust
cargo xtask build          # -> dist/ferrinux-mb1-x86_64.bin + dist/build-record.json
cargo xtask build --record build-record-mb2.json --milestone M-B.2   # milestone capture
cargo xtask verify dist/ferrinux-mb1-x86_64.bin
```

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
- `docs/exceptions.md` — E-001 (real-mode/PM/LME stubs) justification
- Baseline constants are cited inline in the sources with v7.3.9 file:line
  references; every constant was verified against the pinned reference tree
  (`/home/jeremy/ferrinux-ref/linux`), never from memory.