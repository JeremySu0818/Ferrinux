# Ferrinux — Progress Ledger

> Durable progress record for the mission defined in `AGENTS.md`.
> Read this file at startup and after any context compaction.
> Verify recorded claims against artifacts (paths below) before trusting them.

## Current resume state

- **Phase**: 0→1 transition (baseline pinned & verified; inventory generated;
  reference build in progress; then first QEMU golden capture).
- **Baseline**: Linux stable **v7.3.9**, commit `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5`
  (tag object `a4f8e73382b6758ab356bb445ba5c7a509889f1b`), official kernel.org tarball
  `linux-7.3.9.tar.xz`. Provenance **fully verified** (`docs/provenance.md`):
  sha256 ✔, PGP good signature ✔, git↔tarball byte-identical ✔, tree frozen read-only ✔.
- **Reference checkout**: `/home/jeremy/ferrinux-ref/linux` (read-only, separate
  from this repo's history).
- **Repo**: bootstrap + tooling commits landed (`2f8cf7a`, `6dc02fa`, `6e5a51b`, +
  inventory/fixture commits). No kernel implementation yet.
- **In flight**: reference defconfig build (out-of-tree); inventory regeneration
  (symlink-count fix).
- **Next dependency-ready tasks**:
  1. Commit regenerated inventory + PROGRESS/fixture fixes.
  2. Record reference-build results (env, config, artifact hashes) →
     `docs/reference-builds.md`; then QEMU golden boot of reference kernel
     (`tools/qemu/run_kernel.sh`) and commit golden log under `tests/golden/`.
  3. Refine `PLAN.md` from inventory evidence (arch matrix, subsystem order).
  4. Begin Rust workspace skeleton + first real, tested subsystem slice
     (x86_64 boot protocol slice per PLAN Phase 2).

## Mission scope honesty note

The Linux kernel baseline is ~40M+ lines of C across ~30 architectures and thousands of
drivers/subsystems. Full behavioral replacement is a multi-year engineering program; this
ledger tracks real, verified increments only. Nothing counts as complete unless it has the
evidence class recorded below. **No completion claim will be made until the acceptance
criteria in AGENTS.md are fully satisfied.**

## Evidence classes

Every work-unit entry below must carry one or more of:

- `impl` — Rust implementation landed (paths + commit)
- `build` — reproducible build recorded (toolchain, config, command, log path)
- `test` — unit/integration test executed (command + result log path)
- `diff-pass` — differential check vs baseline passed under equivalent conditions
- `unverified` — implemented/compiled but not yet differentially verified (never count as done)
- `inventory` — source-derived coverage data (generator + output paths)

## Work log (chronological)

### 2026-12-17 — Session start / bootstrap

- Inspected environment: empty workspace (only `AGENTS.md`), no git repo, no `PROGRESS.md`.
  Toolchain present: rustc/cargo 1.99.1, gcc, clang, make, cmake, qemu-system-x86_64 11.1.4,
  git 2.56.1; 24 cores, 62 GiB RAM, 3.7 TiB free disk. Network OK to kernel.org/github.
  `qemu-system-aarch64` and `nasm` NOT installed (recorded; affects later verification matrix).
- Upstream discovery: kernel.org `releases.json` → mainline 7.4-rc7 (2026-12-13),
  latest stable **7.3.9** (2026-12-14), longterms 6.18.68 / 6.12.122 / 6.6.165 / 6.1.195.
  Host runs 7.3.8-arch1-1.
- **Baseline decision**: pin stable v7.3.9 (tagged, immutable, official tarball + published
  checksums; current production kernel line matching the host). Rationale recorded in
  `docs/provenance.md`. Not silently changed thereafter.
- `git init -b main`; initial commit `2f8cf7a` (AGENTS.md only).
- Started background jobs: official tarball + `.sign` + `sha256sums.asc` download;
  shallow clone of stable tree @ v7.3.9 into `/home/jeremy/ferrinux-ref/linux`.
- Created `PROGRESS.md` (this file), `docs/provenance.md` (skeleton).
- **Provenance verified** (`docs/provenance.md`):
  - tarball SHA256 `0b4e36af…dcc34ae` == kernel.org published `sha256sums.asc` ✔
  - PGP: Good signature, Greg KH stable-release key `647F…693E` (via kernel.org
    WKD, isolated keyring; fingerprint cross-checked vs kernel.org signature page) ✔
  - git-clone ↔ tarball content cross-check: pending clone completion.
- Wrote `tools/inventory/gen_inventory.py` + `run.sh` (deterministic baseline
  inventory generator) and `tools/README.md`.
- **Clone completed** (96,108 tracked files); HEAD = `d88db0afbbce` = pinned commit;
  `git describe` = v7.3.9; status clean.
- **Cross-check completed**: extracted official tarball vs clone → `diff -rq`
  identical over all files (exit 0). Provenance chain now complete:
  sha256 ✔ + PGP ✔ + git↔tarball ✔. Extracted copy removed; `.tar.xz` retained.
- **Reference tree frozen read-only** (`chmod -R a-w`); git read ops verified post-freeze.
- Verified init-fixture constants against pinned baseline source (caught a real
  error: `LINUX_REBOOT_CMD_POWER_OFF` is `0x4321FEDC` in v7.3.9, not the commonly
  misremembered value; syscall numbers write=1/uname=63/reboot=169/iopl=172
  confirmed vs `arch/x86/entry/syscalls/syscall_64.tbl`).
- `tests/initramfs/init.rs`: dependency-free static fixture (x86_64-unknown-none,
  panic=abort, non-PIE ET_EXEC, 3.3 KB) — builds clean; QEMU-only execution policy
  (never run on host: it requests poweroff).
- QEMU harness `tools/qemu/run_kernel.sh` + initramfs builder committed;
  initramfs image built (sha256 `3fa15baa…9519`).
- Rust targets installed via rustup: `x86_64-unknown-linux-musl`,
  `x86_64-unknown-none` (host target gnu pre-existing).
- **Inventory generated** (`docs/inventory/`): 96,096 files + 12 symlinks
  (generator fixed to count symlinks exactly; regeneration running),
  43,923,937 physical lines, 21 architectures, 21,560 Kconfig symbols,
  1,297 asm files, 960 uapi headers, 496 baseline Rust files (rust/ =
  Rust-for-Linux infra already in baseline — must be covered too).
- **Reference build started** (x86_64 defconfig, out-of-tree `O=`, background).

## Blockers / risks

- (none active yet)
- Recorded environment gaps: no `qemu-system-aarch64`, no `nasm` on host; cross-arch
  boot verification may need package installs or LLVM-based builds — to be resolved when
  the verification matrix requires them.

## Reference areas (outside this repo)

- `/home/jeremy/ferrinux-ref/linux` — immutable reference checkout (v7.3.9)
- `/home/jeremy/ferrinux-ref/linux-7.3.9.tar.xz` — official tarball
- `/home/jeremy/ferrinux-ref/sha256sums.asc` — kernel.org published checksums