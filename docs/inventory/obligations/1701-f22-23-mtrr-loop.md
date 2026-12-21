  - **F.22 LANDED 2026-12-20** (matrix f22 **pass=20 fail=0** (of
    20); image 671f54ac…; evidence `docs/evidence/f21-ap-bringup/f22/`;
    design `docs/design/f22-mtrr.md`): the mtrr cluster is
    FUNCTIONAL. `f22_mtrr_save_state` (kick-time fixed-range MSR
    re-read, native_kick_ap :1104) + the `cache_aps_init`
    rendezvous (`f21_ap_park` poll + `f22_cache_aps_init` serial
    request/ack → each AP runs the F.16b `cache_cpu_init` bracket
    against the BSP-saved `mtrr_state`, correcting its zero MSRs
    and setting `smp_changes_mask`) + `f22_mtrr_init_finalize` (mb35,
    between PCI and kprobes) → `f22_mtrr_state_warn` — the golden
    L170-L174 quintet, pinned to mask == 0x07 (partial masks fail
    loud). Harness [4m] structural contract (5 exact shape regexes,
    contiguous between PCI-type-1 and kprobes, both sides).
    Verification: fmt clean, clippy exactly 8, workspace 1036/0, 6
    spot boots zero-sentinel with exactly 5 mtrr lines, 8
    window-checker runs rc=0 incl. [4m], compare_boot DIFF-PASS ×2,
    identity diffs vs the matrix-f21b2 baselines permitted-only.
  - **F.23 LANDED 2026-12-20** (matrix f23 **pass=20 fail=0** (of
    20); image b442ca66…; evidence `docs/evidence/f23-loop/`;
    design `docs/design/f23-loop.md`): the loop block driver
    registration era is FUNCTIONAL (golden L313). New upstream-
    aligned crates: `rust/block` (miscdevice registry, blkdev-major
    registry, blk-mq tag-set/gendisk shape, `add_disk`
    uniqueness) + `rust/drivers/block/loop` (`loop_init` leg
    order: part_shift gates, `misc_register` 237/"loop-control",
    `__register_blkdev(7, "loop")`, 8 pre-created gendisks
    first_minor i/minors 1/suppress_part_scan; `loop_add` +
    `loop_exit`; 6 host tests). Payload endstate gate re-reads
    the LIVE misc/major/8 gendisks; the print is re-earned from
    a successful init. Honest absence: the I/O path
    (loop_configure/transfer/thread) — never exercised at boot.
    Verification: fmt clean, clippy exactly 8 (payload) + clean
    new crates, workspace 1046/0, 6 spot boots zero-sentinel,
    8 window-checker runs rc=0 (no harness change — the line is
    outside all windows), compare_boot DIFF-PASS ×2, identity
    diffs vs the matrix-f22 baselines permitted-only.
