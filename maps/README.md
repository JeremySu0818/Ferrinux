# maps/ — upstream synchronization mappings

Machine-readable mappings between the pinned upstream Linux v7.3.9
source, the Rust implementations, and the verification artifacts —
required permanently by the AGENTS.md architecture section.

## Files

- `upstream-map.toml` — unit table (`[[unit]]`: upstream paths, symbols,
  Kconfig accountability, Rust paths, status, deviations, evidence) plus
  the full `[[path_move]]` record of the 2026-12-18 upstream-alignment
  migration (old `rust/*` → current paths).

## Maintenance rules (binding)

1. **New unit** → append a `[[unit]]` the first time it is committed.
   `status` must be the honest classification from
   `docs/inventory/07-implementation-classification.md`
   (`implemented` / `partial-model` / `announcement-model`).
2. **Upstream sync** → when a stable/RT patch touches an upstream path
   listed in any `[[unit]].upstream`, every unit's `rust` paths and
   `evidence` must be re-reviewed; record the outcome in PROGRESS.md and
   link the patch id in the unit row.
3. **Path moves** → never edit existing `[[path_move]]` rows; append new
   rows so the full path history stays reconstructable.
4. **Symbol granularity** → one unit may map many upstream files
   (one-to-many) and several units may map one upstream file
   (many-to-one, e.g. `mm/page_alloc.c` ↔ `crate-buddy` + the buddy
   consumers inside `crate-kernel-x86-64`); cross-references belong in
   `windows_ref` / `evidence`.
5. Kconfig entries listed under `kconfig` state the baseline symbols the
   unit is accountable to — they are NOT yet enforced by a Kconfig
   engine (that remains open mission work; see docs/inventory).

## Payload split plan

`rust/arch/x86/kernel/kernel-x86-64` is deliberately monolithic today (the
kernel is monolithic). As subsystems reach functional depth, the plan
is: arch-neutral logic moves to its upstream-directory crate (mm/, lib/,
kernel/, drivers/…), the payload keeps entry + start_kernel
orchestration, and a future `init/` home for `start_kernel` proper is
evaluated when the first cross-arch concern lands. Every such move gets
its own `[[path_move]]` row + a functional gate, exactly like the
2026-12-18 migration (docs/design/source-tree-alignment.md).

## Correction 2026-12-18b (kernel tree under rust/)

The `rust = [...]` path lists in `upstream-map.toml` unit rows now
point into the KERNEL SOURCE TREE at `rust/` (rust/arch/, rust/mm/,
rust/kernel/, rust/lib/, rust/drivers/ — AGENTS.md "Source
architecture (permanent)"; docs/design/source-tree-alignment.md
"Correction 2026-12-18b"). Both same-day relocations are recorded as
`[[path_move]]` rows dated `2026-12-18` (rust/<crate> → repo-root
<area>/) and `2026-12-18b` (repo-root <area>/ → rust/<area>/); resolve
any historical path by following the chain in date order. Evidence
files keep their historical paths; they are never rewritten.
