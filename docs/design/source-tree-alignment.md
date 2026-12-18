# Source-tree alignment — upstream-mirrored hierarchy migration

Date: 2026-12-18. Type: mandatory architectural correction inside the
existing mission (NOT a scope change). HEAD pre-migration: `3711f40`
(M-B.41-F) + uncommitted clocksource acpi_pm work + temporary
M-B.42-F debug dump in main.rs (both preserved through the move).

## Goal

Mirror the pinned upstream Linux v7.3.9 top-level subsystem boundaries
(`arch/`, `mm/`, `kernel/`, `lib/`, `drivers/`, `tools/`), move the
Cargo workspace to the repo root, keep `rust/` reserved for genuinely
Rust-specific infrastructure, derive crate boundaries from compilation
needs (no one-crate-per-file rule), and preserve ALL behavior, tests,
evidence and git history. Permanent rules now recorded in AGENTS.md
("Source architecture (permanent)").

## Placement decisions (derived, with rationale)

| old (rust/) | new | upstream anchor / rationale |
|---|---|---|
| xtask | tools/xtask | build tooling; tools/ is upstream's tooling home |
| kernel-x86-64 | rust/arch/x86/kernel/kernel-x86-64 | today's payload is arch-specific (entry, header ABI, PAYLOAD_BASE, port IO); monolithic by design; future arch-neutral split + possible init/ home tracked in maps/README.md |
| e820 | rust/arch/x86/kernel/e820 | e820.c |
| bootparam | rust/arch/x86/kernel/bootparam | asm/bootparam_utils.h consumed by arch/x86/kernel/setup.c |
| boot-x86_64/setup.S,setup.ld | rust/arch/x86/boot/setup.S,setup.ld | upstream builds setup.elf/setup.bin from $(src)/setup.ld in arch/x86/boot/Makefile:87-92; files placed directly (exception E-001 unchanged) |
| decompress-boot | rust/arch/x86/boot/compressed | upstream compressed-boot dir; stays STANDALONE (excluded crate) |
| memblock | rust/mm/memblock | mm/memblock.c |
| buddy | rust/mm/page_alloc (pkg `buddy`) | mm/page_alloc.c; crate/dir names diverge deliberately — cargo package name `buddy` preserved (all `use buddy::` sites, oracle harness names) |
| slub / vmalloc / percpu / shrinker | mm/* | mm/*.c |
| clocksource | rust/kernel/time/clocksource | kernel/time/clocksource.c |
| rcu | rust/kernel/rcu | kernel/rcu/ |
| workqueue | rust/kernel/workqueue | kernel/workqueue.c |
| spinlock | rust/kernel/locking/spinlock | kernel/locking/spinlock.c |
| rbtree / llist / xarray / list | lib/* | lib/*.c (list ↔ include/linux/list.h) |
| decompress-gz | rust/lib/decompress (pkg `decompress-gz`) | lib/decompress_inflate.c + zlib_inflate |
| acpi-parse | rust/drivers/acpi/acpi-parse | drivers/acpi/tables.c + acpica subset (composite name under correct parent; no upstream 1:1 file) |
| rust/Cargo.toml, Cargo.lock | repo root | workspace at root, upstream-style out-of-tree artifacts |
| rust/build, rust/dist | /build, /dist | root-level generated dirs (gitignored; milestone record JSONs still versioned) |
| rust/ | RESERVED (README only) | see rust/README.md |

No empty subsystem directories were created: only parents that receive
real content exist. No crate was merged or split — the migration is a
pure relocation (crate-boundary re-derivation is deferred work and must
go through the same gate discipline).

## Mechanical changes

1. `git mv` of all tracked content (rename detection preserved; `git
   log --follow` works across this commit).
2. Root `Cargo.toml` rewritten (members/exclude + layout comments);
   29 + 13 path-dependency rewrites recomputed by relative-path
   arithmetic (`os.path.relpath`), verified via `cargo metadata` (root
   and the excluded standalone crate).
3. `tools/xtask/src/main.rs`: `Ctx::new` + `workspace_root` now resolve
   two levels up from `tools/xtask`; boot_dir → `arch/x86/boot`
   (setup.S/setup.ld direct); payload/stub/build/dist dirs updated.
4. `.gitignore`: `target/` (any depth), generated-source pins
   (`rust/arch/x86/kernel/kernel-x86-64/src/build_info_gen.rs`,
   `rust/arch/x86/boot/compressed/src/piggy_gen.rs`), `/build/`, `/dist/*`
   + `!dist/*.json`, `tools/oracle/*/out/`.
5. Oracle harnesses: 14 `tools/oracle/*/run.sh` workspace-dir refs
   `../../../rust` → repo root (`../../..`).
6. Fixture-relative test constants re-depthed where crate depth changed:
   `rust/drivers/acpi/acpi-parse/tests/parse.rs` (`../../../tests/fixtures`),
   `arch/x86/kernel/{bootparam,e820}/tests` (`../../../../tools/oracle`),
   `rust/kernel/locking/spinlock/tests/oracle_dump.rs`
   (`../../../tools/oracle`); `examples/eval38.rs` default fixture path.
7. Path references in live sources/design docs/inventory/README/PLAN
   mechanically rewritten (`rust/<crate>` → new path). **Frozen**
   historical text — `docs/evidence/**`, `docs/publish-audit-*`,
   historical PROGRESS.md entries — deliberately KEEPS old paths;
   old↔new equivalence is the `[[path_move]]` table in
   `maps/upstream-map.toml`.

## One accident, recovered (transparency)

The dependency-rewrite script truncated `kernel-x86-64/Cargo.toml` to
0 bytes on its first (aborted) pass; restored from the staged git blob
(`git checkout --`, content byte-identical to pre-migration) then
rewrote deps correctly. No data loss; verified by the gates below.

## Verification (pre-migration baseline vs post-migration rerun)

Evidence: `docs/evidence/tree-alignment-20261218/`.

| gate | pre (HEAD 3711f40 + uncommitted clocksource/debug) | post | verdict |
|---|---|---|---|
| `cargo test --workspace` | 75 suites ok, 548 passed, 0 failed | 75/548/0 | IDENTICAL |
| clippy `-p kernel-x86-64 --release` | exactly 8 warnings | 8 | IDENTICAL |
| clippy workspace (other crates) | 21 warnings | 21 | IDENTICAL |
| xtask build | image `d686397b…` | image `3059e150…` | OK (sha differs by design: embedded build date/host; header verify PASS in record) |
| boot matrix 256/512/2048/4096 × reg/flag | 20/20 checks | 20/20 | IDENTICAL verdicts (reg: compare_boot strict; flag: check_meminfo + check_zonemap + check_rcu_window + check_cmdline_logbuf) |
| oracle re-run | bootparam DIFF-PASS (historical) | DIFF-PASS, 12 lines | OK from new root |
| `git check-ignore` | generated pins/build/dist ignored | same semantics at new paths | OK |

No test, checker, or gate was weakened; no golden or scenario corpus was
touched (`tests/golden`, `tests/fixtures`, `tools/oracle/*/scenarios.txt`
content-identical).

## Behavior-preservation argument

The kernel payload binary content is compiler-input-sensitive, and the
only source deltas introduced here are path strings inside comments and
manifest metadata — the compiled object stream was re-verified through
the full 20-check differential matrix rather than asserted.

---

# Correction 2026-12-18b — rust/ is the KERNEL SOURCE-TREE ROOT

Date: 2026-12-18 (same day, before this migration's commit landed).
Type: mandatory placement correction of the decision above. HEAD
pre-correction: `d3216c9` (migration 1) + the same uncommitted
clocksource acpi_pm work + main.rs path-comment fixes.

## What was wrong and what the corrected rule is

Migration 1 relocated crates to REPO-ROOT `arch/ mm/ kernel/ lib/
drivers/` and reserved root `rust/` for Rust-specific infrastructure.
That conflated the PROJECT with the KERNEL TREE: Ferrinux the
repository is the whole kernel-rewrite engineering project; the
upstream-aligned kernel source tree must itself live under `rust/`,
which is the kernel source-tree root. Corrected permanent rule (now in
AGENTS.md "Source architecture (permanent)"):

- Kernel tree = `rust/`: `rust/arch/ rust/mm/ rust/kernel/ rust/lib/
  rust/drivers/` mirror the upstream top-level hierarchy INSIDE the
  kernel tree; kernel Cargo workspace = `rust/Cargo.toml` +
  `rust/Cargo.lock`.
- `rust/rust/` corresponds to upstream Linux's own `rust/` directory
  (Rust-specific kernel infrastructure; still none — reserved).
- Project level (repo root): `AGENTS.md`, `PLAN.md`, `PROGRESS.md`,
  `README.md`, `docs/`, `maps/`, `tests/` (golden + differential
  harnesses), `tools/` — including `tools/xtask/` as project-level
  build orchestration. The root `Cargo.toml` becomes a PROJECT
  workspace whose only member is `tools/xtask`.
- Future kernel-native Kconfig, Kbuild, Makefile and installation
  interfaces belong under `rust/` (the kernel tree), not the repo root.

## Correction mechanics

1. `git mv` of `arch/ mm/ kernel/ lib/ drivers/ Cargo.toml Cargo.lock`
   → `rust/…` (139 tracked renames staged; rename detection intact).
2. Root `Cargo.toml` = new project workspace (`members =
   ["tools/xtask"]`); `rust/Cargo.toml` = kernel workspace (previous
   members minus xtask; standalone exclude + profile.release kept).
3. `tools/xtask`: `Ctx::new` resolves the PROJECT root two levels up,
   then `join("rust")` for boot/payload/stub dirs; kernel ELF artifacts
   resolve under `rust/target/` (kernel workspace target dir);
   `rust/Cargo.toml` member list no longer contains xtask.
   decompress-gz dep path → `../../rust/lib/decompress`.
4. `build/` + `dist/` stay at the repo root (project-level generated
   dirs; versioned `dist/*.json` milestone records unchanged).
5. Host-test relative paths re-deepened one level (bootparam, e820,
   spinlock ×4→×5… recomputed per crate depth): oracle scenarios,
   `tests/fixtures/acpi` (acpi-parse tests + eval38 example).
6. Oracle harnesses: `cd "$HERE/../../../.."` → `cd
   "$HERE/../../../rust"` (run from the kernel workspace).
7. `.gitignore` generated-source pins re-pinned at `rust/…` paths
   (`git check-ignore` verified at new paths; `target/` matches any
   depth so `rust/target/` is covered).
8. Guarded bulk path rewrite (47 files: rust/, tools/, tests/,
   docs/design, docs/inventory, README, PLAN): our-crate path strings
   prefixed with `rust/`; upstream C citations, oracle provenance
   strings, target/ artifacts and `maps/upstream-map.toml` (handled
   separately with its own `rust = [...]` rewrites + `[[path_move]]`
   date `2026-12-18b`) excluded from blind rewriting; post-rewrite
   artifact grep for corrupted upstream references: CLEAN.
9. `docs/inventory/status-map.json` `impl_paths` re-prefixed (21
   entries); `rust/README.md` rewritten to describe the kernel-tree
   role; README/PLAN layout sections updated; AGENTS.md source
   architecture section corrected (updated, not appended).

Historical evidence (`docs/evidence/**`, `docs/publish-audit-*`,
frozen PROGRESS entries) keeps its historical paths; both moves are
chained in `maps/upstream-map.toml` `[[path_move]]` (rows dated
`2026-12-18` then `2026-12-18b`).

## Correction gates (pre = post-migration-1 working state, post = this tree)

Evidence: `docs/evidence/tree-alignment-20261218/` (correction-*.txt
files; gate commands identical, executed from the corrected tree).

| gate | pre (d3216c9 + uncommitted functional work) | post (corrected tree) | verdict |
|---|---|---|---|
| `cargo test --workspace` (kernel ws = rust/; project ws = root xtask) | 75 suites ok, 548 passed, 0 failed (one ws) | 74 suites/544 + xtask 1/4 = 75/548/0 (two ws, split by design) | IDENTICAL totals |
| clippy `-p kernel-x86-64 --release` | exactly 8 warnings | 8 | IDENTICAL |
| clippy others (workspace minus payload) | recorded 21 (= per-crate e820 11 + decompress-gz 7 + xtask 2 + 1 line-count artifact) | per-crate at d3216c9 worktree rerun: e820 11, decompress-gz 7, xtask 2 = 20 raw; corrected tree: 11, 7, 2 = 20 | IDENTICAL per-crate (historical 21 was a line-count variant, raw same) |
| xtask build **from repo root** (project workspace) | mig-1 image `3059e150…` | image `d880e7377104f17d…` | OK (date + comment/clocksource deltas by design; header verify PASS) |
| boot matrix 256/512/2048/4096 × reg/flag (20 checks) | 20/20 | 20/20 | IDENTICAL |
| oracle bootparam re-run | DIFF-PASS, 12 lines | DIFF-PASS, 12 lines | OK from kernel ws |
| committed-tree isolation (scratch worktree at migration-2 commit HEAD: cargo test + xtask build + reg-2048 boot compare) | n/a | 74 suites/543 pass/0 fail (old committed clocksource, -1 test); build OK (`8b08cc59…`); reg-2048 boot **DIFF-PASS** | PASS — committed tree self-sufficient; uncommitted clocksource work excluded cleanly |
| `git check-ignore` pins | old paths | new `rust/…` paths | OK |

No test, checker, golden, or scenario corpus weakened or touched.
