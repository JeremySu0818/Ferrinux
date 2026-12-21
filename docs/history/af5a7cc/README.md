# Ferrinux

**Mission:** rewrite the complete upstream Linux kernel — pinned to **Linux
stable v7.3.9**, commit `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` — in Rust,
preserving the baseline's observable behavior: userspace ABI, syscall
semantics, boot protocols, procfs/sysfs/netlink/device interfaces,
concurrency and memory-ordering semantics, and failure paths. This is
intended as a production-grade replacement of the *whole* baseline, not an
MVP, prototype, or a new OS "inspired by Linux".

> **Honest status: this project is in its early-to-mid implementation
> phase.** Today's artifact boots as a modeled *early-kernel slice* under
> QEMU (x86_64 boot protocol → early memory management → selected init
> paths) and emits the baseline's boot-output protocol byte-identically
> against recorded golden logs. It does **not** run userspace workloads,
> support filesystems, networking, or device drivers, and must not be used
> as a kernel replacement. Read [Current state](#current-state) and
> [Known limitations](#known-limitations).

## Authority and provenance

- The frozen baseline definition, pinning and verification (sha256, PGP
  signature, tarball↔git byte comparison) are recorded in
  [`docs/provenance.md`](docs/provenance.md).
- The upstream source itself is **not vendored** in this repository. The
  immutable reference checkout lives outside the repo (a read-only v7.3.9
  tree); every design note cites it by file:line.
- `AGENTS.md` defines the mission's binding rules (scope, implementation
  constraints, verification, acceptance criteria).

## Current state

Phase 0 (bootstrap/provenance/inventory) and Phase 1 (reference build +
golden capture + comparison harness) are complete. Phase 2 (milestone
implementation) is in progress: milestones **M-B.1 through M-B.23a** have
landed, each verified individually before commit.

What is implemented today (all in Rust, in the upstream-aligned tree:
`rust/arch/`, `rust/mm/`, `rust/kernel/`, `rust/lib/`, `rust/drivers/` — see
`maps/upstream-map.toml`):

- **x86_64 boot slice:** the 16-bit→32-bit→64-bit boot-protocol entry
  (asm exception, documented), zeropage/e820/cmdline consumption, the
  compressed-decompressor decision path (in-tree pure-Rust gzip), initrd
  relocation.
- **Early memory management:** e820→memblock reservation model, zone
  setup/memmap, zonelists, the buddy allocator model (with a C-reference
  oracle differential), SLUB `kmem_cache_init` chain + first small-kmalloc
  consumers, per-CPU first chunks, vmalloc init (vmap areas/nodes/free
  space/vmap-node shrinker).
- **Selected kernel/core models:** the `rcu` callback-model slice,
  xarray, rbtree (augmented), llist, list/workqueue primitives, a
  concurrency-primitives subset (spinlock/qspinlock/xarray), and a
  `shrinker` value model — each a standalone crate with host tests.
- 19 crates, ~52k lines of Rust, 70 host-test suites green.

What this means concretely: the built image (`dist/`) boots under a
fixed QEMU recipe, replays the modeled boot window, prints golden-identical
early-boot protocol lines, runs a fixed initramfs fixture and shuts down.
Everything beyond the modeled window is not reached yet. The
[machine-readable coverage inventory](docs/inventory/status-map.json)
tracks per-subsystem state: as of this writing `arch`, `mm`, `kernel` and
`lib` are *in progress*; `fs`, `net`, `block`, `drivers`, `security`,
`crypto`, `sound`, `ipc`, `init`, `virt` and the rest are *not started*.

The authoritative work ledger is [`PROGRESS.md`](PROGRESS.md); design
analyses live in [`docs/design/`](docs/design/); per-unit verification
artifacts in [`docs/evidence/`](docs/evidence/).

## Verification methodology

Every landed unit passes a graduated stack; a unit is only "done" when all
applicable gates pass. A successful build or boot is never claimed as proof
of equivalence — the gates below are the claims.

1. **Hand-derived host tests** — layouts/constants cited line-by-line to
   the frozen baseline (`cargo test --workspace` at the repo root).
2. **C-reference oracle differentials** — where the unit has observable
   algorithmic output (buddy, SLUB, xarray, RCU, rbtree, e820, …), a C
   program built against the frozen baseline algorithm and the Rust model
   are fed identical corpora and their traces compared byte-exactly
   (`tools/oracle/`, dumps retained under `docs/evidence/`).
3. **Boot-matrix differential (the release gate)** — 8 QEMU boots per unit:
   4 memory sizes (256/512/2048/4096 MB) with the strict early-protocol
   comparator (`tools/tests/compare_boot.py`) and 4 with the
   content-parity checkers (`check_meminfo.py`, `check_zonemap.py`),
   compared against four recorded golden boots
   (`tests/golden/reference-*.log`, same fixed QEMU/fixture/toolchain
   environment). `VERDICT: DIFF-PASS` is required on every leg.
4. **Recorded boundaries** — every deferral, panic-model and untested
   configuration is written down in the evidence README + `PROGRESS.md`
   with its trigger condition. Untested hardware/configuration is reported
   as unverified, never assumed equivalent.

## Building

Requirements: a recent stable Rust toolchain with the `x86_64-unknown-none`
target (rustup), GNU binutils/`ld.lld`-compatible linker setup as driven by
`tools/xtask`, QEMU ≥ 11.x (`q35`, `isa-debug-exit`), Python 3, GCC (for the
C oracles). The exact reference environment (gcc 16.2.1, QEMU 11.1.4, …) is
recorded in `docs/reference-builds.md` and in each
`docs/evidence/*/build-record-*.json`.

```sh
cd rust

# all host tests
cargo test --workspace

# build the bootable payload image (with a JSON build record)
cargo run -p xtask -- build --milestone <label>
# -> dist/ferrinux-mb1-x86_64.bin
```

Boot it (the runner needs the initramfs fixture; build it first with
`tools/tests/initramfs/build_initramfs.sh` and point `FERRINUX_INITRAMFS`
at it):

```sh
tools/qemu/run_kernel.sh \
  --kernel dist/ferrinux-mb1-x86_64.bin \
  --memory 2048 --tag myboot \
  --append "console=ttyS0 panic=-1" \
  --marker "FERRINUX-MB5A: done"
# logs land in the FERRINUX_QLOGDIR directory (default: alongside the
# reference logs directory configured in the script)
```

Compare against a golden:

```sh
python3 tools/tests/compare_boot.py --golden tests/golden/reference-defconfig-boot.log \
  --golden-meta tests/golden/reference-defconfig-boot.meta \
  --replacement <boot.log> --replacement-meta <boot.log.meta>
```

The C reference kernel build recipe (defconfig, toolchain, hashes) is
recorded in `docs/reference-builds.md`; it is not rebuilt by this repo's
tooling.

## Known limitations

- **Scope completed so far is a slice, not the kernel.** No process
  execution beyond the tiny init fixture, no scheduler/SMP bring-up
  (modeled only), no timers/interrupt handling beyond modeled records, no
  filesystems, networking, device drivers, or module loading. The
  acceptance criteria in `AGENTS.md` are far from met; no full-kernel
  completion claim is made or implied.
- **Recorded model boundaries** (each tracked with its unblock trigger):
  reclaim/shrinker callback *invocations*, `vfree`/`delayed_vfree_work`
  handler bodies (panic-model sentinels), `kfree`, multi-shrinker
  registration, per-CPU dynamic chunk machinery, qspinlock slowpath
  wiring, and the `start_kernel` window lines not yet emitted (kernel
  command-line echo, console enable, VFS/pid_max lines, smp bring-up, …).
- **Timestamps are not modeled** (all payload records print
  `0.000000`); boot comparisons exclude timestamp fields by policy
  (documented per checker). Time-based behavior is therefore unverified.
- **Single architecture configuration tested:** x86_64, QEMU q35/TCG, 4
  CPUs, 4 memory sizes. All other architectures, machines, CPUs and
  configurations present in the baseline are **untested and unverified**.
- **Boot-protocol entry assembly** is a documented, inventoried exception
  (startup code is hardware ABI, see `docs/design/x86-boot-slice.md`,
  exception E-001); all kernel *logic* is Rust.
- Multiboot/bootloader paths beyond the recorded boot protocol, and any
  interaction with real hardware, are untested.

## Licensing and attribution

- Ferrinux sources are **GPL-2.0-only** (`LICENSE`; SPDX headers on all
  Rust/asm/tooling sources). This mirrors the baseline's license:
  Linux v7.3.9 is GPL-2.0-only.
- Ferrinux is a clean-room-in-Rust *reimplementation driven by the
  baseline as specification*: no upstream C source files are vendored or
  linked. Design notes and comments cite upstream file:line references for
  traceability; all Linux naming and copyright remain with their respective
  owners. The upstream baseline provenance (tarball, signature, key
  fingerprint) is recorded in `docs/provenance.md`.
- The golden logs in `tests/golden/` are captures of a build of the pinned
  upstream Linux produced in this project's environment, retained as
  test fixtures under the same GPL-2.0 obligations.

## Repository layout

| path | contents |
|---|---|
| `AGENTS.md` | binding mission rules |
| `PROGRESS.md` | work ledger + resume state |
| `rust/` | the KERNEL SOURCE TREE: Cargo workspace with the Rust kernel crates + setup block in the upstream-mirrored layout (`rust/arch/`, `rust/mm/`, `rust/kernel/`, `rust/lib/`, `rust/drivers/`; `rust/rust/` reserved for Rust-specific kernel infrastructure) |
| `tools/` | `xtask` build orchestration, QEMU runner, differential checkers, C oracles, inventory |
| `maps/` | machine-readable upstream ↔ Rust ↔ evidence mapping |
| `tests/golden/` | recorded reference boots (+ meta) used by the gate |
| `docs/design/` | per-slice design analyses (baseline-cited) |
| `docs/evidence/` | per-unit verification artifacts (logs, verdicts, records) |
| `docs/inventory/` | machine-readable coverage inventory |
