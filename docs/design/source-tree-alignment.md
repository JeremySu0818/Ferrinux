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
| kernel-x86-64 | arch/x86/kernel/kernel-x86-64 | today's payload is arch-specific (entry, header ABI, PAYLOAD_BASE, port IO); monolithic by design; future arch-neutral split + possible init/ home tracked in maps/README.md |
| e820 | arch/x86/kernel/e820 | e820.c |
| bootparam | arch/x86/kernel/bootparam | asm/bootparam_utils.h consumed by arch/x86/kernel/setup.c |
| boot-x86_64/setup.S,setup.ld | arch/x86/boot/setup.S,setup.ld | upstream builds setup.elf/setup.bin from $(src)/setup.ld in arch/x86/boot/Makefile:87-92; files placed directly (exception E-001 unchanged) |
| decompress-boot | arch/x86/boot/compressed | upstream compressed-boot dir; stays STANDALONE (excluded crate) |
| memblock | mm/memblock | mm/memblock.c |
| buddy | mm/page_alloc (pkg `buddy`) | mm/page_alloc.c; crate/dir names diverge deliberately — cargo package name `buddy` preserved (all `use buddy::` sites, oracle harness names) |
| slub / vmalloc / percpu / shrinker | mm/* | mm/*.c |
| clocksource | kernel/time/clocksource | kernel/time/clocksource.c |
| rcu | kernel/rcu | kernel/rcu/ |
| workqueue | kernel/workqueue | kernel/workqueue.c |
| spinlock | kernel/locking/spinlock | kernel/locking/spinlock.c |
| rbtree / llist / xarray / list | lib/* | lib/*.c (list ↔ include/linux/list.h) |
| decompress-gz | lib/decompress (pkg `decompress-gz`) | lib/decompress_inflate.c + zlib_inflate |
| acpi-parse | drivers/acpi/acpi-parse | drivers/acpi/tables.c + acpica subset (composite name under correct parent; no upstream 1:1 file) |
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
   (`arch/x86/kernel/kernel-x86-64/src/build_info_gen.rs`,
   `arch/x86/boot/compressed/src/piggy_gen.rs`), `/build/`, `/dist/*`
   + `!dist/*.json`, `tools/oracle/*/out/`.
5. Oracle harnesses: 14 `tools/oracle/*/run.sh` workspace-dir refs
   `../../../rust` → repo root (`../../..`).
6. Fixture-relative test constants re-depthed where crate depth changed:
   `drivers/acpi/acpi-parse/tests/parse.rs` (`../../../tests/fixtures`),
   `arch/x86/kernel/{bootparam,e820}/tests` (`../../../../tools/oracle`),
   `kernel/locking/spinlock/tests/oracle_dump.rs`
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
