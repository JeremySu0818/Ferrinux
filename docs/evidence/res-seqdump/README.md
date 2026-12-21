# procfs resource seq dump

Unit id `res-seqdump`. Image `70668d7c…`
(`dist/build-record-res-seqdump.json`).

## What landed

`resource::seqdump` (kernel/resource.c:93-175):
`r_start` (pos-th pre-order entry), `r_next`
(`next_resource` with NULL subtree root), `r_show`
(depth indent, 4/8 hex width by root end, CAP_SYS_ADMIN
zeroing, `<BAD>` fallback) over a fixed 128-byte line
buffer.

## Verification

- Host cells (`resource/tests/seqdump_tests.rs`, 4/4):
  pre-order start positions, next/start agreement,
  depth indent + width + admin zeroing, wide root.
- Matrix: `res-seqdump pass=20 fail=0 (of 20)`; workspace
  tests green; `resource` clippy-clean.

## Recorded absences

`ioresources_init` proc wiring (procfs seq_file model
itself is not yet landed); the `file_ns_capable` check
models as a caller-supplied bool.
