# Fidelity audit round 2: capacity truncation (fs-audit2)

Unit id `fs-audit2`. Image `9ca6e9e6…`
(`dist/build-record-fs-audit2.json`).

## Findings (silent truncation → explicit errors)

- `DevtmpfsReq` devnode names were silently
  truncated at 64 bytes (`.min(64)`); now
  `-ENAMETOOLONG` past the model capacity.
- `create_path_parents` silently dropped parents
  beyond 8 entries / 128 bytes; now returns an
  overflow flag alongside the array.

Fixed-capacity tables that already fail honestly
(`-ENOMEM` on exhaustion: inodes, dentries,
superblocks, mounts, files, queue) were verified
and left unchanged; capacity growth is not a fix —
the upstream-equivalent dynamic allocation is
tracked in `docs/inventory/08-functional-obligations.md`
as the fs-core allocation-era obligation.

## Verification

- New cells: `parent_directory_walk` overflow flag,
  `devnode_name_overflow_is_enametoolong`.
- Matrix: `fs-audit2 pass=20 fail=0 (of 20)`;
  workspace tests green; `drivers-base` clippy-clean.
