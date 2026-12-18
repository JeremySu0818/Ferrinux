# rust/ — the kernel source tree

This directory is the **kernel source-tree root** of Ferrinux, as
established permanently by the AGENTS.md "Source architecture
(permanent)" section and corrected 2026-12-18 (see
`docs/design/source-tree-alignment.md`): Ferrinux the *repository* is
the whole rewrite *project*; `rust/` is the *kernel tree*, laid out to
mirror the pinned upstream Linux v7.3.9 top-level hierarchy:

- `arch/`     architecture-specific implementations
- `mm/`       memory management
- `kernel/`   core kernel facilities (time/, rcu/, workqueue, locking/)
- `lib/`      generic algorithms
- `drivers/`  hardware subsystems
- `rust/`     RESERVED (mirrors upstream's own `rust/` directory) for
  genuinely Rust-specific kernel infrastructure — currently none; do
  not create placeholder content here.

Future kernel-native Kconfig, Kbuild, Makefile and installation
interfaces belong under this tree.

The Cargo workspace for the kernel tree is `Cargo.toml` (+ `Cargo.lock`)
in this directory. Project-level engineering lives at the repository
root: `AGENTS.md`, `PLAN.md`, `PROGRESS.md`, `README.md`, `docs/`,
`maps/` (upstream↔Rust↔evidence mapping), `tests/` (golden +
differential harnesses) and `tools/` (including `tools/xtask`, the
project-level build orchestration, which acts on this workspace).

Historical path notice: paths recorded in evidence documents predating
2026-12-18 (`rust/<crate>` of the *old* flat layout, and the interim
root-level `arch/…` placement of 2026-12-18 morning) are historical;
the full old→new chain is `maps/upstream-map.toml` `[[path_move]]`.
