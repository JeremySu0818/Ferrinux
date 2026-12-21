# VMA mutation audit

Against Linux v7.3.9 mm/vma.c (split_vma, lines 1447, 1525, 1572 and
__mmap_complete), mm/mprotect.c (do_mprotect_pkey) and mm/mremap.c
(shrink_vma and locked_vm updates). At dfaf08d the four original
regressions in boundaries.rs failed, including an index-64 panic
(before.log). Run from rust/ with cargo test --locked -p mmap and
cargo clippy --locked -p mmap --all-targets. All 27 tests passed
(host.log), clippy clean.

The model now rejects an unrepresentable interior cut before mutation,
allows a full-table trim or no-op protection, counts locked pages on ordinary
mapping, unmapping and in-place resize, and preserves the suffix on subrange
shrink. Protection checks precede splits. A gap returns ENOMEM after changes
to the covered prefix. Implicit execute permission depends on each VMA.
Growth flags are checked for the x86-64 model.

Source review and host tests only. The artificial limit is independent of
Linux's sysctl. Failure there tests safe model behavior only. Maple Tree
allocation, lock ordering, page tables, population, special mappings,
DONTUNMAP, rollback during moves and security checks remain unverified or
incomplete. No general equivalence even below capacity.
