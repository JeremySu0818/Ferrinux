# rust/ — RESERVED

This directory is **reserved for genuinely Rust-specific infrastructure**
in the sense defined by `docs/design/source-tree-alignment.md` and the
permanent architecture section of `AGENTS.md`: language-support
abstractions, proc-macros, and Rust-only build facilities that have **no
upstream Linux directory counterpart**.

Kernel subsystem code does NOT live here — after the 2026-12-18
upstream-alignment migration it lives in the upstream-mirrored tree
(`arch/`, `mm/`, `kernel/`, `lib/`, `drivers/`, `tools/`). See
`maps/upstream-map.toml` for the machine-readable
upstream-path ↔ Rust-crate ↔ evidence mapping.

Historical note: before 2026-12-18 this directory held the entire Cargo
workspace (`rust/kernel-x86-64/`, `rust/mm crates`, `rust/xtask`, ...).
Evidence documents written before that migration refer to those `rust/`
paths; they are historical paths, not current ones — the migration
record and old→new path table are in `docs/design/source-tree-alignment.md`.
