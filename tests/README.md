# tests/ — differential & integration test surface

This directory holds **test tooling and curated golden artifacts**. Bulk logs
and built images live outside the repo (`/home/jeremy/ferrinux-ref/...`) per
the harness scripts; only small, curated, reviewable artifacts are committed.

## Layout

- `initramfs/init.rs` — shared guest init fixture (userspace test tooling,
  not kernel logic). Built static by `tools/tests/initramfs/build_initramfs.sh`.
  The SAME binary runs under the reference kernel and the replacement.
- `golden/` — curated golden outputs (e.g., first reference boot log). Each
  golden file ships with a `.meta` recording exact conditions (tool versions,
  command lines, hashes). Regeneration is always possible via the scripts.

## Equivalence contract (what "differential test" means here)

Reference and replacement are compared **under equivalent conditions**:

- same QEMU binary/version, machine type, CPU model, memory, SMP count
- same kernel command line, same initramfs, same disk images (when used)
- same seeds for anything randomized; nondeterministic outcomes are compared
  as permitted outcome sets + invariants, not byte traces
- serial output captured identically (`-nographic`, ttyS0)

A comparison passes only when observed differences are either (a) absent, or
(b) documented and justified against baseline semantics (e.g., permitted
timing variation). Every failure produces a reproducible case + raw logs.

## Harness scripts

- Boot/run any kernel image: `tools/qemu/run_kernel.sh --kernel <img> [--tag t]`
- Verdicts: `RAN-TO-END` (guest orderly shutdown, QEMU exit 98),
  `TIMEOUT`, `ABNORMAL`. Logs + condition metadata:
  `/home/jeremy/ferrinux-ref/qemu-logs/<tag>-<stamp>.log{,.meta}`.

## Status

Phase 1: golden capture of the reference (baseline C) kernel boot is the
first artifact; the replacement is compared against it slice by slice.