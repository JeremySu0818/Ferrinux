# Tree-alignment migration — verification evidence (2026-12-18)

Design + decisions: docs/design/source-tree-alignment.md
Machine-readable path history: maps/upstream-map.toml ([[path_move]])

- gate-premig/ gate-postmig/ — per-check outputs (compare_boot reg
  diffs ×4, four window checkers × flag boots ×4) + raw boot logs,
  IDENTICAL verdict structure; matrix-runner.sh is the exact runner.
- build-record-*.json — xtask records for the two gate builds.
- gate-summary.txt — workspace tests + clippy warning-count gates.
- oracle-bootparam-postmig.txt — oracle harness re-run from new root.

No test/checker/golden content was modified by the migration
(tests/golden, tests/fixtures, tools/oracle/*/scenarios.txt unchanged).
