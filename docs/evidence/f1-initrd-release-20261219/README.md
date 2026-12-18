# F.1 — real initrd release (landed 2026-12-19)

Functional-track unit F.1 (docs/inventory/08-functional-obligations.md)
under the AGENTS.md "Functional-first enforcement" (2026-12-19). It
converts the golden L285-L288 "Freeing initrd memory:" leg from the
M-B.45-F compute-for-log derivation into the real upstream operation.
The golden window [15] stays byte-exact (re-earned from the functional
producer; the synthetic `+initrd_pages` arithmetic was removed only
after the identity gate proved the live view numerically identical).

## Upstream chain pinned (pinned v7.3.9)

- `populate_rootfs` -> `free_initrd_mem` — init/initramfs.c:767;
  arch/x86/mm/init.c:984-996 (STRONG override) ->
  `free_init_pages("initrd", start, PAGE_ALIGN(end))` init.c:897-938.
- `free_reserved_area` — mm/memblock.c:930-961:
  - `CONFIG_ARCH_KEEP_MEMBLOCK` (arch/x86/Kconfig:1874 select; =y in
    the reference build) -> `memblock_remove_range(&memblock.reserved,
    start_pa, size)` — implemented as `memblock::alloc::phys_free`
    on the LIVE `MB5C_RESERVED` list; the RAMDISK entry is exactly
    `[img, PAGE_ALIGN(img+size))` (head_64 `reserve_initrd`), so the
    list byte-total delta is asserted `== size` fail-loud.
  - `__free_reserved_area` (memblock.c:897-932): per-pfn
    `POISON_FREE_INITMEM` = 0xcc memset (include/linux/poison.h:50,
    passed unconditionally by free_init_pages) — implemented as
    `write_bytes` of the identity-mapped page (stub map covers
    [0,4GiB); golden extents 0xffcf000/0x1ffcf000/0x7ffcf000) — then
    `free_reserved_page` -> `free_reserved_pages`
    (mm/page_alloc.c:6543-6558: set_page_count(0),
    ClearPageReserved, adjust_managed_page_count(+1),
    `__free_frozen_pages(page, 0, FPI_NONE)`) — implemented as the
    integrated order-0 `BuddyAllocModel::free_page` (pcp commit +
    drain-1) into the seeded `MB11_ALLOC_MODEL`. These pages were
    reserved at boot-free time (M-B.11) and this free is their FIRST
    freelist entry — matches the upstream timeline.
  - the print `if (pages && s)` (memblock.c:957-959) — from the
    ACTUAL free-loop count.
- `workingset_init` totalram — the managed-count grower is
  `adjust_managed_page_count` (page_alloc.c:6556); the payload now
  reads totalram off the POST-excision live lists with the identity
  gate `base_after == base_before + freed` (fail-loud).
- Explicit OUT-OF-MODEL (recorded, honest): the `set_memory_nx/rw`
  pair (init.c:929-930) — page-table era owns it; unobservable on
  every golden surface. The `WARN` leg for unaligned begin is a
  sentinel (all loaders in scope page-align).

## STATE gates (functional verification — not log matching)

Per freed page, inside the boot (fail-loud sentinels): buddy
membership (`pfn_in_buddy` — head or coalesced interior; new public
crate accessor), conservation (`Σ listed == pre_total + freed`), pcp
pass-through structure. After the loop: freed == expected; a
REUSABILITY probe (payload verification, never logged):
`zone_of(start_pfn)` + `rmqueue_smallest(zone, 0, pageblock mt)`
pops a page from the exact cell the free entered + returns it, with
conservation + pcp re-checked (net-zero closure). memblock byte-delta
and the totalram identity gate as above.

## Host contracts added

- `rust/mm/page_alloc/tests/buddy_alloc_tests.rs`
  `initrd_free_membership_coalescing_and_reuse` — the 4-page extent
  free: per-page membership, conservation, pcp drain; deterministic
  coalescing to ONE o2 block; cell allocation + probe round-trip;
  the `FreeOnFreePage` double-free guard.
- `rust/mm/memblock/tests/alloc_tests.rs`
  `phys_free_returns_the_extent_to_free_space` — the exact RAMDISK
  window goes `find_range_top_down` 0 -> 0x7ffcf000 and the byte
  delta is exact (the payload identity gate's foundation). (Plus the
  pre-existing `phys_free_golden_initrd_extent`.)

## Verification runs (image sha256 0fc57af172255ce49aa56a6e70fd3429f4022c7845cdb7ea74298eb097ff2f4a)

- workspace tests: 74 suites / 546 pass (baseline 544 + 2 new).
- clippy `--target x86_64-unknown-none` payload crate: exactly 8
  warnings (baseline; zero new lints); buddy/memblock libs zero.
- smoke flag-defconfig boot: `smoke-defconfig-boot.log` — full
  checker `VERDICT: DIFF-PASS`, sections [1]-[16] all byte-exact,
  [15] = this unit's window.
- boot matrix `f1-a` (this dir: `cmp-*.txt` verdicts, `logs/*.log`
  raw boots): **20/20** — 4 configs (256/512/2048/4096) x
  (protocol compare + check_meminfo + check_zonemap +
  check_rcu_window + check_cmdline_logbuf), each boot vs its OWN
  golden. "Freeing initrd memory: 4K" and the max_order=16/17/19/20
  legs byte-exact from the functional path.

## Files

- payload: `rust/arch/x86/kernel/kernel-x86-64/src/main.rs`
  (`mb45f_initramfs_keyring_workingset` line-2/line-4 rewrite,
  `panic_model_initrd_free_state`, `mb45f_totalram_base` doc).
- crates: `rust/mm/page_alloc/src/alloc.rs` (`zone_of` pub,
  `pfn_in_buddy`), tests as above.
