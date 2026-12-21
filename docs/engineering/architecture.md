# Kernel architecture and migration

See [the alignment decision](../design/source-tree-alignment.md). Keep Linux
monolithic. Preserve upstream execution semantics, subsystem boundaries,
filenames, symbols, constants and call relationships wherever appropriate.
Document justified Rust representations, including many-to-one mappings.

| Location | Responsibility |
|---|---|
| rust/ | Kernel source root, Cargo.toml and Cargo.lock, future Kconfig, Kbuild, Makefiles, installation interfaces |
| rust/arch/ | Target-specific code and boot entry orchestration |
| rust/mm/, rust/kernel/, rust/lib/ | Portable memory management, core services and algorithms |
| rust/drivers/ and peer subsystems | Hardware and other upstream-aligned implementations |
| rust/rust/ | Rust-specific support, abstractions, macros and language infrastructure |
| Project root | Mission, state, plan, docs/, maps/, tests/ and tools/ including xtask |

Create directories only when implementing real code. Choose crate boundaries
for compilation, safety, dependency and integration needs. Tightly coupled
code may share a crate. Keep independent boot stages, tools and suitable
drivers separate. Avoid artificial callbacks, traits, global state, unsafe,
duplicate logic or dependency inversions to maintain a crate boundary.

Preserve the complete Kconfig model, architecture selection, symbols,
dependencies, defaults, tristates and interfaces. Cargo features cannot
establish Kconfig parity. Internal Rust tooling must preserve external
Linux configuration, build, installation and packaging workflows including
vmlinux, boot images, modules, metadata and generated headers.

## Traceability and moves

Map pinned paths, symbols, configuration, Rust code, deviations with reasons
and evidence in maps/upstream-map.toml and per-unit records. Support one-to-one,
one-to-many, many-to-one and cross-file mappings so stable patches can be
traced to affected code and tests.

Before moving kernel code, record pre-move verification and preserve all
history, local edits, implementations, models, logs, tests and evidence.
Update affected manifests, dependencies, scripts, linker inputs, generated
files, harnesses, tools, docs and mappings. Distinguish historical paths.
Repeat every applicable host, lint, image, differential and boot gate
without relaxing criteria. Resolve migration regressions and record the
decision and evidence before declaring a move complete.
