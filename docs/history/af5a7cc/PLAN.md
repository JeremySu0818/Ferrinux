# Ferrinux — Migration Plan (initial draft, refined from source evidence)

> Strategy document. Detailed designs are derived from analysis of the pinned
> baseline (`docs/provenance.md`), not from assumptions. This draft is refined as
> Phase 0/1 evidence lands; refinements are recorded in `PROGRESS.md`.

## 1. Goal and acceptance

Replace the complete upstream Linux kernel (baseline: stable **v7.3.9**, commit
`d88db0afbbce`) with Rust implementation preserving its observable behavior, per
`AGENTS.md`. Completion requires the full acceptance criteria there; partial
progress is reported honestly against the evidence classes in `PROGRESS.md`.

## 2. Working principles

1. **Evidence over claims.** Every status change cites a reproducible artifact.
2. **Baseline immutability.** The reference checkout is read-only; the baseline is
   never changed to make a port easier.
3. **No hidden C.** Kernel logic is Rust. Permitted exceptions (assembly, linker
   scripts, build tooling, firmware) are inventoried and justified in
   `docs/inventory/06-build-artifacts.md` and an exceptions register.
4. **Differential verification.** Reference and replacement run under equivalent
   conditions (same QEMU, same disk image, same test binaries, same seeds);
   mismatches are investigated, never normalized away.
5. **Small reviewable units.** Coherent commits; `PROGRESS.md` updated per unit.
6. **Single agent.** No subagents or external model services (AGENTS.md).

## 3. Repository layout

```
ferrinux/
  AGENTS.md            mission charter (immutable)
  PROGRESS.md          durable progress ledger (resume state on top)
  PLAN.md              this file
  docs/
    provenance.md      baseline pinning + verification
    inventory/         generated baseline coverage inventory (docs/inventory/README.md)
    design/            per-slice design notes (derived from baseline source)
    exceptions.md      audited non-Rust exceptions register
  tools/               versioned tooling (xtask build orchestration, inventory, harnesses)
  rust/                THE KERNEL SOURCE TREE (Cargo workspace root): kernel
                       implementation in the upstream-mirrored hierarchy
                       rust/arch/ rust/mm/ rust/kernel/ rust/lib/
                       rust/drivers/ (maps/upstream-map.toml); rust/rust/
                       reserved for Rust-specific kernel infrastructure
  tests/               differential/integration test harness (host-side tooling)
```

Reference checkout lives **outside** this repo: `/home/jeremy/ferrinux-ref/linux`.

## 4. Phases

### Phase 0 — Bootstrap (in progress)
- [x] git init + initial commit
- [x] upstream discovery, baseline pin decision (v7.3.9)
- [x] tarball checksum + PGP verification
- [ ] git clone of stable tree @ v7.3.9; cross-check clone ↔ tarball; freeze read-only
- [ ] generate coverage inventory (`tools/inventory/run.sh` → `docs/inventory/`)
- [ ] refine this plan from inventory evidence

### Phase 1 — Reproducible reference environment
- [ ] record host toolchain versions (gcc/clang/make/binutils/qemu) into
      `docs/reference-environment.md`
- [ ] build pinned C baseline: x86_64 `defconfig` (+ `allnoconfig`, + key config
      matrices later); record config, commands, logs, artifact hashes
- [ ] QEMU x86_64 boot harness for the reference kernel (initramfs-based), with
      captured serial output as golden reference
- [ ] baseline test capture: kselftests + KUnit suites that run in the harness
- [ ] cross-arch build feasibility probe (LLVM=1 with host clang; list what
      needs additional tooling/emulators — e.g. qemu-system-aarch64 missing)

### Phase 2 — Rust kernel infrastructure
- [ ] cargo workspace under `rust/`, `no_std` targets per architecture
      (starting `x86_64-unknown-none`), build tooling (`xtask`)
- [ ] x86_64 Linux boot protocol implementation (Documented in baseline
      `Documentation/arch/x86/boot.rst` + `arch/x86/boot/` source analysis):
      entry, protected→long mode transition, early console, command line,
      boot parameters — behavior matched to baseline
- [ ] in-kernel test facilities (KUnit-equivalent) + QEMU test harness scripts
      under `tests/`
- [ ] first differential milestone: replacement boots under the same harness and
      reproduces baseline-observable early-boot behavior (console protocol,
      memory map reporting) — recorded as `diff-pass` only if truly matched

### Phase 3+ — Subsystem replacement in dependency order
Derived from baseline dependency analysis (to be confirmed against source):
1. boot/memory-map → physical memory management (buddy) → page tables/VM
2. interrupts/timers → concurrency primitives (atomics, locking, RCU semantics)
3. task model → scheduler → preemption model
4. syscall entry/ABI layer → process management (fork/exec/wait/signals/ptrace)
5. VFS/page cache → block layer → filesystems
6. networking stack → security (capabilities/namespaces/LSM/cgroups) → drivers
Each slice: design note in `docs/design/` (citing baseline source paths) →
implementation → unit tests → differential tests → `status-map.json` update.

## 5. Verification methodology

- Equivalence classes: `impl` / `build` / `test` / `diff-pass` / `unverified`
  (definitions in `PROGRESS.md`). Only `diff-pass` counts toward behavioral
  parity claims; `build` alone never does.
- Nondeterminism: compare permitted outcome sets + invariants; document seeds.
- Every mismatch gets a reproducible case + raw logs under `tests/logs/`.
- Hardware-dependent behavior untested in emulation stays `unverified`.

## 6. Risk register (initial)

| risk | mitigation |
|---|---|
| Scope is years of engineering; partial work must not be mistaken for progress claims | strict evidence classes; PROGRESS.md honesty note |
| Baseline drift (new stable releases) | baseline pinned; upgrades only as deliberate, recorded decisions |
| Arch coverage silently narrowing to host | inventory enumerates every `arch/*`; status map tracks each |
| Semantic drift in concurrency/memory ordering | differential + stress tests; Loosely: preserve baseline ordering semantics per source |
| Environment gaps (no qemu-aarch64, no nasm) | recorded; resolve via tooling installs when the matrix needs them |
| Test flakiness polluting diff results | deterministic harnesses, fixed seeds, retry-with-evidence policy |