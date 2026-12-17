# Ferrinux — Progress Ledger

> Durable progress record for the mission defined in `AGENTS.md`.
> Read this file at startup and after any context compaction.
> Verify recorded claims against artifacts (paths below) before trusting them.

## Current resume state

- **Phase**: 0 — Bootstrap (baseline pinning, provenance, inventory, plan).
- **Baseline**: Linux stable **v7.3.9**, commit `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5`
  (tag object `a4f8e73382b6758ab356bb445ba5c7a509889f1b`), official kernel.org tarball
  `linux-7.3.9.tar.xz`. Provenance verification: **in progress** (see `docs/provenance.md`).
- **Reference checkout**: `/home/jeremy/ferrinux-ref/linux` (shallow clone @ tag, kept
  separate from this repo's history; to be made read-only after verification).
- **Repo**: `git init` done; initial commit `2f8cf7a` (charter only). No implementation yet.
- **Next dependency-ready tasks**:
  1. Finish provenance verification (tarball sha256 vs kernel.org `sha256sums.asc`;
     git tree vs tarball content; freeze reference read-only).
  2. Generate source-derived coverage inventory (`tools/inventory/` → `docs/inventory/`).
  3. Establish reproducible reference build (x86_64 defconfig) and record environment.
  4. Write `PLAN.md` architecture/migration strategy from inventory evidence.
  5. Begin Rust workspace skeleton + first real, tested subsystem slice.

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

## Blockers / risks

- (none active yet)
- Recorded environment gaps: no `qemu-system-aarch64`, no `nasm` on host; cross-arch
  boot verification may need package installs or LLVM-based builds — to be resolved when
  the verification matrix requires them.

## Reference areas (outside this repo)

- `/home/jeremy/ferrinux-ref/linux` — immutable reference checkout (v7.3.9)
- `/home/jeremy/ferrinux-ref/linux-7.3.9.tar.xz` — official tarball
- `/home/jeremy/ferrinux-ref/sha256sums.asc` — kernel.org published checksums