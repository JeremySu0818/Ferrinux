# M-B.45-F — the initramfs/keyring/workingset run (golden L285-L288)

Date: 2026-12-18. Unit: `mb45f_initramfs_keyring_workingset`
(rust/arch/x86/kernel/kernel-x86-64/src/main.rs). Design:
docs/design/boot-mid-window-slice.md §26. Classification: **PARTIAL
MODEL** (free-size + workingset-sizing legs FUNCTIONAL; the unpack
and keyring lines = ANNOUNCEMENT MODEL; the initramfs, keyring and
workingset subsystems remain binding obligations in
docs/inventory/07-implementation-classification.md).

## What the window is

The 4-line run at the rootfs initcall level plus the first two
level-6 BASE producers (slots pinned from the reference System.map:
populate_rootfsrootfs @ffffffff837036b8, system_trusted_keyring_
init6 @ffffffff83703780, workingset_init6 @ffffffff83703794). The
workingset line is memory-size-variable (max_order 16/17/19/20), so
every boot is compared against its OWN golden:

- Unpacking initramfs...: populate_rootfs (init/initramfs.c:802-
  808, rootfs_initcall) -> unpack_initramfs (:734, the CONFIG_
  BLK_DEV_RAM-off leg) — ANNOUNCEMENT (no cpio unpack).
- Freeing initrd memory: 4K: free_initrd_mem — the x86 STRONG
  override (arch/x86/mm/init.c:984-996) free_init_pages("initrd",
  start, PAGE_ALIGN(end)) -> free_reserved_area -> the memblock.c:
  959 print — FUNCTIONAL over the live zeropage ramdisk extent
  (get_ramdisk_image/size; the 1697-byte fixture with the
  PAGE_ALIGN'd end is exactly what yields 4K; the mb5c "RAMDISK:"
  geometry is byte-identical to golden in all four VMs).
  CONFIG_BOOT_CONFIG off -> initrd_mem_end 0 (no restore).
- Initialise system trusted keyrings: system_trusted_keyring_init
  (certs/system_keyring.c:228) — ANNOUNCEMENT.
- workingset: timestamp_bits=56 (anon: 51) max_order=N ...:
  workingset_init (mm/workingset.c:792-841) — FUNCTIONAL sizing:
  EVICTION_SHIFT 8 = (64-63)+1+NODES_SHIFT(6)+MEM_CGROUP_ID_SHIFT(0,
  CONFIG_MEMCG off); +SWAP_COUNT_SHIFT 5 (SWP_TB_FLAGS_BITS) -> 51;
  max_order = fls_long(totalram_pages()-1) over the
  memblock_free_all free-range snapshot (memory minus reserved,
  PFN-aligned) plus the freed initrd pages (adjust_managed_page_
  count -> totalram_pages_add, page_alloc.c:6524-6529); bucket_
  order[] 0 (max_order <= 20 < 56).

## Artifacts in this directory

- `build-record-mb45f.json` — image `ef416fa36c69f12ff5bd70da3307b1d5ac8f8c9f30e9de65440e7f63b88a9e56` (+ setup/stub/gz shas, sizes, toolchain).
- `logs/` — the eight boot logs (reg-{256,512,2048,4096}, flag-{...}).
- `cmp-reg-*.txt` (4) + `cmp-flag-*-check_*.txt` (16) — the 20-check matrix reports (matrix `mb45f-a`, **20/20**).
- `window-diff.txt` — golden-vs-replacement per-config: **BYTE-EXACT ×4** (incl. the per-config 16/17/19/20 max_order legs).
- `recheck-flag-*-check_rcu_window-with15.txt` (4) — re-run after NEW section [15]: rc=0 ×4, "all 4 ... byte-identical" ×4, [1]-[14] unaffected.

## Verification summary

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | flag-{...} | check_meminfo.py | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | check_rcu_window.py [1]-[14] | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py | DIFF-PASS ×4 |
| + | same (re-run, own golden ×4) | **check_rcu_window.py [15] (NEW, 4-line run)** | byte-identical ×4 |
| + | flag-2048 | window byte-diff vs golden L285-L288 | BYTE-EXACT (first boot) |

Gates: kernel clippy 8-warning baseline (zero new lints); workspace
74 suites / 544 pass green.

## Sentinels

B-45-1 (see §26): retain_initrd / keepinitrd / initramfs_async= /
noinitrd cmdline tokens; missing/zero ramdisk; a zero-whole-page
ramdisk extent; zero totalram — every out-of-model input panics
(FERRINUX-PANIC-MODEL) instead of diverging silently. Snapshot
caveat: totalram summed from the CURRENT modeled reserved state;
the fls bucket is identical to the real memblock_free_all-time
figure at all four geometries (2048 VM: model 522603 pages, real
504226, both bucket 19; every config's physpages is itself below
the next bucket bound).
