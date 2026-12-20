# F.23 — the loop block driver (FINAL design)

Landed unit: `f23-loop` (maps/upstream-map.toml unit 81). Golden
witness: L313 `loop: module loaded` (the first device_initcall-era
probe after the mb5c chain). Pinned config:
`CONFIG_BLK_DEV_LOOP=y`, `CONFIG_BLK_DEV_LOOP_MIN_COUNT=8`
(defconfig-20261217T021654Z/.config); `max_part` default 0.

## 1. The C call chain (line-verified, 7.3.9)

`loop_init` (drivers/block/loop.c:2272-2316, `module_init`
device_initcall):

1. `part_shift = 0`; `if (max_part > 0) { part_shift = fls(max_part);
   max_part = (1UL << part_shift) - 1; }`. Gates: `(1UL <<
   part_shift) > DISK_MAX_PARTS` (256) and `max_loop > 1UL <<
   (MINORBITS - part_shift)` (MINORBITS=20) → -EINVAL.
2. `misc_register(&loop_misc)` — minor `LOOP_CTRL_MINOR` (237),
   name "loop-control" (loop.c:2263-2267).
3. `__register_blkdev(LOOP_MAJOR=7, "loop", loop_probe)`; on
   failure, `misc_deregister` unwind.
4. `loop_add(i)` for `i in 0..max_loop` (loop.c:2025-2162): idr
   specific-id allocation (-ENOSPC→-EEXIST), tag set
   (`nr_hw_queues=1`, `queue_depth=hw_queue_depth` (128),
   `BLK_MQ_F_STACKING | BLK_MQ_F_NO_SCHED_BY_DEFAULT`),
   `blk_mq_alloc_disk` (limits: `max_hw_sectors=2560` historic
   cap), disk fields (major 7, `first_minor = i << part_shift`,
   `minors = 1 << part_shift`, `disk_name = "loop%d"`,
   `GD_SUPPRESS_PART_SCAN` when part_shift == 0), `add_disk`.
5. `printk(KERN_INFO "loop: module loaded\n")` — last, only on
   success.

## 2. Implementation

New upstream-aligned crates (the AHCI/SATA cluster next reuses
the block substrate):

- `rust/block` — the registration/queue/disk substrate:
  `MiscRegistry` (minor-unique miscdevice table),
  `BlkDevRegistry` (major-unique blkdev table), `TagSet` /
  `QueueLimits` / `Gendisk` (`blk_mq_alloc_disk` shape) and
  `DiskList` (`add_disk` duplicate-(major, first_minor) -EBUSY),
  unified in `BlockState`. No request-path machinery (not
  exercised at boot).
- `rust/drivers/block/loop` — `LoopState` (module statics:
  max_part/part_shift/max_loop/hw_queue_depth + per-device
  records), `loop_init` (the leg order above, C goto-unwind
  semantics), `loop_add` (registration level), `loop_exit`
  (unwind symmetry). Host tests: default 8-device creation,
  duplicate-registration -EBUSY, max_part stride, both -EINVAL
  gates, exit unwind.
- Payload `f23_loop_init` (rust_main, after the mb5c chain +
  mb18f_percpu_section_check): runs `loop_init` over the global
  `F23_BLOCK`/`F23_LOOP` statics; the endstate gate re-reads the
  LIVE misc (237/"loop-control"), blkdev (7/"loop") and all 8
  gendisks (name/minors/suppress_part_scan); the print is
  re-earned only from a successful init + gate.

## 3. Honest absences (recorded, next sub-unit)

- The I/O path: `loop_configure`/`loop_set_fd`, `loop_transfer`,
  the loop thread, crypto conversion — never exercised at boot;
  the driver is registered but unconfigured.
- `loop_probe` (CONFIG_BLOCK_LEGACY_AUTOLOAD): the major-probe
  hook slot is registered by name only.
- The elevator/queue-ops (`loop_mq_ops`) are represented by the
  tag-set allocation parameters, not a request executor.

## 4. Harness impact: NONE

`loop:` (L313) sits outside every existing checker window (the
[5] window ends at the first PCI device line; the [1]/[2] window
ends at Memory:). Verified: 8 window-checker runs + compare_boot
DIFF-PASS unchanged; identity diffs vs the matrix-f22 baselines
are permitted classes only (build stamp, TSC frequency,
Memory: live-size, the new loop line).

## 5. Verification plan

- fmt clean; clippy exactly the 8 baseline payload sites + clean
  new crates; workspace tests (1046/0).
- Spot boots (zero sentinels, reached-model, exactly one loop
  print): reg/flag × 4096 + 2048, reg × 512/256.
- compare_boot DIFF-PASS (m4096 + defconfig); 8 window-checker
  runs rc=0.
- Matrix f23: 8 boots × {reg,flag} × {256,512,2048,4096},
  20 comparisons.
