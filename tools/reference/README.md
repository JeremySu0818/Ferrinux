# Reference environment recording

This directory will hold the record of the reproducible reference build/test
environment (Phase 1 of `PLAN.md`):

- host toolchain versions (gcc, clang, make, binutils, qemu, rustc/cargo)
- baseline config matrices built (defconfig, allnoconfig, …)
- build commands, timings, artifact hashes (`tools/reference/build_reference.sh`)
- QEMU harness conditions (fixed machine/cpu/mem/smp; see `tools/qemu/run_kernel.sh`)

The generated record for each build lands under
`/home/jeremy/ferrinux-ref/builds/<config>-<stamp>/` (outside the repo; the
recipe is versioned here). A summary index will be committed at
`docs/reference-builds.md` once Phase 1 runs.