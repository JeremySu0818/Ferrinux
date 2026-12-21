# Audit gate (audit-2026-12-21)

Unit id `audit-2026-12-21`. Image `ca438bb6…`
(`dist/build-record-audit-2026-12-21.json`).

Build/matrix gate for the 2026-12-21 fidelity
audit commit (`2e61055`): FMODE collision fix,
`rw_verify_area` overflow fix, errno-sign
normalization, `do_open` re-open gate, and
`vm_mmap`/`vm_mmap_pgoff`. Findings and
classification: `docs/inventory/09-audit-
2026-12-21.md` and
`docs/inventory/10-integration-classification.md`.

## Verification

- Matrix: `audit-2026-12-21 pass=20 fail=0 (of 20)`;
  workspace tests green.
